//! How many usable registration tokens an account may have.

use super::*;
use crate::{
    account::{AccountError, AccountService},
    registration_tokens::{
        MAX_USABLE_REGISTRATION_TOKENS, NewRegistrationToken, RegistrationTokenError,
    },
};
use sourceorigin_common::clients::ClientKind;
use sourceorigin_crypto::InitialAccessToken;

/// An account that creates registration tokens in the developer console, and
/// that an operator creates them for.
struct Issuer {
    /// The scenario database.
    harness: Harness,
    /// The account's browser.
    browser: Browser,
}

impl Issuer {
    /// A new account without tokens.
    async fn new() -> Self {
        let harness = Harness::new().await;
        let browser = Browser::new_account(&harness.database).await;
        Self { harness, browser }
    }

    /// Settings for a token that lasts seven days and allows one registration.
    fn token() -> NewRegistrationToken {
        NewRegistrationToken::form("Notes".into(), "7d", "1").expect("token")
    }

    /// Creates a token as the account does in the console.
    async fn create(&self) -> Result<InitialAccessToken, AccountError> {
        let database = &self.harness.database;
        AccountService::new(database.clone())
            .create_registration_token(&self.browser.owner(database).await, Self::token())
            .await
    }

    /// Creates a token as an operator does at the terminal, for `owner` if any.
    async fn create_for(&self, owner: Option<UserId>) -> Result<InitialAccessToken, AdminError> {
        let (service, new, why) = (self.harness.service(), Self::token(), reason("Notes"));
        match owner {
            Some(owner) => {
                service
                    .create_account_registration_token(&cli(), owner, new, why)
                    .await
            }
            None => service.create_registration_token(&cli(), new, why).await,
        }
    }

    /// Asserts that neither the account nor an operator can create one more
    /// token for it.
    async fn assert_full(&self, case: &str) {
        let refused = self.create().await;
        assert!(
            matches!(
                refused,
                Err(AccountError::RegistrationToken(
                    RegistrationTokenError::QuotaExceeded
                ))
            ),
            "{case}: {refused:?}"
        );
        let refused = self.create_for(Some(self.browser.user_id)).await;
        assert!(
            matches!(
                refused,
                Err(AdminError::RegistrationToken(
                    RegistrationTokenError::QuotaExceeded
                ))
            ),
            "{case}: {refused:?}"
        );
    }

    /// The ID of one of the account's usable tokens.
    async fn usable(&self) -> TokenId {
        self.harness
            .service()
            .list_registration_tokens(&cli(), Some(self.browser.user_id))
            .await
            .expect("list")
            .into_iter()
            .find(|token| token.active(Utc::now()))
            .expect("a usable token")
            .id
    }

    /// Revokes one of the account's usable tokens.
    async fn revoke(&self) {
        self.harness
            .service()
            .revoke_registration_token(&cli(), self.usable().await, reason("Retired"))
            .await
            .expect("revoke");
    }

    /// Spends the only use of one of the account's usable tokens on a client.
    async fn spend(&self) {
        let database = &self.harness.database;
        let client = crate::tests::registration(ClientKind::Public, "https://notes.example");
        crate::tests::register(database, &client)
            .await
            .expect("client");
        let id = self.usable().await;
        let mut tx = database.begin().await.expect("transaction");
        let spent = tx.oidc().consume_initial_token(id, &client.id).await;
        assert!(spent.expect("consume"), "the token works");
        tx.commit().await.expect("commit");
    }
}

/// Two creations at once, the account's own and an operator's for it, take the
/// last place in turn, so one is refused. Other accounts' and operators' tokens
/// take none, and a token that is revoked, expires or has no uses left frees its.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_account_has_at_most_ten_usable_registration_tokens() {
    let issuer = Issuer::new().await;
    let database = &issuer.harness.database;
    let owner = issuer.browser.user_id;
    for _ in 1..MAX_USABLE_REGISTRATION_TOKENS {
        issuer.create().await.expect("within the quota");
    }
    let mut holder = database.begin().await.expect("transaction");
    let locked = holder.users().find_active_by_id_for_update(owner).await;
    locked.expect("lock").expect("account");
    let (own, operator, ()) =
        tokio::join!(issuer.create(), issuer.create_for(Some(owner)), async {
            holder.until_blocked(2).await;
            holder.commit().await.expect("commit");
        });
    assert!(
        matches!(
            (&own, &operator),
            (
                Ok(_),
                Err(AdminError::RegistrationToken(
                    RegistrationTokenError::QuotaExceeded
                ))
            ) | (
                Err(AccountError::RegistrationToken(
                    RegistrationTokenError::QuotaExceeded
                )),
                Ok(_)
            )
        ),
        "{own:?}, {operator:?}"
    );
    issuer.assert_full("at the limit").await;

    let other = Browser::new_account(database).await;
    for owner in [Some(other.user_id), None] {
        for _ in 0..MAX_USABLE_REGISTRATION_TOKENS {
            issuer.create_for(owner).await.expect("a place of its own");
        }
    }
    issuer
        .create_for(None)
        .await
        .expect("operators have no limit");

    issuer.revoke().await;
    issuer
        .create()
        .await
        .expect("a revoked token frees a place");
    issuer.assert_full("after a revocation").await;
    let id = issuer.usable().await;
    let expired = database.oidc().expire_initial_token(id).await;
    expired.expect("expire");
    issuer
        .create()
        .await
        .expect("an expired token frees a place");
    issuer.assert_full("after an expiry").await;
    issuer.spend().await;
    issuer
        .create()
        .await
        .expect("a used-up token frees a place");
    issuer.assert_full("after the last use").await;
}

/// An account over the limit keeps using its tokens, and creates another once
/// fewer than [`MAX_USABLE_REGISTRATION_TOKENS`] are usable.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_account_over_the_limit_keeps_its_registration_tokens() {
    let issuer = Issuer::new().await;
    for _ in 0..MAX_USABLE_REGISTRATION_TOKENS + 2 {
        let id = TokenId::new();
        let token = InitialAccessToken::generate(id).expect("token");
        let owner = Some(issuer.browser.user_id);
        issuer
            .harness
            .database
            .oidc()
            .create_initial_token(id, owner, token.digest().as_bytes(), "Notes", 3600, Some(1))
            .await
            .expect("seed");
    }
    issuer.assert_full("over the limit").await;
    issuer.spend().await;
    issuer.spend().await;
    issuer.assert_full("back at the limit").await;
    issuer.spend().await;
    issuer.create().await.expect("below the limit");
}
