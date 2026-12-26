//! Focused name validation and database-backed `WebAuthn` ceremony invariants.

use super::*;
use super::{
    acceptance::{Acceptance, Accepted, CREDENTIAL_COUNTER_POINTER},
    ceremonies::{
        AuthenticationCeremony, Ceremony, ConfirmationCeremony, DiscoverCeremony,
        EnrollmentCeremony, RegistrationCeremony,
    },
    types::DisplayName,
};
use crate::{
    account::{AccountError, AccountService, Owner, Subject},
    security::ApiError,
    tests::{AUTH_ORIGIN, Browser, Replicas, json},
};
use axum::{
    body::Body,
    http::{Method, Request},
};
use serde::Serialize;
use serde_json::{Value, json};
use sourceorigin_common::{
    AccountStatus, AuthenticationMethod, Handle, TokenId, events::SignInFailure,
    protocol::claims::Acr,
};
use sourceorigin_crypto::Secret;
use sourceorigin_database::{InsertUser, SessionAuthentication, StoredSession};
use tower::ServiceExt;
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

mod confirmation;
mod counters;
mod registration;
mod related_pages;
mod sign_in;
mod telemetry;
mod validation;

/// The URL each ceremony is finished at, spelled as `assets/passkey.js` posts to it.
pub(crate) mod finish {
    /// Finishes a sign-in.
    pub(crate) const AUTHENTICATE: &str = "/webauthn/authenticate/finish";
    /// Finishes a signup.
    pub(crate) const REGISTER: &str = "/webauthn/register/finish";
    /// Finishes a confirmation of the session.
    pub(crate) const CONFIRM: &str = "/account/passkeys/confirm/finish";
    /// Finishes the enrollment of another passkey.
    pub(crate) const ENROLL: &str = "/account/passkeys/enroll/finish";
}

/// A software authenticator, capable of user verification and monotonic counters,
/// and the ID of the one credential it holds, which an account picker's challenge
/// lists for it.
pub(crate) struct SoftKey {
    /// The authenticator.
    authenticator: WebauthnAuthenticator<SoftPasskey>,
    /// Its credential's ID.
    credential_id: Vec<u8>,
}

