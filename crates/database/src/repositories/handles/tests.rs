//! Renames, reclaims and their races, against the schema's keys.
use crate::{Database, DatabaseError, InsertUser, repositories::UserRepository};
use sourceorigin_common::{Handle, UserId};

/// The schema's `handle_skeleton` computes the Rust `Skeleton` of every handle,
/// which the generated `skeleton` column, and so look-alike uniqueness, relies on.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn the_schema_computes_the_rust_skeleton() {
    let pool = Database::test_pool().await;
    for handle in [
        "s0urce0rigin",
        "source-origin",
        "rnoon",
        "vvave",
        "b0b-5am",
        "a1i-rn-vv-r-n",
        "plain",
    ] {
        let handle = Handle::parse(handle).expect("handle");
        let stored = sqlx::query_scalar!(
            r#"SELECT handle_skeleton($1) AS "skeleton!""#,
            handle.as_str()
        )
        .fetch_one(&pool)
        .await
        .expect("skeleton");
        assert_eq!(stored, handle.skeleton().as_str(), "{handle}");
    }
}

/// Two accounts renaming to one handle at once: exactly one gets it, whichever
/// commits first.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn concurrent_renames_to_one_handle_let_one_win() {
    let database = Database::test().await;
    let accounts = [InsertUser::named("race"), InsertUser::named("race")];
    for account in &accounts {
        database.users().insert(account).await.expect("user");
    }
    let wanted =
        Handle::parse(&format!("won-{}", &accounts[0].id.to_string()[24..])).expect("handle");
    let rename = async |user: UserId| -> Result<bool, DatabaseError> {
        let mut tx = database.begin().await?;
        tx.users().find_active_by_id_for_update(user).await?;
        if !tx.rename_handle(user, &wanted).await? {
            return Ok(false);
        }
        tx.commit().await?;
        Ok(true)
    };
    let (first, second) = tokio::join!(rename(accounts[0].id), rename(accounts[1].id));
    let won: Vec<bool> = [first, second]
        .into_iter()
        .map(|result| match result {
            Ok(won) => won,
            Err(DatabaseError::Conflict(_)) => false,
            Err(error) => panic!("rename failed: {error}"),
        })
        .collect();
    assert_eq!(won.iter().filter(|won| **won).count(), 1, "{won:?}");
    let winner = UserRepository::from_pool(&database.pool)
        .find_by_handle(&wanted)
        .await
        .expect("lookup")
        .expect("holder");
    assert_eq!(won[0], winner.id == accounts[0].id);
}

/// An account's current handle is never deleted. Once the account is purged its
/// handles stay without an owner, so no account claims them, until an operator
/// releases them.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn a_purged_accounts_handle_stays_taken_until_released() {
    let database = Database::test().await;
    let account = InsertUser::named("purged");
    database.users().insert(&account).await.expect("user");
    let release = async || {
        database
            .handles()
            .delete_released(&account.handle)
            .await
            .expect("delete")
    };
    let reuse = async || {
        database
            .users()
            .insert(&InsertUser {
                handle: account.handle.clone(),
                ..InsertUser::named("again")
            })
            .await
    };
    assert!(release().await.is_none(), "a current handle stays");
    let purge = async || {
        let mut tx = database.begin().await.expect("transaction");
        let purged = tx.deletions().purge(account.id).await.expect("purge");
        tx.commit().await.expect("commit");
        purged
    };
    assert!(purge().await);
    assert!(!purge().await, "the account is gone");
    let holder = database
        .handles()
        .holder(&account.handle)
        .await
        .expect("lookup")
        .expect("the handle stays");
    assert_eq!(holder.user_id, None, "without an owner");
    let refused = reuse().await;
    assert!(
        matches!(refused, Err(DatabaseError::Conflict(_))),
        "{refused:?}"
    );
    assert!(
        release().await.is_some(),
        "a purged account's handle is freed"
    );
    reuse().await.expect("a released handle is free");
}

/// Two accounts asking for each other's handles are both refused, without a
/// deadlock: neither releases its own handle first.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn swapping_handles_is_refused_without_a_deadlock() {
    let database = Database::test().await;
    let accounts = [InsertUser::named("swap"), InsertUser::named("swap")];
    for account in &accounts {
        database.users().insert(account).await.expect("user");
    }
    let rename = async |user: UserId, handle: &Handle| -> Result<bool, DatabaseError> {
        let mut tx = database.begin().await?;
        tx.users().find_active_by_id_for_update(user).await?;
        tx.rename_handle(user, handle).await
    };
    let (first, second) = tokio::join!(
        rename(accounts[0].id, &accounts[1].handle),
        rename(accounts[1].id, &accounts[0].handle)
    );
    assert!(matches!(first, Ok(false)), "{first:?}");
    assert!(matches!(second, Ok(false)), "{second:?}");
}

/// A locked lookup that waited for a rename reads the new handle with the new
/// profile version, not the handle its statement's snapshot saw.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn locked_lookups_read_a_rename_they_waited_for() {
    let pool = Database::test_pool().await;
    let database = Database { pool: pool.clone() };
    let account = InsertUser::named("locked");
    database.users().insert(&account).await.expect("user");
    let renamed = Handle::parse(&format!("now-{}", &account.id.to_string()[24..])).expect("handle");
    let mut rename = database.begin().await.expect("rename transaction");
    rename
        .users()
        .find_active_by_id_for_update(account.id)
        .await
        .expect("lock");
    assert!(
        rename
            .rename_handle(account.id, &renamed)
            .await
            .expect("rename")
    );
    let mut tx = crate::DatabaseTransaction::new(pool.begin().await.expect("lookup transaction"));
    let backend = Database::backend(&mut tx.inner).await;
    let lookup = tokio::spawn(async move {
        tx.users()
            .find_active_by_id_for_update(account.id)
            .await
            .expect("lookup")
            .expect("user")
    });
    Database::wait_for_lock(&pool, backend).await;
    rename.commit().await.expect("commit");
    let user = lookup.await.expect("lookup task");
    assert_eq!((user.handle, user.profile_version), (renamed, 2));
}

