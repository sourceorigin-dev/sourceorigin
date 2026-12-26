//! Focused parsing checks and database-backed OAuth/OIDC scenarios.

use super::*;
use crate::config::TokenDigestKey;
use crate::security::RequestContext;
use crate::tests::{
    AUTH_ORIGIN, Browser, Replicas, TlsListener, html, json, location, parameter, verified_address,
};
use crate::{AuthConfig, federation::FederationApplication, web::WebApplication};
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
    response::Response,
};
use base64::Engine;
use chrono::Utc;
use serde_json::{Value, json};
use sourceorigin_common::{
    AuthenticationMethod, Handle, PasskeyId, UserId,
    clients::{ClientKind, ClientRegistration, RedirectUris},
    events::{Actor, CodeRedemptionFailure, DomainEvent, RevocationReason},
    notifications::Notification,
    protocol::{
        claims::{AccessTokenClaims, Acr, IdTokenClaims},
        registered::RegisteredClaims,
    },
};
use sourceorigin_crypto::{Rs256Key, SigningKeySet};
use sourceorigin_telemetry::analytics::AnalyticsCapture;
use std::sync::Arc;
use tower::ServiceExt;
use url::Url;

mod app_removal;
mod authorization;
mod client_credentials;
mod device;
mod errors;
mod exchange;
mod logout;
mod platform;
mod policy;
mod protocol;
mod pushed;
mod registration;
mod resources;
mod sdk_client;
mod sdk_routes;
mod step_up;
mod tokens;

/// Database-backed OIDC scenario with a provisioned client and authenticated browser.
#[derive(Clone)]
struct Flow {
    /// Application under test, sharing the scenario database.
    app: OidcApplication,
    /// Where requests go: the OIDC routes and their pages, or a replica of the whole
    /// service.
    router: Router,
    /// The scenario's client, registered through [`ClientRegistry`](crate::ClientRegistry).
    client: ClientRegistration,
    /// The secret of a confidential scenario client.
    secret: Option<String>,
    /// Authenticated browser cookie pair sent by the scenario.
    cookie: String,
    /// Scenario account whose claims and grants are checked.
    user_id: UserId,
    /// Optional encoded credentials for a confidential scenario client.
    basic: Option<String>,
    /// Where the scenario's requests come from: [`RequestContext::TEST`], unless a
    /// scenario keeps its per-IP limits apart from the others'.
    context: RequestContext,
}
impl Flow {
    /// Creates a disposable account, client registration and persistent-key OIDC application.
    async fn new(confidential: bool, trusted: bool) -> Self {
        Self::at(AUTH_ORIGIN, confidential, trusted).await
    }

