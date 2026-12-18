//! Token exchange, refresh, revocation and `UserInfo`.

/// Live validation and delegated access.
mod exchange;
use exchange::GrantRef;

use super::{
    ACCESS_TOKEN_SECONDS, AuthScheme, Challenge, GrantType, OAuthCode, OAuthError, OidcApplication,
    OpaqueToken, Reject, Scope, Scopes, TokenPrefix, TokenType,
    policy::{ClientPolicy, PolicyRefusal},
};
use crate::{
    routes,
    security::{ApiError, DEVICE_LIFETIME_DAYS, RequestContext, SESSION_LIFETIME_DAYS},
};
use axum::{
    Form, Json,
    extract::{RawForm, State, rejection::RawFormRejection},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, de::DeserializeOwned};
use sourceorigin_common::{
    ClientId, SessionId, TokenId, UserId,
    admin::ClientResource,
    events::{
        CodeRedemptionFailure, DomainEvent, EventContext, GrantEvent, GrantRevocation,
        RevocationReason,
    },
    protocol::{
        challenge::{BearerChallenge, BearerCredentials, BearerError},
        claims::{
            AccessTokenClaims, Audience, AuthenticationClaims, IdTokenClaims, ProfileClaims,
            UserInfo,
        },
        oauth::{self, TokenResponse},
    },
};
use sourceorigin_database::{
    CodeRedemptionError, ConsumedAuthorizationCode, DatabaseTransaction, InsertRefreshFamily,
    InsertRefreshToken, RedeemedRefreshToken, RefreshOutcome, RefreshRedemption,
    RefreshRedemptionError, RefreshSuccessor, SessionAuthentication, SessionScope,
    StoredOidcClient, StoredSession, StoredUser,
};
use sourceorigin_telemetry::analytics::Signal;

/// What every token request sends besides its grant's own parameters. It is read
/// first, since the client is authenticated before its grant is looked at: a
/// failed authentication answers before a bad grant (RFC 6749 §5.2).
#[derive(Deserialize)]
struct TokenForm {
    /// Untrusted grant name, parsed once the client is authenticated.
    grant_type: String,
    /// Registered relying-party identifier.
    client_id: Option<String>,
}

/// The parameters of an `authorization_code` grant (RFC 6749 §4.1.3).
#[derive(Deserialize)]
struct CodeExchange {
    /// Opaque, one-use authorization code.
    code: String,
    /// The callback the authorization request named, exactly.
    redirect_uri: String,
    /// Secret verifier proving possession of the original PKCE challenge. Only a
    /// confidential client's code may have none.
    code_verifier: Option<String>,
    /// The resource the authorization request named, if the client repeats it.
    resource: Option<String>,
}

/// The parameters of a `refresh_token` grant (RFC 6749 §6).
#[derive(Deserialize)]
struct Refresh {
    /// Opaque refresh token to redeem.
    #[serde(rename = "refresh_token")]
    token: String,
    /// Space-separated scopes to narrow the grant to; all of it when absent.
    scope: Option<String>,
    /// The resource the grant was issued for, if the client repeats it.
    resource: Option<String>,
}

/// The parameters of a `client_credentials` grant (RFC 6749 §4.4.2).
#[derive(Deserialize)]
struct ClientCredentials {
    /// Space-separated scopes of the resource to ask for; every one the client
    /// was granted when absent.
    scope: Option<String>,
    /// The resource the token is for. Always named: an implicit "only one"
    /// would change meaning whenever another resource admits the client, which
    /// any resource's owner may do.
    resource: String,
}

impl ClientCredentials {
    /// The resource `resource` names, with the scopes of it `client` may
    /// request. A token for the client itself would let it call nothing, so
    /// there is no other target.
    fn target<'a>(&self, client: &'a StoredOidcClient) -> Result<&'a ClientResource, OAuthError> {
        (client.resources.iter())
            .find(|access| access.resource == self.resource)
            .ok_or_else(|| {
                OAuthCode::InvalidTarget.reject("this client has no access to the resource")
            })
    }

    /// The scopes the token carries: those asked for, each of which `access`
    /// must allow, or all it allows. Origin Auth's own scopes describe a user,
    /// which this grant has none of, so no resource allows them.
    fn scopes(&self, access: &ClientResource) -> Result<Scopes, OAuthError> {
        let Some(requested) = self.scope.as_deref() else {
            return Ok(Scopes::from_stored(&access.scopes)?);
        };
        let scopes = Scopes::parse(requested)?;
        if !scopes.allowed_by(&access.scopes) {
            return Err(OAuthCode::InvalidScope
                .reject("scope includes values this client was not granted for this resource"));
        }
        Ok(scopes)
    }
}

