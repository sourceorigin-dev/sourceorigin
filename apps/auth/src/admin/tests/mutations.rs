//! How a change waits on locks and rechecks its caller after waiting.
//!
//! Each scenario holds a lock while a mutation waits for it, and every mutation
//! first takes the administrators lock, so each runs in a database of its own: no
//! other test's change queues behind the lock it holds, or holds one it waits for.

use super::*;
use crate::security::CONFIRMATION_MAX_AGE;

impl Harness {
    /// Two operators every change refuses, each with its refusal: one whose rights
    /// were revoked, and one whose last confirmation is too old. Then the second
    /// one, confirmed just now, whose changes go through.
    pub(super) async fn refused_changers(&self) -> ([(Operator, AdminError); 2], Operator) {
        let (admin, revoked) = (self.admin().await, self.admin().await);
        self.service()
            .revoke_administrator(&cli(), revoked.user_id, reason("Asked by email"))
            .await
            .expect("revoke");
        let stale = Utc::now() - Duration::minutes(10);
        let step_up = StepUpRequirement::passkey_within(CONFIRMATION_MAX_AGE);
        let refused = [
            (operator(revoked, Utc::now()), AdminError::NotAdministrator),
            (operator(admin, stale), AdminError::StepUpRequired(step_up)),
        ];
        (refused, operator(admin, Utc::now()))
    }
}

/// How long the caller of [`mutations_recheck_the_confirmation_after_waiting`]
/// stays confirmed after setup: longer than a loaded machine takes to start the
/// mutation and reach the logout's lock, and well short of
/// [`Database::TEST_WAIT`], which bounds the mutation's wait there.
const LEFT: Duration = Duration::seconds(10);

/// A mutation checks its caller's confirmation after its last write: one admitted
/// inside the window, that then waited for a logout holding the target's session
/// until the window ended, [`LEFT`] after setup, is refused with the step-up and
/// changes nothing.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn mutations_recheck_the_confirmation_after_waiting() {
    let harness = Harness::isolated().await;
    let admin = harness.admin().await;
    let user = harness.account().await;
    let mut logout = harness.database.begin().await.expect("transaction");
    user.sign_out(&mut logout).await;
    let service = harness.service();
    let reason = reason("Spam");
    let window = Duration::seconds(CONFIRMATION_MAX_AGE.into());
    let auth_time = Utc::now() - window + LEFT;
    let operator = operator(admin, auth_time);
    let (result, ()) = tokio::join!(
        service.disable_user(&operator, user.user_id, reason),
        async {
            logout.until_blocked(1).await;
            assert!(
                operator.confirmation_left() > Duration::zero(),
                "the mutation waits while its caller is still confirmed"
            );
            let expired = auth_time + window + Duration::milliseconds(10) - Utc::now();
            // wall-clock: the confirmation ends by the system clock, which paused
            // tokio time doesn't move.
            tokio::time::sleep(expired.to_std().unwrap_or_default()).await;
            logout.commit().await.expect("logout");
        }
    );
    assert!(
        matches!(result, Err(AdminError::StepUpRequired(_))),
        "{result:?}"
    );
    let stored = harness
        .database
        .users()
        .find_by_id(user.user_id)
        .await
        .expect("lookup")
        .expect("user");
    assert_eq!(stored.status, AccountStatus::Active);
}

/// A mutation waiting for its target holds no lock of its caller's, so a sign-in
/// that locks the target's account and then revokes the caller's session, as
/// switching accounts does, finishes first.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn waiting_mutations_hold_no_caller_locks() {
    let harness = Harness::isolated().await;
    let admin = harness.admin().await;
    let user = harness.account().await;
    let mut switch = harness.database.begin().await.expect("transaction");
    switch
        .users()
        .find_active_by_id_for_update(user.user_id)
        .await
        .expect("target lock");
    let service = harness.service();
    let reason = reason("Spam");
    let operator = operator(admin, Utc::now());
    let (result, ()) = tokio::join!(
        service.disable_user(&operator, user.user_id, reason),
        async {
            switch.until_blocked(1).await;
            admin.sign_out(&mut switch).await;
            switch.commit().await.expect("commit");
        }
    );
    assert!(
        matches!(result, Err(AdminError::SessionEnded)),
        "{result:?}"
    );
}

/// A mutation never waits for its caller's session, which the caller's own
/// sign-in or social linking may hold while it waits for the mutation's locks.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn mutations_never_wait_for_the_callers_session() {
    let harness = Harness::isolated().await;
    let admin = harness.admin().await;
    let user = harness.account().await;
    let mut linking = harness.database.begin().await.expect("transaction");
    linking
        .sessions()
        .find_active_by_id_for_update(admin.session_id)
        .await
        .expect("caller session lock");
    let reason = reason("Spam");
    let disabled = tokio::time::timeout(
        Database::TEST_WAIT,
        harness
            .service()
            .disable_user(&operator(admin, Utc::now()), user.user_id, reason),
    )
    .await
    .expect("the mutation does not wait for the caller's session");
    assert!(disabled.is_ok(), "{disabled:?}");
    linking.rollback().await.expect("rollback");
}
