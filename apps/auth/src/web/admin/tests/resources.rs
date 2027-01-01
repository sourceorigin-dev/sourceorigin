//! The APIs registered as resources: registering one, defining its scopes,
//! granting and revoking a client's access, and deleting it.

use super::*;
use crate::{
    resources::ResourceEdit,
    tests::{api, change_resources},
    web::tests::value_after,
};
use sourceorigin_common::events::ResourceEvent;

/// An administrator registers an API, and a refused registration keeps what was
/// typed. Its page then defines a scope, lets a client request it and renames
/// the API, lists both with the links that remove them, which do, and deletes
/// it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn resources_are_registered_changed_and_deleted_from_the_dashboard() {
    let harness = Harness::new().await;
    let admin = harness.admin().await;
    let dashboard = harness
        .confirmed(&admin, "/resources/new", Utc::now())
        .await;
    let post = async |path: &str, fields: &[(&str, &str)]| {
        let url = format!("{DASHBOARD}{path}");
        dashboard
            .submit(&harness.dashboard, &url, fields, OWN_PAGE)
            .await
    };
    let identifier = format!("https://{}.example/api", UserId::new());
    let registration = |identifier: &'static str| {
        [
            ("identifier", identifier),
            ("display_name", "Notes API"),
            REASON,
        ]
    };
    let refused = html(post("/resources/new", &registration("notes")).await).await;
    assert!(refused.contains("is not an absolute URL"), "{refused}");
    assert!(refused.contains(r#"value="notes""#), "{refused}");
    let fields = [
        ("identifier", identifier.as_str()),
        ("display_name", "Notes API"),
        REASON,
    ];
    assert_eq!(
        redirect(&post("/resources/new", &fields).await),
        "/resources"
    );

    let service = AdminService::new(harness.database.clone(), true);
    let found = service
        .find_resource(&operator(), &identifier.parse().expect("identifier"))
        .await
        .expect("resource");
    assert_eq!(found.owner_id, None);
    let page = format!("/resources/{}", found.id);
    let list = html(harness.visit(&dashboard, "/resources").await).await;
    assert!(list.contains(&format!(r#"href="{page}""#)), "{list}");
    let client = crate::tests::registration(
        sourceorigin_common::clients::ClientKind::Public,
        "https://notes.example",
    );
    crate::tests::register(&harness.database, &client)
        .await
        .expect("client");
    for (path, fields) in [
        (
            "scopes/define",
            [("name", "notes:read"), ("description", "Read your notes")],
        ),
        (
            "access/grant",
            [("client", client.id.as_str()), ("scopes", "notes:read")],
        ),
        ("rename", [("display_name", "Notes"), ("unused", "")]),
    ] {
        let fields = [fields[0], fields[1], REASON];
        let saved = post(&format!("{page}/{path}"), &fields).await;
        assert_eq!(redirect(&saved), page, "{path}");
    }

    let shown = html(harness.visit(&dashboard, &page).await).await;
    let revoke = format!("{page}/access/revoke?client={}", client.id);
    let remove = format!("{page}/scopes/remove?scope=notes%3Aread");
    for expected in ["Read your notes", revoke.as_str(), remove.as_str()] {
        assert!(shown.contains(expected), "{expected}: {shown}");
    }
    for path in [&revoke, &remove] {
        assert_eq!(redirect(&post(path, &[REASON]).await), page, "{path}");
    }
    let detail = service
        .resource_detail(&operator(), found.id)
        .await
        .expect("detail");
    assert_eq!(detail.resource.display_name, "Notes");
    assert!(detail.scopes.is_empty() && detail.access.is_empty());

    let deleted = post(&format!("{page}/delete"), &[REASON]).await;
    assert_eq!(redirect(&deleted), "/resources");
    let list = html(harness.visit(&dashboard, "/resources").await).await;
    assert!(!list.contains(&identifier), "{list}");
}

/// An offer's links on a resource's page answer only the API the page listed:
/// once it is deleted, another registered at the same identifier, offering the
/// same scopes, is answered from its own links, whose page names it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn answers_apply_to_the_api_the_page_listed() {
    let harness = Harness::new().await;
    let database = &harness.database;
    let admin = harness.admin().await;
    let client = admin
        .register_app(
            database,
            sourceorigin_common::clients::ClientKind::Public,
            "https://notes.example",
        )
        .await;
    let (id, source) = api(database, &client, "notes:read").await;
    let page = format!("/resources/{id}");
    let dashboard = harness.confirmed(&admin, &page, Utc::now()).await;
    let accepted = async || {
        let detail = database.resources().detail(id).await.expect("detail");
        let outgoing = detail.expect("source").outgoing;
        let accepted = outgoing.iter().map(|offer| offer.accepted);
        accepted.collect::<Vec<_>>()
    };
    let link = async |answer: &str| {
        let shown = html(harness.visit(&dashboard, &page).await).await;
        let path = format!("{page}/offers/{answer}?");
        let query = value_after(&shown, &path).replace("&amp;", "&");
        format!("{path}{query}")
    };

    let first = Browser::new_account(database).await;
    let files = format!("https://{}.example/api", first.user_id);
    let deleted = first.offer_files(database, &files, source.as_str()).await;
    let earlier = [link("accept").await, link("decline").await];
    change_resources(database, async |resources| {
        resources.edit(deleted, ResourceEdit::Delete).await
    })
    .await
    .expect("delete");
    let second = Browser::new_account(database).await;
    second.offer_files(database, &files, source.as_str()).await;

    for path in &earlier {
        let status = harness.post(&dashboard, path, &[REASON]).await.status();
        assert_eq!(accepted().await, [false], "{path}: {status}");
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    for (answer, after) in [("accept", vec![true]), ("decline", vec![])] {
        let path = link(answer).await;
        let asked = html(harness.visit(&dashboard, &path).await).await;
        assert!(asked.contains(&files), "{asked}");
        let answered = harness.post(&dashboard, &path, &[REASON]).await;
        assert_eq!(redirect(&answered), page);
        assert_eq!(accepted().await, after);
    }
}

/// The pages confirming an answer to a delegation, or its end, say who manages
/// the other API and what the delegation allows, with no ID of either API.
/// Revoking one no longer there is not found, and records nothing.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn confirming_a_delegation_shows_who_manages_the_other_api() {
    let harness = Harness::new().await;
    let database = &harness.database;
    let admin = harness.admin().await;
    let client = admin
        .register_app(
            database,
            sourceorigin_common::clients::ClientKind::Public,
            "https://notes.example",
        )
        .await;
    let (notes, source) = api(database, &client, "notes:read").await;
    let owner = Browser::new_account(database).await;
    let files = format!("https://{}.example/api", owner.user_id);
    let target = owner.offer_files(database, &files, source.as_str()).await;
    let detail = database.resources().detail(notes).await.expect("detail");
    let terms = detail.expect("API").outgoing.remove(0).terms;
    let handle = terms.owner.and_then(|owner| owner.name).expect("handle");
    let account = format!(
        r#"<a href="/users/{}"><bdi>@{handle}</bdi></a>"#,
        owner.user_id
    );

    let dashboard = harness.confirmed(&admin, "/", Utc::now()).await;
    let mut revoke = String::new();
    for (api, change, manager) in [
        (notes, "offers/accept", account.as_str()),
        (notes, "offers/decline", &account),
        (target, "delegations/revoke", "Operators"),
    ] {
        let page = format!("/resources/{api}");
        let shown = html(harness.visit(&dashboard, &page).await).await;
        let path = format!("{page}/{change}?");
        let query = value_after(&shown, &path).replace("&amp;", "&");
        revoke = format!("{path}{query}");
        let asked = html(harness.visit(&dashboard, &revoke).await).await;
        let manager = format!("<dt>Managed by</dt><dd>{manager}</dd>");
        for said in [&manager, "Read your notes", "Read your files"] {
            assert!(asked.contains(said), "{change}: {said}: {asked}");
        }
        for id in [notes, target] {
            assert!(!asked.contains(&format!("<code>{id}")), "{asked}");
        }
    }
    let revoked = harness.post(&dashboard, &revoke, &[REASON]).await;
    assert_eq!(redirect(&revoked), format!("/resources/{target}"));
    let gone = harness.post(&dashboard, &revoke, &[REASON]).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    let filter = EventFilter {
        kind: Some("resource_delegation".into()),
        ..EventFilter::default()
    };
    let events = database.events().list(&filter, 100).await.expect("events");
    let revocations = events.iter().filter(|stored| {
        matches!(
            stored.event.known(),
            Some(DomainEvent::Resource(ResourceEvent::Delegation { resource_id, revoked: true, .. }))
                if *resource_id == target
        )
    });
    assert_eq!(revocations.count(), 1);
}
