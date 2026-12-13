//! The catalog's calls through the authenticated router and their races with profiles.
use super::*;
use crate::{
    account::{AccountError, AccountService},
    handles::HandlesError,
    tests::{Browser, reply},
};
use axum::body::Body;
use serde::Serialize;
use sourceorigin_common::project_names::{ProjectId, ReservationId};
use sourceorigin_crypto::Secret;
use sourceorigin_database::InsertUser;
use tower::ServiceExt;

/// An authenticated catalog and a separate pool for observing its writes.
struct Catalog {
    /// The private listener.
    router: Router,
    /// Its fresh credential.
    secret: Secret,
    /// Direct access to the scratch database.
    db: Database,
}

impl Catalog {
    /// Two connections to the same scratch cluster.
    async fn new() -> Self {
        let secret = Secret::generate().expect("secret");
        Self {
            router: ProjectNames::routes(Database::test().await, secret.digest()),
            secret,
            db: Database::test().await,
        }
    }

    /// Calls the private listener with this credential.
    async fn send(&self, route: &str, body: &impl Serialize, bearer: &Secret) -> Response {
        let request = Request::post(route)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", bearer.encoded()),
            )
            .body(Body::from(serde_json::to_vec(body).expect("JSON")))
            .expect("request");
        self.router
            .clone()
            .oneshot(request)
            .await
            .expect("response")
    }

    /// Checks the response and returns its body.
    async fn call(
        &self,
        route: &str,
        body: &impl Serialize,
        expected: StatusCode,
    ) -> serde_json::Value {
        let (status, json) = reply(self.send(route, body, &self.secret).await).await;
        assert_eq!(status, expected, "{route}: {json}");
        json
    }

    /// Reads the name and attempt on success.
    async fn success(&self, route: &str, body: &impl Serialize) -> ProjectName {
        serde_json::from_value(self.call(route, body, StatusCode::OK).await).expect("name")
    }

    /// Reserves a name for a new project.
    async fn hold(&self, owner_id: UserId, name: &Handle) -> ProjectReservation {
        let project_id = ProjectId::new();
        let held = self
            .success(
                routes::RESERVE,
                &ReserveName {
                    owner_id,
                    project_id,
                    name: name.to_string(),
                },
            )
            .await;
        ProjectReservation {
            owner_id,
            project_id,
            reservation_id: held.reservation_id,
        }
    }
}

/// A lost reply before or after confirmation cannot create a second
/// reservation, extend a lease, duplicate history or release a confirmed URL.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn retries_recover_only_the_exact_attempt() {
    let catalog = Catalog::new().await;
    let owner_id = catalog.db.users().insert_named("catalog").await;
    let name = InsertUser::named("moon").handle;
    let project_id = ProjectId::new();
    let mut request = ReserveName {
        owner_id,
        project_id,
        name: format!(" {name} ").to_ascii_uppercase(),
    };
    let wrong = Secret::generate().expect("other credential");
    assert_eq!(
        catalog
            .send(routes::RESERVE, &request, &wrong)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let reserve = async || catalog.success(routes::RESERVE, &request).await;
    let (a, b) = tokio::join!(reserve(), reserve());
    assert_eq!(a, b);
    assert_eq!(a.name, name);
    assert!(a.expires_at.is_some());
    let key = ProjectReservation {
        owner_id,
        project_id,
        reservation_id: a.reservation_id,
    };
    for stale in [
        ProjectReservation {
            owner_id: catalog.db.users().insert_named("other").await,
            ..key
        },
        ProjectReservation {
            project_id: ProjectId::new(),
            ..key
        },
        ProjectReservation {
            reservation_id: ReservationId::new(),
            ..key
        },
    ] {
        for route in [routes::CONFIRM, routes::STATUS] {
            catalog.call(route, &stale, StatusCode::NOT_FOUND).await;
        }
        catalog
            .call(routes::RELEASE, &stale, StatusCode::NO_CONTENT)
            .await;
    }
    assert_eq!(catalog.success(routes::STATUS, &key).await, a);
    let confirm = async || catalog.success(routes::CONFIRM, &key).await;
    let (first, retry) = tokio::join!(confirm(), confirm());
    assert_eq!(first, retry);
    assert_eq!(first.expires_at, None);
    assert_eq!(first.reservation_id, key.reservation_id);
    catalog
        .call(routes::RELEASE, &key, StatusCode::CONFLICT)
        .await;
    assert_eq!(catalog.success(routes::STATUS, &key).await, first);
    assert_eq!(reserve().await, first);
    request.name = InsertUser::named("different").handle.to_string();
    catalog
        .call(routes::RESERVE, &request, StatusCode::CONFLICT)
        .await;
    let events = catalog
        .db
        .events()
        .history_for_user(owner_id, 10)
        .await
        .expect("history");
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0].event.known(),
        Some(DomainEvent::Handle(HandleEvent::ProjectNameChanged {
            acquired: true,
            ..
        }))
    ));
}

