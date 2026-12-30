//! Every read checks its administrator.

use super::*;
use sourceorigin_common::protocol::claims::Acr;
use sourceorigin_telemetry::analytics::Store;

impl Harness {
    /// Three administrators who may no longer read, with the refusal each gets:
    /// one whose rights were revoked, one whose session ended, and one whose
    /// session signed in without a passkey.
    pub(crate) async fn refused_readers(&self) -> [(Operator, AdminError); 3] {
        let (revoked, ended) = (self.admin().await, self.admin().await);
        let social = self
            .grant(self.signed_in(AuthenticationMethod::Federation).await)
            .await;
        self.service()
            .revoke_administrator(&cli(), revoked.user_id, reason("Asked by email"))
            .await
            .expect("revoke");
        let mut tx = self.database.begin().await.expect("transaction");
        ended.sign_out(&mut tx).await;
        tx.commit().await.expect("commit");
        let passkey = StepUpRequirement {
            acr: Some(Acr::PhishingResistant),
            max_age: None,
        };
        [
            (operator(revoked, Utc::now()), AdminError::NotAdministrator),
            (operator(ended, Utc::now()), AdminError::SessionEnded),
            (
                operator(social, Utc::now()),
                AdminError::StepUpRequired(passkey),
            ),
        ]
    }
}

/// A read reaches PostgreSQL only through [`AdminDatabase::read`], and ClickHouse
/// only through [`AdminAnalytics::read`]. Both refuse an administrator whose
/// rights were revoked, whose session ended, or whose session signed in without
/// a passkey.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL and TEST_ANALYTICS_URL: run `just db test`"]
async fn every_read_checks_its_administrator() {
    let harness = Harness::new().await;
    let database = harness.service().database;
    let analytics = AdminAnalytics::new(Store::test());
    for (operator, refusal) in harness.refused_readers().await {
        for (case, read) in [
            ("database", database.read(&operator).await.map(drop)),
            (
                "analytics",
                analytics.read(&database, &operator).await.map(drop),
            ),
        ] {
            assert_refused(&read.expect_err(case), &refusal, case);
        }
    }
}
