//! Changing signing keys.

use super::*;

/// Rotating the signing key checks its administrator as every change does, after
/// its last write and before committing: one whose rights were revoked, or whose
/// confirmation is stale, gets the refusal any change gets, and publishes nothing.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn signing_key_changes_check_their_administrator() {
    let harness = Harness::isolated().await;
    let service = harness.service();
    let keys = crate::KeyStore::new(
        harness.database.clone(),
        crate::tests::key_encryption_keys(),
    );
    let (refused, _) = harness.refused_changers().await;
    for (operator, refusal) in refused {
        let refused = service
            .rotate_signing_key(&operator, &keys, true, reason("Asked by email"))
            .await
            .expect_err("rotate");
        assert_refused(&refused, &refusal, "rotate");
    }
}