/// Isolated account and counter-capable software authenticator for database
/// scenarios. The recovery scenarios use it too.
pub(crate) struct Fixture {
    /// Routes and persistence under test.
    app: PasskeyApplication,
    /// Where requests go: the passkey routes, or a replica of the whole service.
    router: Router,
    /// The software key that signs.
    key: SoftKey,
    /// HTTPS origin passed to the authenticator.
    origin: Url,
    /// Seeded account owning the software credential.
    pub(crate) user_id: UserId,
    /// Seeded passkey row used for rename and last-key removal checks.
    pub(crate) key_id: PasskeyId,
    /// Unique seeded username for identified authentication.
    pub(crate) username: String,
}
impl Fixture {
    /// Seeds an account and passkey in the explicitly configured isolated database.
    pub(crate) async fn new() -> Self {
        let database = Replicas::database().await;
        let origin = Url::parse(AUTH_ORIGIN).expect("origin");
        let config = crate::AuthConfig::test(&AUTH_ORIGIN.parse().expect("origin"));
        let keys = crate::KeyStore::new(database.clone(), Arc::clone(&config.key_encryption_keys))
            .start()
            .await
            .expect("signing keys");
        let oidc = OidcApplication::new(database.clone(), &config.oidc, keys).expect("OIDC app");
        let app = PasskeyApplication::new(database, &config.passkey, &config.email, oidc)
            .expect("passkey app");
        let account = InsertUser {
            display_name: "Test user".into(),
            ..InsertUser::named("key")
        };
        app.database.users().insert(&account).await.expect("user");
        let (user_id, username) = (account.id, account.handle.to_string());
        let (key_id, key) =
            Self::seed_passkey(&app, &origin, user_id, &username, "Original key").await;
        Self {
            router: app.clone().routes(),
            app,
            key,
            origin,
            user_id,
            key_id,
            username,
        }
    }
    /// Stores a new software authenticator's passkey named `name` for `user_id`.
    /// The authenticator supports UV and signed counters, but not resident
    /// credentials. Browser tests cover production resident signup; this uses the
    /// library's normal registration.
    async fn seed_passkey(
        app: &PasskeyApplication,
        origin: &Url,
        user_id: UserId,
        username: &str,
        name: &str,
    ) -> (PasskeyId, SoftKey) {
        let (challenge, state) = app
            .webauthn
            .start_passkey_registration(user_id.as_uuid(), username, "Test user", None)
            .expect("registration");
        let mut authenticator = WebauthnAuthenticator::new(SoftPasskey::new(true));
        let registration = authenticator
            .do_registration(origin.clone(), challenge)
            .expect("software registration");
        let key = app
            .webauthn
            .finish_passkey_registration(&registration, &state)
            .expect("verified registration");
        let id = PasskeyId::new();
        let credential_id = registration.raw_id.to_vec();
        app.database
            .passkeys()
            .insert(&InsertPasskey {
                id,
                credential_id: credential_id.clone(),
                user_id,
                credential: serde_json::to_value(key).expect("credential"),
                friendly_name: name.into(),
            })
            .await
            .expect("stored key");
        let key = SoftKey {
            authenticator,
            credential_id,
        };
        (id, key)
    }
    /// Signs with `key` from now on, and returns the one that signed until now.
    pub(crate) fn replace_key(&mut self, key: SoftKey) -> SoftKey {
        std::mem::replace(&mut self.key, key)
    }
    /// Stores another passkey named `name` on the account, and signs with it from
    /// now on.
    pub(crate) async fn switch_passkey(&mut self, name: &str) -> PasskeyId {
        let (id, key) =
            Self::seed_passkey(&self.app, &self.origin, self.user_id, &self.username, name).await;
        self.key = key;
        id
    }
    /// Sends the next requests to `router`, such as one of [`Replicas`].
    pub(crate) fn on(&mut self, router: &Router) -> &mut Self {
        self.router = router.clone();
        self
    }
    /// The scenario database.
    pub(crate) const fn database(&self) -> &Database {
        &self.app.database
    }
    /// Sends a JSON request from the auth origin with the supplied cookies.
    pub(crate) async fn request(
        &self,
        path: &str,
        method: Method,
        cookies: &str,
        body: Value,
    ) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::ORIGIN, AUTH_ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookies);
        self.send(request, body.to_string()).await
    }
    /// Sends `request` with the CSRF header and `body`.
    async fn send(&self, request: axum::http::request::Builder, body: String) -> Response {
        self.router
            .clone()
            .oneshot(
                request
                    .extension(RequestContext::TEST)
                    .header("x-sourceorigin-csrf", "1")
                    .body(Body::from(body))
                    .expect("request"),
            )
            .await
            .expect("response")
    }
    /// Starts a ceremony and returns its challenge JSON and browser-binding cookie.
    pub(crate) async fn start(&self, path: &str, cookies: &str, body: Value) -> (Value, String) {
        let response = self.request(path, Method::POST, cookies, body).await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = Self::cookie(&response);
        (json(response).await, cookie)
    }
    /// Starts a sign-in with the seeded account's handle, and returns its challenge
    /// JSON and browser-binding cookie.
    pub(crate) async fn start_sign_in(&self) -> (Value, String) {
        let handle = json!({ "handle": self.username });
        self.start("/webauthn/authenticate/start", "", handle).await
    }
    /// The body that finishes the ceremony `started` with `credential`.
    fn finishing(started: &Value, credential: impl Serialize) -> Value {
        json!({ "ceremony_id": started["ceremony_id"], "credential": credential })
    }
    /// Finishes the ceremony `started` at `path` with `credential`, sending only
    /// `cookies`, which must hold the ceremony's binding cookie for it to succeed.
    pub(crate) async fn finish(
        &self,
        path: &str,
        cookies: &str,
        started: &Value,
        credential: impl Serialize,
    ) -> Response {
        let body = Self::finishing(started, credential);
        self.request(path, Method::POST, cookies, body).await
    }
    /// [`Self::finish`], with the software credential's assertion.
    pub(crate) async fn sign(&mut self, path: &str, cookies: &str, started: &Value) -> Response {
        let assertion = self.assertion(started);
        self.finish(path, cookies, started, assertion).await
    }
    /// [`Self::finish`], naming the passkey the ceremony adds `name`.
    pub(crate) async fn finish_named(
        &self,
        path: &str,
        cookies: &str,
        started: &Value,
        credential: impl Serialize,
        name: &str,
    ) -> Response {
        let mut body = Self::finishing(started, credential);
        body["friendly_name"] = name.into();
        self.request(path, Method::POST, cookies, body).await
    }
    /// Schedules the seeded account's deletion, 30 days from now.
    async fn schedule_deletion(&self) {
        let mut tx = self.database().begin().await.expect("transaction");
        tx.users()
            .set_status(self.user_id, AccountStatus::Deleting)
            .await
            .expect("status");
        tx.deletions()
            .schedule(
                self.user_id,
                chrono::Utc::now() + chrono::Duration::days(30),
            )
            .await
            .expect("schedule");
        tx.commit().await.expect("commit");
    }
    /// Extracts the cookie pair from a response for the next simulated browser request.
    pub(crate) fn cookie(response: &Response) -> String {
        response.headers()[header::SET_COOKIE]
            .to_str()
            .expect("cookie")
            .split(';')
            .next()
            .expect("cookie pair")
            .to_owned()
    }
    /// Signs a started authentication challenge using the software credential.
    pub(crate) fn assertion(&mut self, started: &Value) -> PublicKeyCredential {
        self.assertion_for(self.origin.clone(), started)
    }
    /// Signs a started authentication challenge for a page on `origin`, within
    /// auth's RP ID. The software credential is not discoverable, so an account
    /// picker's challenge gets it listed, and the answer names its account as a
    /// discoverable one would.
    fn assertion_for(&mut self, origin: Url, started: &Value) -> PublicKeyCredential {
        let mut challenge: RequestChallengeResponse =
            serde_json::from_value(started["public_key"].clone())
                .expect("authentication challenge");
        let picker = challenge.public_key.allow_credentials.is_empty();
        if picker {
            challenge.public_key.allow_credentials = vec![webauthn_rs_proto::AllowCredentials {
                type_: "public-key".into(),
                id: self.key.credential_id.clone().into(),
                transports: None,
            }];
        }
        let mut credential = self
            .key
            .authenticator
            .do_authentication(origin, challenge)
            .expect("software assertion");
        if picker {
            credential.response.user_handle =
                Some(self.user_id.as_uuid().as_bytes().to_vec().into());
        }
        credential
    }
    /// Completes an identified login and returns the new session cookie.
    async fn login(&mut self) -> String {
        self.login_from("").await
    }
    /// Completes an identified login in a browser holding the `session` cookie pair,
    /// if any, and returns the session cookie it sets.
    async fn login_from(&mut self, session: &str) -> String {
        let (started, browser) = self.start_sign_in().await;
        let cookies = format!("{session}; {browser}");
        let path = finish::AUTHENTICATE;
        let response = self.sign(path, &cookies, &started).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        Self::cookie(&response)
    }
    /// Finds the active session a cookie pair names.
    pub(crate) async fn session(&self, cookie: &str) -> Option<StoredSession> {
        let secret = cookie
            .split_once('=')
            .and_then(|(_, value)| Secret::parse(value).ok())
            .expect("session cookie");
        self.app
            .database
            .sessions()
            .find_active_by_browser_secret(secret.digest().as_bytes())
            .await
            .expect("session lookup")
    }
    /// The owner of the session the `cookie` pair names, as a settings page
    /// finds them.
    pub(crate) async fn owner(&self, cookie: &str) -> Owner {
        AccountService::new(self.app.database.clone())
            .owner(RequestContext::TEST, &cookies(cookie))
            .await
            .expect("session lookup")
            .expect("signed in")
    }
    /// Signs the ceremony `start` begins with the signing key, from the browser
    /// the `cookie` pair names. Returns the assertion JSON and the browser's
    /// cookies, ceremony binding included.
    pub(crate) async fn prove(&mut self, start: &str, cookie: &str) -> (String, String) {
        let (started, browser) = self.start(start, cookie, json!({})).await;
        let assertion = Self::finishing(&started, self.assertion(&started));
        (assertion.to_string(), format!("{cookie}; {browser}"))
    }
    /// Proves a handoff to the admin dashboard with the signing key, as the
    /// owner of the session the `cookie` pair names, as auth's handoff page does.
    /// Returns the proof, or why it was refused.
    pub(crate) async fn prove_handoff(&mut self, cookie: &str) -> Result<AdminProof, ApiError> {
        let owner = self.owner(cookie).await;
        let (assertion, browser) = self.prove(routes::passkey::ADMIN_PROOF_START, cookie).await;
        self.app
            .verify_admin_proof(&cookies(&browser), &owner, &assertion)
            .await
    }
    /// Removes the passkey `id` as the owner of the session the `cookie` pair
    /// names, as the sign-in methods page does.
    pub(crate) async fn revoke(&self, cookie: &str, id: PasskeyId) -> Result<(), AccountError> {
        let subject = Subject::from(self.owner(cookie).await);
        AccountService::new(self.app.database.clone())
            .revoke_passkey(&subject, id)
            .await
    }
    /// Signs another browser in to the seeded account with a provider, which
    /// leaves its session unconfirmed.
    pub(crate) async fn social_sign_in(&self) -> Browser {
        Browser::sign_in_with(
            &self.app.database,
            self.user_id,
            AuthenticationMethod::Federation,
        )
        .await
    }
    /// Lists the events recorded about the seeded account, newest first.
    pub(crate) async fn events(&self) -> Vec<DomainEvent> {
        self.app
            .database
            .events()
            .known_history(self.user_id, 100)
            .await
    }
    /// Answers a started registration challenge with a fresh software credential.
    pub(crate) fn credential(&self, started: &Value) -> RegisterPublicKeyCredential {
        self.new_key(started).0
    }
    /// Answers a started registration challenge with a new software key, and
    /// returns the credential and the key, which can sign with it once given to
    /// [`Self::replace_key`]. Every registration requires a discoverable
    /// credential, which the software one is not, so the requirement is checked,
    /// then dropped: [`Self::assertion_for`] answers as a discoverable credential
    /// would.
    pub(crate) fn new_key(&self, started: &Value) -> (RegisterPublicKeyCredential, SoftKey) {
        let mut challenge: CreationChallengeResponse =
            serde_json::from_value(started["public_key"].clone()).expect("registration challenge");
        let selection = challenge
            .public_key
            .authenticator_selection
            .as_mut()
            .expect("authenticator selection");
        assert!(selection.require_resident_key, "a discoverable credential");
        selection.require_resident_key = false;
        let mut authenticator = WebauthnAuthenticator::new(SoftPasskey::new(true));
        let credential = authenticator
            .do_registration(self.origin.clone(), challenge)
            .expect("software registration");
        let key = SoftKey {
            authenticator,
            credential_id: credential.raw_id.to_vec(),
        };
        (credential, key)
    }
}

/// Headers carrying the browser's `cookies`.
fn cookies(cookies: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookies.parse().expect("cookies"));
    headers
}