    /// Like [`Self::new`], for an issuer at `origin`.
    async fn at(origin: &str, confidential: bool, trusted: bool) -> Self {
        let db = Replicas::database().await;
        let browser = Browser::new_account(&db).await;
        let (user_id, cookie) = (browser.user_id, browser.cookie);
        verified_address(&db, user_id, &format!("{user_id}@example.com"), true).await;
        let client = ClientRegistration {
            kind: if confidential {
                ClientKind::Confidential
            } else {
                ClientKind::Public
            },
            trusted,
            ..crate::tests::registration(ClientKind::Public, "https://client.example")
        };
        let secret = crate::tests::register(&db, &client)
            .await
            .expect("register test OIDC client")
            .map(|secret| secret.expose().to_owned());
        let basic = secret.as_ref().map(|secret| {
            format!(
                "{} {}",
                AuthScheme::Basic.as_str(),
                base64::engine::general_purpose::STANDARD.encode(format!("{}:{secret}", client.id))
            )
        });
        let origin = origin.parse::<Origin>().expect("issuer");
        let config = AuthConfig::test(&origin);
        let federation =
            FederationApplication::new(db.clone(), &config.federation).expect("federation");
        let app = OidcApplication::new(
            db.clone(),
            &OidcConfig {
                origin: origin.clone(),
                digest_keys: Arc::new(TokenDigestKeys::new(TokenDigestKey::derive(&[7; 32]), None)),
                policies: config.oidc.policies.clone(),
                open_registration: false,
            },
            SigningKeys::new(SigningKeySet::single(
                Rs256Key::generate("oidc-tests").expect("RSA signing key"),
            )),
        )
        .expect("OIDC application");
        let passkeys = config.passkeys(db.clone(), app.clone()).expect("passkeys");
        Self {
            router: WebApplication::new(db, &config, app.clone(), federation, passkeys)
                .routes()
                .merge(app.clone().routes()),
            app,
            client,
            secret,
            cookie,
            user_id,
            basic,
            context: RequestContext::TEST,
        }
    }
    /// Sends `uri` as the `redirect_uri` of the scenario's later authorization and
    /// token requests, whatever the client registered.
    fn send_redirect_uri(&mut self, uri: &str) {
        self.client.redirect_uris =
            RedirectUris::new([uri.parse().expect("redirect URI")]).expect("one redirect URI");
    }
    /// The same scenario, sending its requests to `router`, such as one of [`Replicas`].
    fn on(&self, router: &Router) -> Self {
        Self {
            router: router.clone(),
            ..self.clone()
        }
    }
    /// Signs the scenario's browser in again with `method`, as a new session.
    async fn sign_in_again(&mut self, method: AuthenticationMethod) {
        self.cookie = Browser::sign_in_with(&self.app.database, self.user_id, method)
            .await
            .cookie;
    }
    /// Disables the scenario's account, without ending its sessions or grants.
    async fn disable(&self) {
        let mut tx = self.app.database.begin().await.expect("transaction");
        tx.users()
            .set_status(self.user_id, sourceorigin_common::AccountStatus::Disabled)
            .await
            .expect("disable");
        tx.commit().await.expect("commit");
    }
    /// Lists the events recorded about the scenario account, newest first.
    async fn events(&self) -> Vec<DomainEvent> {
        self.app
            .database
            .events()
            .known_history(self.user_id, 100)
            .await
    }

    /// The scenario account's notifications, newest first.
    async fn notifications(&self) -> Vec<Notification> {
        (self.app.database.notifications())
            .list(self.user_id, None, 50)
            .await
            .expect("notifications")
            .into_iter()
            .filter_map(|stored| stored.notification)
            .collect()
    }