/// A hold expiring behind the confirmation's lock cannot be confirmed.
/// Another owner can immediately claim its skeleton with a new reservation.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn expired_attempts_do_not_follow_reassigned_names() {
    use sourceorigin_common::project_names::{ProjectId, ProjectReservation};
    let pool = Database::test_pool().await;
    let db = Database { pool: pool.clone() };
    let owner = db.users().insert_named("first").await;
    let other = db.users().insert_named("second").await;
    let name = InsertUser::named("moon").handle;
    let project = ProjectId::new();
    let mut tx = db.begin().await.expect("transaction");
    let held = tx
        .handles()
        .hold_project(owner, project, &name)
        .await
        .expect("hold")
        .expect("free");
    tx.commit().await.expect("commit");
    let key = ProjectReservation {
        owner_id: owner,
        project_id: project,
        reservation_id: held.reservation_id,
    };
    let mut tx = db.begin().await.expect("transaction");
    tx.handles()
        .lock_project(key)
        .await
        .expect("lock")
        .expect("held");
    sqlx::query!(
        "UPDATE handles SET hold_until = clock_timestamp() WHERE project_id = $1",
        project.as_uuid()
    )
    .execute(&mut *tx.inner)
    .await
    .expect("expire");
    assert!(!tx.handles().confirm_project(key).await.expect("too late"));
    tx.commit().await.expect("commit");
    assert!(
        db.handles()
            .project(owner, project)
            .await
            .expect("status")
            .is_none()
    );
    let alike = Handle::parse(&name.as_str().replace("moon", "m00n")).expect("look-alike");
    let next = ProjectId::new();
    let mut tx = db.begin().await.expect("transaction");
    let retry = tx
        .handles()
        .hold_project(owner, project, &InsertUser::named("retry").handle)
        .await
        .expect("reuse expired project ID")
        .expect("new hold");
    assert_ne!(retry.reservation_id, key.reservation_id);
    tx.rollback().await.expect("restore the expired hold");
    let mut tx = db.begin().await.expect("transaction");
    let replacement = tx
        .handles()
        .hold_project(other, next, &alike)
        .await
        .expect("hold")
        .expect("free");
    tx.commit().await.expect("commit");
    assert_ne!(replacement.reservation_id, key.reservation_id);
    let mut tx = db.begin().await.expect("transaction");
    assert!(!tx.handles().confirm_project(key).await.expect("stale"));
    tx.handles()
        .release_project(key)
        .await
        .expect("stale release");
    tx.commit().await.expect("commit");
    assert_eq!(
        db.handles().project(other, next).await.expect("lookup"),
        Some(replacement)
    );
}

/// Expiry releases only the project slot on a paired name. A confirmed
/// project survives its account's purge and the profile retention deadline.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn cleanup_preserves_each_independent_binding() {
    use sourceorigin_common::project_names::{ProjectId, ProjectReservation};
    let pool = Database::test_pool().await;
    let db = Database { pool: pool.clone() };
    let user = InsertUser::named("paired");
    db.users().insert(&user).await.expect("profile");
    let hold = async || {
        let mut tx = db.begin().await.expect("transaction");
        let project_id = ProjectId::new();
        let held = tx
            .handles()
            .hold_project(user.id, project_id, &user.handle)
            .await
            .expect("hold")
            .expect("paired");
        tx.commit().await.expect("commit");
        ProjectReservation {
            owner_id: user.id,
            project_id,
            reservation_id: held.reservation_id,
        }
    };
    let first = hold().await;
    sqlx::query!(
        "UPDATE handles SET hold_until = clock_timestamp() WHERE project_id = $1",
        first.project_id.as_uuid()
    )
    .execute(&pool)
    .await
    .expect("expire");
    let clean = async || {
        db.maintenance()
            .purge_expired_auth_state(1000)
            .await
            .expect("cleanup")
    };
    clean().await;
    let mut tx = db.begin().await.expect("lookup");
    assert!(
        tx.handles()
            .lock_project(first)
            .await
            .expect("lookup")
            .is_none()
    );
    tx.commit().await.expect("commit");
    assert_eq!(
        db.users()
            .find_by_id(user.id)
            .await
            .expect("lookup")
            .expect("profile")
            .handle,
        user.handle
    );
    let second = hold().await;
    let mut tx = db.begin().await.expect("transaction");
    assert!(tx.handles().confirm_project(second).await.expect("confirm"));
    assert!(tx.deletions().purge(user.id).await.expect("purge"));
    tx.commit().await.expect("commit");
    sqlx::query!(
        "UPDATE handles SET released_at = now() - interval '2 years' WHERE handle = $1",
        user.handle.as_str()
    )
    .execute(&pool)
    .await
    .expect("age profile");
    clean().await;
    assert!(
        db.handles()
            .delete_released(&user.handle)
            .await
            .expect("release")
            .is_none()
    );
    let collision = db
        .users()
        .insert(&InsertUser {
            handle: user.handle,
            ..InsertUser::named("new")
        })
        .await;
    assert!(matches!(collision, Err(DatabaseError::Conflict(_))));
}