/// Operators' reservations, built-ins and all look-alikes apply to projects.
/// Dropping a paired hold can never drop its profile.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn profiles_pair_only_with_their_own_exact_project_name() {
    let catalog = Catalog::new().await;
    let user = InsertUser::named("moon");
    catalog.db.users().insert(&user).await.expect("profile");
    let other = catalog.db.users().insert_named("other").await;
    let reserved = InsertUser::named("star").handle;
    catalog
        .db
        .handles()
        .reserve(&reserved, "test")
        .await
        .expect("reserve");
    let attempt = async |owner_id, name: String, status| {
        catalog
            .call(
                routes::RESERVE,
                &ReserveName {
                    owner_id,
                    project_id: ProjectId::new(),
                    name,
                },
                status,
            )
            .await;
    };
    for name in [
        "s0urce0rigin".to_owned(),
        "bad_name".to_owned(),
        reserved.as_str().replace("star", "5tar"),
    ] {
        attempt(user.id, name, StatusCode::BAD_REQUEST).await;
    }
    attempt(other, user.handle.to_string(), StatusCode::CONFLICT).await;
    attempt(
        user.id,
        user.handle.as_str().replace("moon", "m00n"),
        StatusCode::CONFLICT,
    )
    .await;
    let key = catalog.hold(user.id, &user.handle).await;
    attempt(user.id, user.handle.to_string(), StatusCode::CONFLICT).await;
    for _ in 0..2 {
        catalog
            .call(routes::RELEASE, &key, StatusCode::NO_CONTENT)
            .await;
    }
    assert_eq!(
        catalog
            .db
            .users()
            .find_by_id(user.id)
            .await
            .expect("lookup")
            .expect("profile")
            .handle,
        user.handle
    );
    let next = catalog.hold(user.id, &user.handle).await;
    catalog
        .call(routes::CONFIRM, &key, StatusCode::NOT_FOUND)
        .await;
    catalog
        .call(routes::RELEASE, &key, StatusCode::NO_CONTENT)
        .await;
    catalog.success(routes::CONFIRM, &next).await;
}