    /// Dispatches an encoded protocol request, or a page's form, through the OIDC routes.
    async fn request(
        &self,
        method: Method,
        uri: &str,
        form: &[(&str, &str)],
        basic: Option<&str>,
    ) -> Response {
        let mut builder = Request::builder()
            .extension(self.context)
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &self.cookie)
            .header(header::ORIGIN, &self.app.issuer)
            .header("x-sourceorigin-csrf", "1");
        if let Some(basic) = basic {
            builder = builder.header(header::AUTHORIZATION, basic);
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form.iter().copied())
            .finish();
        let request = builder
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .expect("build test HTTP request");
        self.router
            .clone()
            .oneshot(request)
            .await
            .expect("dispatch OIDC HTTP request")
    }
    /// Accepts query authorization requests and returns OAuth errors for malformed input.
    async fn authorize(&self, scope: &str, prompt: Option<&str>) -> Response {
        self.authorize_with(Method::GET, scope, prompt, &[]).await
    }
    /// Builds an authorization request with optional hint or security parameter overrides.
    async fn authorize_with(
        &self,
        method: Method,
        scope: &str,
        prompt: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Response {
        let url = self.authorization_url(scope, prompt, extra);
        if method == Method::POST {
            self.post_query(&url, None).await
        } else {
            self.follow(&url).await
        }
    }
    /// Sends the browser to `url` at auth.
    async fn follow(&self, url: &Url) -> Response {
        let uri = format!("{}?{}", url.path(), url.query().expect("query"));
        self.request(Method::GET, &uri, &[], None).await
    }
    /// Resumes the pending authorization `transaction`, as after signing in.
    async fn resume(&self, transaction: &str) -> Response {
        let uri = format!(
            "{}?transaction={transaction}",
            routes::oidc::AUTHORIZE_RESUME
        );
        self.request(Method::GET, &uri, &[], None).await
    }
    /// Approves the pending authorization `transaction`, as the consent page's form does.
    async fn approve(&self, transaction: &str) -> Response {
        let form = [("transaction", transaction), ("decision", APPROVE_CONSENT)];
        self.request(Method::POST, routes::page::CONSENT, &form, None)
            .await
    }
    /// Pushes the scenario's authorization request with `basic` credentials.
    async fn push(&self, scope: &str, prompt: Option<&str>, basic: Option<&str>) -> Response {
        let mut url = self.authorization_url(scope, prompt, &[]);
        url.set_path(routes::oidc::PAR);
        self.post_query(&url, basic).await
    }
    /// Pushes the scenario's request with its credentials and returns its `request_uri`.
    async fn pushed(&self, scope: &str, prompt: Option<&str>) -> String {
        let response = self.push(scope, prompt, self.basic.as_deref()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = json(response).await;
        assert_eq!(body["expires_in"], PUSHED_REQUEST_SECONDS);
        body["request_uri"]
            .as_str()
            .expect("pushed request has a request_uri")
            .to_owned()
    }
    /// Brings a `request_uri` to the authorization endpoint as `client_id`, along
    /// with `extra` parameters, which must not override the pushed ones.
    async fn claim(&self, client_id: &str, request_uri: &str, extra: &[(&str, &str)]) -> Response {
        let mut url = Url::parse(&format!("{AUTH_ORIGIN}{}", routes::oidc::AUTHORIZE))
            .expect("parse authorization endpoint URL");
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("request_uri", request_uri)
            .extend_pairs(extra.iter().copied());
        self.follow(&url).await
    }
    /// Posts `url`'s query as a form to its path.
    async fn post_query(&self, url: &Url, basic: Option<&str>) -> Response {
        let owned: Vec<_> = url.query_pairs().into_owned().collect();
        let fields: Vec<_> = owned
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        self.request(Method::POST, url.path(), &fields, basic).await
    }
    /// The authorization endpoint with the scenario's request parameters, then `extra`.
    fn authorization_url(&self, scope: &str, prompt: Option<&str>, extra: &[(&str, &str)]) -> Url {
        let mut url = Url::parse(&format!("{AUTH_ORIGIN}/oauth/authorize"))
            .expect("parse authorization endpoint URL");
        url.query_pairs_mut().extend_pairs([
            ("response_type", ResponseType::Code.as_str()),
            ("client_id", self.client.id.as_str()),
            ("redirect_uri", self.client.redirect_uris[0].as_str()),
            ("scope", scope),
            ("state", "test-state"),
            ("nonce", "test-nonce"),
            ("code_challenge_method", CodeChallengeMethod::S256.as_str()),
            (
                "code_challenge",
                &sourceorigin_crypto::Pkce::challenge(Self::verifier()),
            ),
        ]);
        if let Some(prompt) = prompt {
            url.query_pairs_mut().append_pair("prompt", prompt);
        }
        url.query_pairs_mut().extend_pairs(extra.iter().copied());
        url
    }
    /// The scenario's `openid` request with `pairs` set, replacing any of the same
    /// name, and those named in `removed` left out.
    fn altered_url(&self, pairs: &[(&str, &str)], removed: &[&str]) -> Url {
        let mut url = self.authorization_url(Scope::OpenId.as_str(), None, &[]);
        let kept: Vec<_> = url
            .query_pairs()
            .into_owned()
            .filter(|(name, _)| {
                !removed.contains(&name.as_str()) && !pairs.iter().any(|(set, _)| set == name)
            })
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(kept)
            .extend_pairs(pairs.iter().copied());
        url
    }
    /// Returns the valid PKCE verifier used by database-backed scenarios.
    fn verifier() -> &'static str {
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
    }
    /// Reads a redirect back to the client, which must name this issuer in `iss` (RFC 9207).
    fn client_redirect(&self, response: &Response) -> Url {
        self.issued(location(response))
    }
    /// Returns an authorization response URL after checking its `iss`.
    fn issued(&self, url: Url) -> Url {
        assert_eq!(parameter(&url, "iss"), self.app.issuer);
        url
    }
    /// Completes explicit consent when needed and extracts the issued authorization code.
    async fn code(&self, scopes: &str) -> String {
        let response = self.authorize(scopes, None).await;
        parameter(&self.consent(response).await, "code")
    }
    /// Follows an authorization response through consent, when needed, to the client
    /// redirect, whose `iss` it checks.
    async fn consent(&self, response: Response) -> Url {
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let mut destination = location(&response);
        if destination.path() == routes::page::CONSENT {
            let response = self.approve(&parameter(&destination, "transaction")).await;
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            destination = location(&response);
        }
        self.issued(destination)
    }
    /// Exchanges a scenario code with the requested verifier and client credentials.
    async fn exchange(&self, code: &str, verifier: &str, basic: Option<&str>) -> Response {
        self.request(
            Method::POST,
            "/oauth/token",
            &[
                ("grant_type", GrantType::AuthorizationCode.as_str()),
                ("client_id", self.client.id.as_str()),
                ("redirect_uri", self.client.redirect_uris[0].as_str()),
                ("code", code),
                ("code_verifier", verifier),
            ],
            basic,
        )
        .await
    }
    /// Exchanges `code` with the valid verifier and the scenario's credentials.
    async fn redeem(&self, code: &str) -> Response {
        self.exchange(code, Self::verifier(), self.basic.as_deref())
            .await
    }
    /// Asks the token endpoint for `grant` with `fields`, as the scenario's client.
    async fn grant(&self, grant: GrantType, fields: &[(&str, &str)]) -> Response {
        let mut form = vec![
            ("grant_type", grant.as_str()),
            ("client_id", self.client.id.as_str()),
        ];
        form.extend_from_slice(fields);
        self.request(
            Method::POST,
            routes::oidc::TOKEN,
            &form,
            self.basic.as_deref(),
        )
        .await
    }
    /// Signs in for `scopes`, which include `openid`, and returns the token response
    /// with the ID token's claims.
    async fn tokens(&self, scopes: &str) -> (Value, Value) {
        let code = self.code(scopes).await;
        self.id_token(self.redeem(&code).await).await
    }
    /// The refresh token of a sign-in for `scopes`, as [`Self::tokens`] makes one.
    async fn refresh_token(&self, scopes: &str) -> String {
        Self::text(&self.tokens(scopes).await.0, "refresh_token").to_owned()
    }
    /// The text `answer`, a JSON object, holds as `name`.
    fn text<'a>(answer: &'a Value, name: &str) -> &'a str {
        answer[name].as_str().expect(name)
    }
    /// The claims `T` of the token `tokens` holds as `name`, which auth signed.
    fn verified<T: RegisteredClaims + serde::de::DeserializeOwned>(
        &self,
        tokens: &Value,
        name: &str,
    ) -> T {
        let keys = self.app.keys.current().expect("fresh keys");
        keys.verify(Self::text(tokens, name), &self.app.issuer, Utc::now())
            .expect(name)
    }
    /// The verified claims of the access token in `tokens`.
    fn access(&self, tokens: &Value) -> AccessTokenClaims {
        self.verified(tokens, "access_token")
    }
    /// Verifies the ID token of a successful token response and returns the response
    /// with the token's claims.
    async fn id_token(&self, response: Response) -> (Value, Value) {
        assert_eq!(response.status(), StatusCode::OK);
        let tokens = json(response).await;
        let claims: IdTokenClaims = self.verified(&tokens, "id_token");
        (tokens, serde_json::to_value(claims).expect("claims"))
    }
    /// An `id_token_hint` auth signed with `claims`.
    fn hint(&self, claims: &Value) -> String {
        let keys = self.app.keys.current().expect("fresh keys");
        keys.sign(TokenType::Id, claims).expect("sign hint")
    }
    /// The steps `analytics` counted, in order. Panics if a row holds anything but
    /// this client and its step.
    fn counted_steps(&self, analytics: &AnalyticsCapture) -> Vec<String> {
        let rows = analytics.rows("authorization_steps");
        rows.iter()
            .map(|row| {
                let step = Self::text(row, "step");
                assert_eq!(*row, json!({"client": self.client.id, "step": step}));
                step.to_owned()
            })
            .collect()
    }
    /// Removes the scenario's app from its account, as the owner does.
    async fn remove_app(&self) {
        crate::account::AccountService::new(self.app.database.clone())
            .remove_app(&self.owner().await.into(), &self.client.id)
            .await
            .expect("remove");
    }
    /// The scenario's account, as the owner of its browser session.
    async fn owner(&self) -> crate::account::Owner {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, self.cookie.parse().expect("cookie"));
        crate::account::AccountService::new(self.app.database.clone())
            .owner(RequestContext::TEST, &headers)
            .await
            .expect("session lookup")
            .expect("signed in")
    }
    /// Asserts that a token response rejected its grant as `invalid_grant`.
    async fn assert_invalid_grant(response: Response) {
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            json(response).await["error"],
            OAuthCode::InvalidGrant.as_str()
        );
    }
    /// Sends an RP-initiated logout with `fields`, as an application posts it to the
    /// end-session endpoint, which answers the page asking to confirm it. Answers
    /// that page's text.
    async fn logout_page(&self, fields: &[(&str, &str)]) -> String {
        let page = self
            .request(Method::POST, routes::oidc::LOGOUT, fields, None)
            .await;
        assert_eq!(page.status(), StatusCode::OK);
        html(page).await
    }
    /// Shows the logout page for `fields`, then confirms it by posting the hidden
    /// fields the page rendered, as its form does, answering the confirmation's
    /// response.
    async fn log_out(&self, fields: &[(&str, &str)]) -> Response {
        let page = self.logout_page(fields).await;
        let rendered = Self::hidden_fields(&page);
        for (name, _) in fields {
            assert!(rendered.iter().any(|(field, _)| field == name), "{page}");
        }
        let rendered: Vec<_> = rendered
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        self.request(Method::POST, routes::page::LOGOUT, &rendered, None)
            .await
    }
    /// The hidden fields of `page`'s forms, by name, their values unescaped.
    fn hidden_fields(page: &str) -> Vec<(String, String)> {
        page.split(r#"<input type="hidden" name=""#)
            .skip(1)
            .map(|input| {
                let (name, rest) = input.split_once('"').expect("field name");
                let value = rest
                    .strip_prefix(r#" value=""#)
                    .and_then(|rest| rest.split_once('"'))
                    .map_or("", |(value, _)| value);
                let value = value
                    .replace("&quot;", "\"")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&");
                (name.to_owned(), value)
            })
            .collect()
    }
    /// Rotates a scenario refresh token using its registered client credentials.
    async fn refresh(&self, token: &str) -> Response {
        self.grant(GrantType::RefreshToken, &[("refresh_token", token)])
            .await
    }
}

/// Existing scope strings exercise the HTTP wire contract independently of enum serialization.
const EMAIL_REFRESH_SCOPES: &str = "openid email offline_access";
/// Identity and session-bounded refresh requested together.
const REFRESH_SCOPES: &str = "openid offline_access";
/// Public-profile scope fixture.
const PROFILE_SCOPES: &str = "openid profile";
/// Profile claims with a refresh token.
const PROFILE_REFRESH_SCOPES: &str = "openid profile offline_access";
/// Verified-email scope fixture.
const EMAIL_SCOPES: &str = "openid email";
/// Unregistered extension scope fixture used to check rejection.
const UNGRANTED_SCOPES: &str = "openid admin";

/// Existing approve form spelling, independent of the JSON-only consent enum.
const APPROVE_CONSENT: &str = "approve";