impl CodeExchange {
    /// Whether this request redeems the locked `code` for the authenticated
    /// `client_id`: the code was issued to it, for this `redirect_uri`, and this
    /// `code_verifier` matches its PKCE challenge, or neither was sent. Answers why
    /// it does not, with the rejection.
    fn redeems(
        &self,
        code: &ConsumedAuthorizationCode,
        client_id: &ClientId,
    ) -> Result<(), (CodeRedemptionFailure, OAuthError)> {
        if &code.client_id != client_id {
            return Err((
                CodeRedemptionFailure::WrongClient,
                OAuthCode::InvalidGrant.reject("code was issued to another client"),
            ));
        }
        if self.redirect_uri != code.redirect_uri {
            return Err((
                CodeRedemptionFailure::RedirectMismatch,
                OAuthCode::InvalidGrant
                    .reject("redirect_uri must match the one sent with the authorization request"),
            ));
        }
        match (&code.pkce_challenge, self.code_verifier.as_deref()) {
            (Some(challenge), verifier) => {
                sourceorigin_crypto::Pkce::verify(verifier.unwrap_or_default(), challenge).map_err(
                    |error| {
                        (
                            CodeRedemptionFailure::InvalidVerifier,
                            OAuthCode::InvalidGrant
                                .reject_with(format!("code_verifier is invalid: {error}"), error),
                        )
                    },
                )
            }
            (None, None) => Ok(()),
            (None, Some(_)) => Err((
                CodeRedemptionFailure::InvalidVerifier,
                OAuthCode::InvalidGrant.reject(
                    "code_verifier was sent, but the authorization request had no code_challenge",
                ),
            )),
        }
    }
}

impl Refresh {
    /// Permits refresh scope narrowing while rejecting additions to the original grant.
    fn scopes(&self, granted: &[String]) -> Result<Scopes, OAuthError> {
        let Some(requested) = self.scope.as_deref() else {
            return Ok(Scopes::from_stored(granted)?);
        };
        let scopes = Scopes::parse(requested)?;
        if !scopes.allowed_by(granted) {
            return Err(
                OAuthCode::InvalidScope.reject("scope cannot add values to the original grant")
            );
        }
        Ok(scopes)
    }
}

sourceorigin_telemetry::signal! {
    /// A token response the token endpoint sent, once its grant committed: an
    /// access token, with the other tokens it carried.
    pub(crate) struct TokensIssued in "tokens_issued", kept 390 days, ordered by (grant_type, client) {
        /// The grant, such as `refresh_token`.
        pub(crate) grant_type: &'static str,
        /// The client the tokens were issued to.
        pub(crate) client: ClientId,
        /// Whether it carried an ID token.
        pub(crate) id_token: bool,
        /// Whether it carried a refresh token.
        pub(crate) refresh_token: bool,
    }
}

/// What an access token says whoever it is for: its client, its audience, its
/// scopes and when it was issued. A user's grant adds who the user is
/// ([`TokenGrant::issue`]). A client's own token adds nothing, so it can never
/// carry a user's claims.
struct AccessGrant<'a> {
    /// The client the token is issued to.
    client: &'a ClientId,
    /// The client itself, or the resource, the token is for.
    audience: &'a str,
    /// The scopes granted.
    scopes: &'a Scopes,
    /// When the token is issued.
    issued_at: DateTime<Utc>,
}

impl AccessGrant<'_> {
    /// When the token expires.
    fn expires_at(&self) -> DateTime<Utc> {
        self.issued_at + Duration::seconds(ACCESS_TOKEN_SECONDS.into())
    }

    /// The claims of a token for `subject` that say nothing of a user: no
    /// session, no authentication and no profile.
    fn claims(
        &self,
        app: &OidcApplication,
        subject: String,
    ) -> AccessTokenClaims<Option<GrantRef>> {
        AccessTokenClaims {
            iss: app.issuer.clone(),
            sub: subject,
            aud: Audience::One(self.audience.to_owned()),
            client_id: self.client.clone(),
            jti: TokenId::new(),
            scope: self.scopes.wire().clone(),
            iat: self.issued_at,
            exp: self.expires_at(),
            nbf: None,
            authentication: AuthenticationClaims::default(),
            act: None,
            cnf: None,
            profile: ProfileClaims::default(),
            extra: None,
        }
    }

    /// The token response carrying `access_token` alone.
    fn response(&self, access_token: String) -> TokenResponse {
        TokenResponse {
            access_token,
            issued_token_type: None,
            token_type: AuthScheme::Bearer.as_str().to_owned(),
            expires_in: ACCESS_TOKEN_SECONDS,
            scope: self.scopes.wire().clone(),
            id_token: None,
            refresh_token: None,
        }
    }
}