/// A project-first pairing goes through an ordinary settings rename. Transfer
/// requires consent and changes neither address. Renaming leaves the URL intact.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn transfers_do_not_convey_profile_rights() {
    let catalog = Catalog::new().await;
    let db = &catalog.db;
    let owner = Browser::new_account(db).await;
    let other = Browser::new_account(db).await;
    let name = InsertUser::named("held").handle;
    let key = catalog.hold(owner.user_id, &name).await;
    let mut confirmed = catalog.success(routes::CONFIRM, &key).await;
    let account = AccountService::new(db.clone());
    let new_owner = other.owner(db).await;
    assert!(matches!(
        account.rename_handle(&new_owner, name.as_str()).await,
        Err(AccountError::Handle(HandlesError::Taken))
    ));
    let original = owner.owner(db).await;
    account
        .rename_handle(&original, name.as_str())
        .await
        .expect("pair");
    let mut transfer = TransferName {
        reservation: key,
        owner_revision: confirmed.owner_revision,
        new_owner_id: other.user_id,
        consenting_profile_id: None,
    };
    catalog
        .call(routes::TRANSFER, &transfer, StatusCode::CONFLICT)
        .await;
    transfer.consenting_profile_id = Some(other.user_id);
    catalog
        .call(routes::TRANSFER, &transfer, StatusCode::CONFLICT)
        .await;
    transfer.consenting_profile_id = Some(owner.user_id);
    confirmed.owner_revision += 1;
    assert_eq!(
        catalog.success(routes::TRANSFER, &transfer).await,
        confirmed
    );
    assert_eq!(
        db.users()
            .find_by_id(owner.user_id)
            .await
            .expect("lookup")
            .expect("profile")
            .handle,
        name
    );
    db.users()
        .age_handle_change(owner.user_id, 31)
        .await
        .expect("cooldown");
    account
        .rename_handle(&original, InsertUser::named("after").handle.as_str())
        .await
        .expect("rename");
    assert!(
        db.handles()
            .delete_released(&name)
            .await
            .expect("release")
            .is_none()
    );
    assert!(matches!(
        account.rename_handle(&new_owner, name.as_str()).await,
        Err(AccountError::Handle(HandlesError::Retired))
    ));
    catalog
        .call(routes::STATUS, &key, StatusCode::NOT_FOUND)
        .await;
    let moved = ProjectReservation {
        owner_id: other.user_id,
        ..key
    };
    assert_eq!(catalog.success(routes::STATUS, &moved).await, confirmed);
    let back = TransferName {
        reservation: moved,
        owner_revision: confirmed.owner_revision,
        new_owner_id: owner.user_id,
        consenting_profile_id: None,
    };
    assert_eq!(
        db.handles()
            .projects_of(other.user_id)
            .await
            .expect("export"),
        [confirmed]
    );
    let returned = catalog.success(routes::TRANSFER, &back).await;
    catalog
        .call(routes::TRANSFER, &transfer, StatusCode::CONFLICT)
        .await;
    assert_eq!(catalog.success(routes::STATUS, &key).await, returned);
}

/// Concurrent profiles and projects cannot both take one skeleton for
/// unrelated owners, even with different spellings.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn signup_and_competing_projects_have_one_winner() {
    let catalog = Catalog::new().await;
    let signup = InsertUser::named("moon");
    let request = async |prefix: &str, name: String| ReserveName {
        owner_id: catalog.db.users().insert_named(prefix).await,
        project_id: ProjectId::new(),
        name,
    };
    let first = request("first", signup.handle.to_string()).await;
    let second = request("second", signup.handle.as_str().replace("moon", "m00n")).await;
    let mut users = catalog.db.users();
    let (profile, a, b) = tokio::join!(
        users.insert(&signup),
        catalog.send(routes::RESERVE, &first, &catalog.secret),
        catalog.send(routes::RESERVE, &second, &catalog.secret),
    );
    assert!(matches!(profile, Ok(_) | Err(DatabaseError::Conflict(_))));
    let mut wins = usize::from(profile.is_ok());
    for response in [a, b] {
        assert!(matches!(
            response.status(),
            StatusCode::OK | StatusCode::CONFLICT
        ));
        wins += usize::from(response.status().is_success());
    }
    assert_eq!(wins, 1);
}

/// Cancellation racing confirmation either frees the unpaired name or reports
/// the confirmed binding. It must never acknowledge both outcomes.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn release_and_confirmation_are_mutually_exclusive() {
    let catalog = Catalog::new().await;
    let owner = catalog.db.users().insert_named("creator").await;
    let signup = InsertUser::named("unpaired");
    let key = catalog.hold(owner, &signup.handle).await;
    let (release, confirm) = tokio::join!(
        catalog.send(routes::RELEASE, &key, &catalog.secret),
        catalog.send(routes::CONFIRM, &key, &catalog.secret),
    );
    match (release.status(), confirm.status()) {
        (StatusCode::NO_CONTENT, StatusCode::NOT_FOUND) => {
            catalog
                .call(routes::STATUS, &key, StatusCode::NOT_FOUND)
                .await;
            catalog.db.users().insert(&signup).await.expect("freed");
        }
        (StatusCode::CONFLICT, StatusCode::OK) => {
            let confirmed = catalog.success(routes::STATUS, &key).await;
            assert_eq!(confirmed.expires_at, None);
            assert!(matches!(
                catalog.db.users().insert(&signup).await,
                Err(DatabaseError::Conflict(_))
            ));
        }
        pair => panic!("unexpected results: {pair:?}"),
    }
}