/// Client-bound claim policy shared by every grant a user approved: code
/// exchanges, refreshes and device authorizations.
struct TokenGrant<'a> {
    /// Client identifier bound into the token claims.
    client: &'a ClientId,
    /// The client itself, or the resource, the access token is for.
    audience: &'a str,
    /// Granted or requested scope set.
    scopes: &'a Scopes,
    /// Client nonce echoed only in the ID token.
    nonce: Option<&'a str>,
    /// Session that authorized the grant: a browser's, or a device's own.
    session: SessionId,
    /// How that session had authenticated when the grant was approved.
    authentication: &'a SessionAuthentication,
    /// The original grant of a token addressed to a resource.
    reference: Option<GrantRef>,
}

impl TokenGrant<'_> {
    /// Signs access and optional ID tokens with only the claims allowed by granted scopes.
    fn issue(
        &self,
        app: &OidcApplication,
        user: &StoredUser,
        email: Option<&str>,
    ) -> Result<TokenResponse, OAuthError> {
        let Self {
            client,
            audience,
            scopes,
            nonce,
            session,
            authentication,
            reference,
        } = self;
        let grant = AccessGrant {
            client,
            audience,
            scopes,
            issued_at: Utc::now(),
        };
        let authentication = AuthenticationClaims {
            sid: Some(*session),
            auth_time: Some(authentication.auth_time),
            amr: authentication.amr.clone(),
            acr: Some(authentication.acr),
        };
        let profile = scopes.release(ProfileClaims {
            preferred_username: Some(user.handle.to_string()),
            name: Some(user.display_name.clone()),
            picture: user
                .picture
                .map(|picture| routes::pictures::url(&app.origin, picture)),
            profile_version: Some(user.profile_version),
            email: email.map(str::to_owned),
            email_verified: email.map(|_| true),
        });
        let keys = app.keys.current()?;
        let access_token = keys.sign(
            TokenType::Access,
            &AccessTokenClaims {
                authentication: authentication.clone(),
                profile: profile.clone(),
                extra: reference.clone(),
                ..grant.claims(app, user.id.to_string())
            },
        )?;
        let id_token = if scopes.contains(Scope::OpenId) {
            Some(keys.sign(
                TokenType::Id,
                &IdTokenClaims {
                    iss: app.issuer.clone(),
                    sub: user.id.to_string(),
                    aud: Audience::One(client.to_string()),
                    azp: None,
                    iat: grant.issued_at,
                    exp: grant.expires_at(),
                    nbf: None,
                    nonce: nonce.map(str::to_owned),
                    authentication,
                    profile,
                },
            )?)
        } else {
            None
        };
        Ok(TokenResponse {
            id_token,
            ..grant.response(access_token)
        })
    }
}

/// Refresh token and client identity supplied to the revocation endpoint.
#[derive(Deserialize)]
pub(super) struct RevokeForm {
    /// Opaque token whose refresh family should be revoked.
    token: String,
    /// Registered relying-party identifier.
    client_id: Option<String>,
}

impl OidcApplication {
    /// Authenticates the client, then reads its grant's own parameters and runs
    /// the grant. The match is exhaustive, so a grant the metadata advertises
    /// cannot go unhandled, and each grant gets exactly its parameters: a missing
    /// one is a malformed request.
    pub(super) async fn token(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        form: Result<RawForm, RawFormRejection>,
    ) -> Result<([(HeaderName, &'static str); 1], Json<TokenResponse>), OAuthError> {
        let RawForm(body) = form.map_err(|error| OAuthError::malformed(TOKEN_REQUEST, error))?;
        let form: TokenForm = Self::parameters(&body)?;
        let client = app
            .authenticate_client(&headers, form.client_id.as_deref())
            .await?;
        let grant = form.grant_type.parse::<GrantType>().map_err(|error| {
            let supported = GrantType::ALL.map(GrantType::as_str).join(", ");
            OAuthCode::UnsupportedGrantType
                .reject_with(format!("grant_type must be one of: {supported}"), error)
        })?;
        let request = context;
        let context = context.client(&client.id);
        let tokens = match grant {
            GrantType::AuthorizationCode => {
                app.exchange_code(Self::parameters(&body)?, &client.id, &context)
                    .await
            }
            GrantType::RefreshToken => {
                app.refresh(Self::parameters(&body)?, &client, &context)
                    .await
            }
            GrantType::DeviceCode => {
                app.redeem_device(Self::parameters(&body)?, &client.id, request)
                    .await
            }
            GrantType::TokenExchange => {
                app.exchange_token(Self::parameters(&body)?, &client.id, &context)
                    .await
            }
            GrantType::ClientCredentials => {
                app.client_credentials(&Self::parameters(&body)?, &client.id)
                    .await
            }
        }?;
        TokensIssued {
            grant_type: grant.as_str(),
            client: client.id.clone(),
            id_token: tokens.id_token.is_some(),
            refresh_token: tokens.refresh_token.is_some(),
        }
        .record();
        if let Err(error) = app.database.oidc().touch_client(&client.id).await {
            ApiError::log_error(&error);
        }
        Ok(([(header::PRAGMA, "no-cache")], Json(tokens)))
    }

    /// Issues the authenticated `client` an access token for itself (RFC 6749
    /// §4.4), for a resource it has access to: its subject is the client's ID
    /// (RFC 9068 §2.2), and it carries no session, authentication or profile. It
    /// comes with no refresh token, since the client's credentials get another,
    /// and no ID token, since nobody signed in. Nothing is stored and no event
    /// is recorded: the grant is the client's access, which granting it
    /// recorded; the endpoint's `tokens_issued` row counts it as any grant. The
    /// registration is read again with its row share-locked until the token is
    /// signed, so a change to the client or its access waits, or is seen.
    async fn client_credentials(
        &self,
        request: &ClientCredentials,
        client_id: &ClientId,
    ) -> Result<TokenResponse, OAuthError> {
        let mut tx = self.database.begin().await?;
        let policy = ClientPolicy::share(&mut tx, client_id).await?;
        let client = policy.client();
        if !client.enabled {
            return Err(PolicyRefusal::Unavailable.reject(OAuthCode::InvalidClient));
        }
        Self::registered_for(client, GrantType::ClientCredentials)?;
        let access = request.target(client)?;
        let scopes = request.scopes(access)?;
        let grant = AccessGrant {
            client: &client.id,
            audience: &access.resource,
            scopes: &scopes,
            issued_at: Utc::now(),
        };
        let claims = grant.claims(self, client.id.to_string());
        let access_token = self.keys.current()?.sign(TokenType::Access, &claims)?;
        tx.commit().await?;
        Ok(grant.response(access_token))
    }

    /// Reads the parameters `T` names from a token request's form `body`. One
    /// that is missing, or sent twice, is a malformed request.
    fn parameters<T: DeserializeOwned>(body: &[u8]) -> Result<T, OAuthError> {
        serde_urlencoded::from_bytes(body)
            .map_err(|error| OAuthError::malformed(TOKEN_REQUEST, error))
    }

    /// Exchanges a one-use code for the authenticated client after checking its client,
    /// redirect and PKCE binding, that the client's current policy still allows it,
    /// and that an untrusted client still has the user's consent, then records the
    /// grant. A replayed code has its refresh family revoked and committed before
    /// the rejection; a code redeemed with the wrong client, redirect or verifier
    /// expires, and is recorded, before it.
    async fn exchange_code(
        &self,
        request: CodeExchange,
        client_id: &ClientId,
        context: &EventContext,
    ) -> Result<TokenResponse, OAuthError> {
        let opaque = OpaqueToken::parse(TokenPrefix::AuthorizationCode, &request.code)?;
        let digests = self.accepted_digests(&opaque);
        let mut tx = self.database.begin().await?;
        if let Some(user) = tx.oidc().code_user(opaque.id, &digests).await? {
            tx.users().find_by_id_for_update(user).await?;
        }
        if let Some(code) = tx.oidc().lock_code(opaque.id, &digests).await?
            && let Err((reason, error)) = request.redeems(&code, client_id)
        {
            tx.oidc().expire_code(code.id).await?;
            let failed = DomainEvent::Grant(GrantEvent::CodeRedemptionFailed {
                client_id: client_id.clone(),
                reason,
            });
            return Err(Self::commit_rejection(tx, context, code.user_id, [failed], error).await);
        }
        let code = match tx.oidc().consume_code(opaque.id, &digests, client_id).await {
            Ok(code) => code,
            Err(error) => return Err(Self::code_rejection(tx, context, client_id, error).await),
        };
        Scopes::same_target(request.resource.as_deref(), &code.audience)?;
        let user = tx
            .users()
            .find_active_by_id_for_update(code.user_id)
            .await?
            .ok_or_else(|| OAuthCode::InvalidGrant.reject(ACCOUNT_DISABLED))?;
        let session = tx
            .sessions()
            .find_active_by_id_for_update(code.session_id)
            .await?
            .filter(|session| session.user_id == user.id)
            .ok_or_else(|| OAuthCode::InvalidGrant.reject(SESSION_ENDED))?;
        let policy = ClientPolicy::share(&mut tx, client_id).await?;
        policy
            .allows_code(&code)
            .map_err(|refusal| refusal.reject(OAuthCode::InvalidGrant))?;
        let family = InsertRefreshFamily {
            id: TokenId::new(),
            user_id: code.user_id,
            client_id: code.client_id.into(),
            session_id: session.id,
            authorization_code_id: Some(code.id),
            audience: code.audience,
            scopes: code.scopes,
            authentication: code.authentication,
        };
        self.issue_approved(tx, &policy, &user, family, code.nonce.as_deref(), context)
            .await
    }

    /// Issues the tokens of the grant `family` that `user` approved, from a code
    /// or a device authorization, inside `tx`, and commits: the client's
    /// `policy`, share-locked in `tx`, must still have the user's consent unless
    /// it is trusted. The ID token echoes `nonce`. The family is created when the
    /// grant gets a refresh token ([`Self::create_refresh`]), and the grant is
    /// recorded as issued in `context`.
    pub(super) async fn issue_approved(
        &self,
        mut tx: DatabaseTransaction<'_>,
        policy: &ClientPolicy,
        user: &StoredUser,
        family: InsertRefreshFamily,
        nonce: Option<&str>,
        context: &EventContext,
    ) -> Result<TokenResponse, OAuthError> {
        let client = policy.client();
        if family.audience == client.id.as_str()
            && !policy
                .consented(tx.oidc(), user.id, &family.audience, &family.scopes)
                .await?
        {
            return Err(OAuthCode::InvalidGrant.reject(CONSENT_WITHDRAWN));
        }
        let email = tx.oidc().primary_email(user.id).await?;
        let scopes = Scopes::from_stored(&family.scopes)?;
        let refreshes = client.grant_types.contains(&GrantType::RefreshToken)
            && scopes.contains(Scope::OfflineAccess);
        let reference = GrantRef::read(
            &mut tx,
            client,
            user.id,
            &family.audience,
            &family.scopes,
            refreshes.then_some(family.id),
        )
        .await?;
        let tokens = TokenGrant {
            reference,
            client: &client.id,
            audience: &family.audience,
            scopes: &scopes,
            nonce,
            session: family.session_id,
            authentication: &family.authentication,
        }
        .issue(self, user, email.as_deref())?;
        let (family_id, refresh_token) = self
            .create_refresh(&mut tx, refreshes, family)
            .await?
            .unzip();
        tx.record(
            context,
            Some(user.id),
            DomainEvent::Grant(GrantEvent::Issued {
                client_id: client.id.clone(),
                family_id,
                scopes: scopes.into_stored(),
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(TokenResponse {
            refresh_token,
            ..tokens
        })
    }

    /// Redeems the authenticated client's valid token, and commits replay or policy
    /// revocation before rejecting it. A public client's token rotates: the response
    /// carries its replacement. The same token presented again within seconds of
    /// its rotation, by a second tab or a retry, is answered with that same
    /// replacement. A confidential client keeps its token, so the response carries
    /// none. Neither writes anything but the renewal of a device's session, which
    /// every refresh makes ([`Self::refreshed_session`]), and a trusted client's
    /// implicit grant for the resource, when it has none yet. The new tokens report
    /// the grant's original authentication, not the session's current one (OIDC
    /// Core §12.2).
    async fn refresh(
        &self,
        request: Refresh,
        client: &StoredOidcClient,
        context: &EventContext,
    ) -> Result<TokenResponse, OAuthError> {
        let opaque = OpaqueToken::parse(TokenPrefix::RefreshToken, &request.token)?;
        let digests = self.accepted_digests(&opaque);
        let redemption = RefreshRedemption::from(client.kind);
        let mut tx = self.database.begin().await?;
        let redeemed = match tx
            .tokens()
            .redeem_refresh(opaque.id, &digests, client.id.as_str(), redemption)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                return Err(Self::refresh_rejection(tx, context, &client.id, error).await);
            }
        };
        if redeemed.client_id != client.id.as_str() {
            return Err(
                OAuthCode::InvalidGrant.reject("refresh_token was issued to another client")
            );
        }
        Scopes::same_target(request.resource.as_deref(), &redeemed.audience)?;
        let scopes = request.scopes(&redeemed.scopes)?;
        let user = tx
            .users()
            .find_by_id(redeemed.user_id)
            .await?
            .ok_or_else(|| OAuthCode::InvalidGrant.reject("the account no longer exists"))?;
        let session = self
            .refreshed_session(&mut tx, &redeemed, &opaque, context)
            .await?;
        let refresh_token = match &redeemed.outcome {
            RefreshOutcome::Kept => None,
            RefreshOutcome::Rotated => {
                let (token, raw) =
                    self.new_refresh(redeemed.family_id, session.expires_at, Some(&opaque))?;
                tx.tokens().insert_token(&token).await?;
                Some(raw)
            }
            RefreshOutcome::Retried(successor) => Some(self.rebuild_successor(&opaque, successor)?),
        };
        let email = tx.oidc().primary_email(user.id).await?;
        let tokens = TokenGrant {
            client: &client.id,
            reference: GrantRef::read(
                &mut tx,
                client,
                user.id,
                &redeemed.audience,
                &redeemed.scopes,
                Some(redeemed.family_id),
            )
            .await?,
            audience: &redeemed.audience,
            scopes: &scopes,
            nonce: None,
            session: session.id,
            authentication: &redeemed.authentication,
        }
        .issue(self, &user, email.as_deref())?;
        tx.commit().await?;
        Ok(TokenResponse {
            refresh_token,
            ..tokens
        })
    }

    /// The session of the refresh token `presented`, just `redeemed` in `tx` by
    /// the request of `context`. A device's session is renewed: it now ends
    /// [`SESSION_LIFETIME_DAYS`] from now, and [`DEVICE_LIFETIME_DAYS`] after its
    /// approval at the latest, and a token its client keeps is renewed with it,
    /// while a rotated token's successor takes the new end. A browser's session
    /// never extends.
    async fn refreshed_session(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        redeemed: &RedeemedRefreshToken,
        presented: &OpaqueToken,
        context: &EventContext,
    ) -> Result<StoredSession, OAuthError> {
        let ends = Utc::now() + Duration::days(i64::from(SESSION_LIFETIME_DAYS));
        let address = context.origin.client_ip;
        let device = tx
            .sessions()
            .renew_device(redeemed.session_id, ends, DEVICE_LIFETIME_DAYS, address)
            .await?;
        let Some(device) = device else {
            return tx
                .sessions()
                .find_by_id(redeemed.session_id)
                .await?
                .ok_or_else(|| OAuthCode::InvalidGrant.reject(SESSION_ENDED));
        };
        if redeemed.outcome == RefreshOutcome::Kept {
            let (digest, key) = self.token_digest(presented);
            tx.tokens()
                .renew_token(presented.id, device.expires_at, &digest, &key)
                .await?;
        }
        Ok(device)
    }

    /// Creates the refresh `family` of a grant just issued to `client` for
    /// `scopes`, and its first token, bounded by its session's lifetime, when the
    /// client has the refresh token grant and the scopes include
    /// `offline_access`. Returns the family and the encoded token, or `None`
    /// when the grant gets no refresh token.
    async fn create_refresh(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        refreshes: bool,
        family: InsertRefreshFamily,
    ) -> Result<Option<(TokenId, String)>, OAuthError> {
        if !refreshes {
            return Ok(None);
        }
        let session = tx
            .sessions()
            .find_active_by_id(family.session_id)
            .await?
            .ok_or_else(|| OAuthCode::InvalidGrant.reject(SESSION_ENDED))?;
        let (token, raw) = self.new_refresh(family.id, session.expires_at, None)?;
        tx.tokens().insert_family(&family, &token).await?;
        Ok(Some((family.id, raw)))
    }

    /// Generates a refresh token of `family_id`, accepted until `expires_at`, the
    /// end of its session. A family's first token is random; the
    /// successor of a rotated `predecessor` has its secret derived from the
    /// predecessor's, so a retry can be answered with it again
    /// ([`Self::rebuild_successor`]). Returns the row to insert and the encoded
    /// token.
    fn new_refresh(
        &self,
        family_id: TokenId,
        expires_at: DateTime<Utc>,
        predecessor: Option<&OpaqueToken>,
    ) -> Result<(InsertRefreshToken, String), OAuthError> {
        let opaque = match predecessor {
            None => OpaqueToken::new(TokenPrefix::RefreshToken)?,
            Some(predecessor) => {
                let id = TokenId::new();
                OpaqueToken {
                    id,
                    secret: self.digest_keys.successor(id, &predecessor.secret),
                    prefix: TokenPrefix::RefreshToken,
                }
            }
        };
        let (secret_digest, digest_key) = self.token_digest(&opaque);
        let token = InsertRefreshToken {
            id: opaque.id,
            family_id,
            secret_digest,
            digest_key,
            expires_at,
            predecessor_id: predecessor.map(|predecessor| predecessor.id),
        };
        Ok((token, opaque.encoded()))
    }

    /// The encoded `successor` that the rotation of `presented` issued moments
    /// ago, rebuilt from `presented`, since only its digest is stored. Fails only
    /// if the token digest key changed in between and no accepted key derives it
    /// any more: the refresh is then refused, and revokes nothing.
    fn rebuild_successor(
        &self,
        presented: &OpaqueToken,
        successor: &RefreshSuccessor,
    ) -> Result<String, OAuthError> {
        let secret = self
            .digest_keys
            .rebuild_successor(successor.id, &presented.secret, &successor.secret_digest)
            .ok_or_else(|| {
                OAuthCode::InvalidGrant
                    .reject("refresh_token was already replaced; use its replacement")
            })?;
        Ok(OpaqueToken {
            id: successor.id,
            secret,
            prefix: TokenPrefix::RefreshToken,
        }
        .encoded())
    }

    /// Revokes the authenticated client’s refresh family, concealing invalid-token existence.
    /// A device that signed in to the client with a code is signed out with it: its session
    /// is the client's alone, and holds nothing else once its grant ends.
    pub(super) async fn revoke(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        form: Result<Form<RevokeForm>, axum::extract::rejection::FormRejection>,
    ) -> Result<StatusCode, OAuthError> {
        let Form(form) =
            form.map_err(|error| OAuthError::malformed("revocation request", error))?;
        let client = app
            .authenticate_client(&headers, form.client_id.as_deref())
            .await?;
        if let Ok(opaque) = OpaqueToken::parse(TokenPrefix::RefreshToken, &form.token) {
            let digests = app.accepted_digests(&opaque);
            let mut tx = app.database.begin().await?;
            let id = client.id.as_str();
            if let Some(user) = tx
                .tokens()
                .refresh_token_user(opaque.id, &digests, id)
                .await?
            {
                tx.users().find_by_id_for_update(user).await?;
            }
            if let Some(family) = tx
                .tokens()
                .revoke_family_for_client_token(opaque.id, &digests, client.id.as_str())
                .await?
            {
                let context = context.client(&client.id);
                let revoked = DomainEvent::Grant(GrantEvent::Revoked {
                    client_id: client.id.clone(),
                    family_id: family.id,
                    reason: GrantRevocation::ClientRevoked,
                });
                tx.record(&context, Some(family.user_id), revoked).await?;
                let session = tx.sessions().find_by_id(family.session_id).await?;
                if session.is_some_and(|session| session.client_id.as_ref() == Some(&client.id)) {
                    let reason = RevocationReason::RelyingPartyLogout {
                        client_id: client.id.clone(),
                    };
                    let device = SessionScope::One(family.session_id);
                    tx.revoke_sessions(&context, family.user_id, device, &reason)
                        .await?;
                }
            }
            tx.commit().await?;
        }
        Ok(StatusCode::OK)
    }

    /// Verifies a bearer access token and exposes only its granted identity claims.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "Axum requires an owned HeaderMap extractor; synchronous verification borrows it."
    )]
    pub(super) fn userinfo(
        State(app): State<Self>,
        headers: HeaderMap,
    ) -> std::future::Ready<Result<Json<UserInfo>, OAuthError>> {
        std::future::ready(app.userinfo_response(&headers))
    }

    /// Builds scoped identity claims after synchronous verification of the supplied
    /// bearer token. A missing token is challenged without an error code, a
    /// malformed `Authorization` header with `invalid_request`, a rejected token
    /// with `invalid_token`, and one without the `openid` scope with
    /// `insufficient_scope` (RFC 6750 §3.1).
    fn userinfo_response(&self, headers: &HeaderMap) -> Result<Json<UserInfo>, OAuthError> {
        let bearer = || format!("send an access token as {} credentials", AuthScheme::Bearer);
        let values = headers.get_all(header::AUTHORIZATION);
        let token = match BearerCredentials::read(values.iter().map(HeaderValue::as_bytes)) {
            BearerCredentials::Token(token) => token,
            BearerCredentials::Missing => {
                return Err(OAuthCode::InvalidToken
                    .reject(bearer())
                    .challenged(Challenge::Bearer(BearerChallenge::default())));
            }
            BearerCredentials::Malformed => {
                return Err(OAuthCode::InvalidRequest
                    .reject(format!(
                        "the Authorization header is malformed: {}",
                        bearer()
                    ))
                    .challenged(Challenge::Bearer(BearerChallenge::error(
                        BearerError::InvalidRequest,
                    ))));
            }
        };
        let claims: AccessTokenClaims = self
            .keys
            .current()?
            .verify(token, &self.issuer, Utc::now())
            .map_err(|error| {
                OAuthCode::InvalidToken
                    .reject_with(format!("access token is invalid: {error}"), error)
                    .challenged(Challenge::Bearer(BearerChallenge::error(
                        BearerError::InvalidToken,
                    )))
            })?;
        let scopes = Scopes::from_wire(claims.scope);
        if !scopes.contains(Scope::OpenId) {
            let mut needed = oauth::Scopes::default();
            needed.insert(Scope::OpenId);
            return Err(OAuthCode::InsufficientScope
                .reject(format!(
                    "access token was not granted the {} scope",
                    Scope::OpenId
                ))
                .challenged(Challenge::Bearer(BearerChallenge {
                    scope: Some(needed),
                    ..BearerChallenge::error(BearerError::InsufficientScope)
                })));
        }
        Ok(Json(UserInfo {
            sub: claims.sub,
            profile: scopes.release(claims.profile),
        }))
    }

    /// Persists replay/policy revocation, recorded as a revoked grant, before
    /// returning the preserved redemption failure.
    async fn refresh_rejection(
        tx: DatabaseTransaction<'_>,
        context: &EventContext,
        client_id: &ClientId,
        error: RefreshRedemptionError,
    ) -> OAuthError {
        let (user_id, family_id, reason) = match error {
            RefreshRedemptionError::Replay { user_id, family_id } => {
                (user_id, family_id, GrantRevocation::RefreshReplay)
            }
            RefreshRedemptionError::Policy { user_id, family_id } => {
                (user_id, family_id, GrantRevocation::PolicyRejected)
            }
            RefreshRedemptionError::Invalid | RefreshRedemptionError::Database(_) => {
                return error.into();
            }
        };
        if reason == GrantRevocation::RefreshReplay {
            tracing::warn!(
                event = REFRESH_REPLAY_EVENT,
                %user_id,
                "refresh token replay rejected"
            );
        }
        let revoked = DomainEvent::Grant(GrantEvent::Revoked {
            client_id: client_id.clone(),
            family_id,
            reason,
        });
        Self::commit_rejection(tx, context, user_id, [revoked], error).await
    }

    /// Persists the family revocation of a replayed code, recording the replay and
    /// each revoked grant, before returning the preserved redemption failure. Access
    /// tokens already issued from the code cannot be revoked and simply expire.
    ///
    /// The browser session behind the code stays signed in: a leaked code exposes
    /// the client's callback, not the session cookie, and anyone holding the code
    /// could otherwise sign the user out of every application.
    async fn code_rejection(
        tx: DatabaseTransaction<'_>,
        context: &EventContext,
        client_id: &ClientId,
        error: CodeRedemptionError,
    ) -> OAuthError {
        let CodeRedemptionError::Replay {
            user_id,
            ref revoked_families,
        } = error
        else {
            return error.into();
        };
        tracing::warn!(
            event = CODE_REPLAY_EVENT,
            %user_id,
            "authorization code replay rejected"
        );
        let client_id = client_id.clone();
        let events: Vec<_> = std::iter::once(DomainEvent::Grant(GrantEvent::CodeReplayed {
            client_id: client_id.clone(),
        }))
        .chain(revoked_families.iter().map(|&family_id| {
            DomainEvent::Grant(GrantEvent::Revoked {
                client_id: client_id.clone(),
                family_id,
                reason: GrantRevocation::CodeReplay,
            })
        }))
        .collect();
        Self::commit_rejection(tx, context, user_id, events, error).await
    }

    /// Commits the revocation a rejected grant already made in `tx`, together with
    /// the `events` recording it, then returns the grant's `error`, or the database
    /// failure that prevented the commit.
    pub(super) async fn commit_rejection(
        mut tx: DatabaseTransaction<'_>,
        context: &EventContext,
        user_id: UserId,
        events: impl IntoIterator<Item = DomainEvent>,
        error: impl Into<OAuthError>,
    ) -> OAuthError {
        let committed = async {
            for event in events {
                tx.record(context, Some(user_id), event).await?;
            }
            tx.commit().await
        }
        .await;
        match committed {
            Ok(()) => error.into(),
            Err(source) => source.into(),
        }
    }
}

/// What a rejection calls a request to the token endpoint.
const TOKEN_REQUEST: &str = "token request";
/// Rejection of a grant whose account was disabled.
pub(super) const ACCOUNT_DISABLED: &str = "the account is disabled";
/// Rejection of a grant whose consent the user withdrew since they approved it.
const CONSENT_WITHDRAWN: &str = "the user withdrew consent for this application";
/// Rejection of a grant whose session ended.
pub(super) const SESSION_ENDED: &str = "the sign-in session behind this grant has ended";

/// Stable telemetry event name for refresh-token replay rejection.
const REFRESH_REPLAY_EVENT: &str = "auth.refresh_replay";
/// Stable telemetry event name for authorization-code replay rejection.
const CODE_REPLAY_EVENT: &str = "auth.code_replay";
