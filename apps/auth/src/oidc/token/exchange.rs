//! OAuth token exchange (RFC 8693) and audience-bound introspection (RFC 7662).

use super::{
    AccessGrant, AccessTokenClaims, Audience, ClientId, ClientPolicy, DatabaseTransaction,
    DomainEvent, EventContext, Form, GrantEvent, HeaderMap, Json, OAuthCode, OAuthError,
    OidcApplication, Reject, Scopes, State, TokenId, TokenResponse, TokenType, UserId, Utc,
    oauth::{ACCESS_TOKEN_TYPE, ExchangeTokenType},
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{admin::Resource, clients::ClientKind, protocol::claims::Actor};

/// The grant behind a user's resource token, unchanged through every exchange.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct GrantRef {
    /// The app the user signed in to.
    #[serde(rename = "grant_client_id")]
    client: ClientId,
    /// The resource the user approved.
    #[serde(rename = "grant_aud")]
    audience: String,
    /// This consent's generation, replaced on reapproval after withdrawal.
    #[serde(rename = "grant_gen")]
    generation: TokenId,
    /// The refresh family, when revoking it also ends this grant.
    #[serde(rename = "grant_family", skip_serializing_if = "Option::is_none")]
    family: Option<TokenId>,
}

impl GrantRef {
    /// Resolves an approved resource grant. A token for the client itself
    /// cannot be exchanged.
    pub(super) async fn read(
        tx: &mut DatabaseTransaction<'_>,
        client: &ClientId,
        user: UserId,
        audience: &str,
        scopes: &[String],
        family: Option<TokenId>,
    ) -> Result<Option<Self>, OAuthError> {
        if audience == client.as_str() {
            return Ok(None);
        }
        let generation = tx
            .oidc()
            .grant_generation(user, client, audience, scopes)
            .await?
            .ok_or_else(|| OAuthCode::InvalidGrant.reject(super::CONSENT_WITHDRAWN))?;
        Ok(Some(Self {
            client: client.clone(),
            audience: audience.to_owned(),
            generation,
            family,
        }))
    }
}

/// A request to delegate a user's access to one other API.
#[derive(Deserialize)]
pub(super) struct Exchange {
    /// Signed access token received by the authenticated API.
    subject_token: String,
    /// The access token type URN.
    subject_token_type: ExchangeTokenType,
    /// The target API's identifier.
    resource: String,
    /// A subset of the scopes permitted for this hop.
    scope: Option<String>,
    /// Only access tokens are issued.
    requested_token_type: Option<ExchangeTokenType>,
    /// Unsupported alternative to the resource indicator.
    audience: Option<String>,
    /// The client itself must be the actor.
    actor_token: Option<String>,
    /// No actor token type is accepted either.
    actor_token_type: Option<String>,
}

impl Exchange {
    /// Rejects unsupported token types, actors and audience selection, naming the
    /// first parameter at fault.
    fn validate(&self) -> Result<(), OAuthError> {
        let description = if self.subject_token_type != ExchangeTokenType::Access {
            format!("subject_token_type must be {ACCESS_TOKEN_TYPE}")
        } else if self
            .requested_token_type
            .is_some_and(|kind| kind != ExchangeTokenType::Access)
        {
            format!("requested_token_type must be {ACCESS_TOKEN_TYPE}, or left out")
        } else if self.audience.is_some() {
            "audience is not supported; name the target API in resource".to_owned()
        } else if self.actor_token.is_some() {
            "actor_token is not supported; leave it out, as the authenticated client is the actor"
                .to_owned()
        } else if self.actor_token_type.is_some() {
            "actor_token_type is not supported; leave it out, as the authenticated client is the \
             actor"
                .to_owned()
        } else {
            return Ok(());
        };
        Err(OAuthCode::InvalidRequest.reject(description))
    }

    /// The permitted scopes, narrowed only if every requested scope is available.
    fn scopes(&self, permitted: super::oauth::Scopes) -> Result<Scopes, OAuthError> {
        let scopes = self.scope.as_deref().map(Scopes::parse).transpose()?;
        if permitted.is_empty()
            || scopes
                .as_ref()
                .is_some_and(|s| !s.wire().is_subset(&permitted))
        {
            return Err(
                OAuthCode::InvalidScope.reject("no delegation permits these scopes for this token")
            );
        }
        Ok(scopes.unwrap_or_else(|| Scopes::from_wire(permitted)))
    }
}

/// A token whose signature, audience and current authorization have been checked.
struct Inspected {
    /// The registered API that received it.
    resource: Resource,
    /// The signed claims.
    claims: AccessTokenClaims<Option<GrantRef>>,
    /// The account and its grant deadline, absent on a client credentials token.
    user: Option<(UserId, chrono::DateTime<Utc>)>,
}

/// The credentials and token sent to the introspection endpoint.
#[derive(Deserialize)]
pub(in crate::oidc) struct Introspect {
    /// The API's client, when repeated in the body.
    client_id: Option<String>,
    /// The access token to check.
    token: String,
}

/// A failed check reveals only that the token is inactive for this API.
#[derive(Serialize)]
pub(in crate::oidc) struct Introspection {
    /// Whether the API may rely on the returned claims.
    active: bool,
    /// The verified claims of an active token.
    #[serde(flatten)]
    claims: Option<AccessTokenClaims<Option<GrantRef>>>,
}

impl OidcApplication {
    /// Checks a signed token live for the API authenticated as `recipient`: its
    /// client, which is the latest actor, and every earlier actor must still be
    /// enabled.
    async fn inspect(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        recipient: &ClientId,
        token: &str,
    ) -> Result<Option<Inspected>, OAuthError> {
        let Ok(claims) = self
            .keys
            .current()?
            .verify::<AccessTokenClaims<Option<GrantRef>>>(token, &self.issuer, Utc::now())
        else {
            return Ok(None);
        };
        let Audience::One(audience) = &claims.aud else {
            return Ok(None);
        };
        let Some(resource) = tx
            .resources()
            .find_by_identifier(audience)
            .await?
            .filter(|api| api.client_id.as_ref() == Some(recipient))
        else {
            return Ok(None);
        };
        let Some(client) = tx
            .oidc()
            .find_client(claims.client_id.as_str())
            .await?
            .filter(|c| c.enabled)
        else {
            return Ok(None);
        };
        let earlier = claims.act.as_ref().and_then(|actor| actor.act.as_deref());
        for actor in std::iter::successors(earlier, |actor| actor.act.as_deref()) {
            if !tx
                .oidc()
                .find_client(&actor.sub)
                .await?
                .is_some_and(|actor| actor.enabled)
            {
                return Ok(None);
            }
        }
        let user = match (&claims.extra, claims.authentication.sid) {
            (Some(grant), Some(session)) => {
                let Ok(user) = claims.sub.parse::<UserId>() else {
                    return Ok(None);
                };
                let Some(deadline) = tx
                    .oidc()
                    .active_grant(
                        user,
                        session,
                        &grant.client,
                        &grant.audience,
                        grant.generation,
                        grant.family,
                    )
                    .await?
                else {
                    return Ok(None);
                };
                Some((user, deadline))
            }
            (None, None)
                if claims.sub == client.id.as_str()
                    && claims.act.is_none()
                    && client
                        .grant_types
                        .contains(&super::GrantType::ClientCredentials) =>
            {
                None
            }
            _ => return Ok(None),
        };
        if claims.act.is_none()
            && client
                .scopes_for(audience)
                .is_none_or(|allowed| !claims.scope.iter().all(|scope| allowed.contains(&scope)))
        {
            return Ok(None);
        }
        Ok(Some(Inspected {
            resource,
            claims,
            user,
        }))
    }

    /// Checks a token for the authenticated resource. A hint never changes the check.
    pub(in crate::oidc) async fn introspect(
        State(app): State<Self>,
        headers: HeaderMap,
        form: Result<Form<Introspect>, axum::extract::rejection::FormRejection>,
    ) -> Result<Json<Introspection>, OAuthError> {
        let Form(form) =
            form.map_err(|error| OAuthError::malformed("introspection request", error))?;
        let client = app
            .authenticate_client(&headers, form.client_id.as_deref())
            .await?;
        let mut tx = app.database.begin().await?;
        if client.kind != ClientKind::Confidential
            || !tx.resources().represents_api(&client.id).await?
        {
            return Err(OAuthCode::InvalidClient
                .reject("only an API's confidential client can inspect tokens"));
        }
        let claims = app
            .inspect(&mut tx, &client.id, &form.token)
            .await?
            .map(|token| token.claims);
        tx.commit().await?;
        Ok(Json(Introspection {
            active: claims.is_some(),
            claims,
        }))
    }

    /// Issues a delegated access token and records the exchange for the original
    /// user. Holds shared locks on the client, matching mappings and target
    /// scopes until the transaction ends.
    pub(super) async fn exchange_token(
        &self,
        request: Exchange,
        client_id: &ClientId,
        context: &EventContext,
    ) -> Result<TokenResponse, OAuthError> {
        let mut tx = self.database.begin().await?;
        let policy = ClientPolicy::share(&mut tx, client_id).await?;
        let client = policy.client();
        Self::registered_for(client, super::GrantType::TokenExchange)?;
        if !client.enabled || client.kind != ClientKind::Confidential {
            return Err(OAuthCode::InvalidClient.reject("exchange requires a confidential client"));
        }
        request.validate()?;
        let Some(Inspected {
            resource,
            claims,
            user: Some((user, deadline)),
        }) = self
            .inspect(&mut tx, client_id, &request.subject_token)
            .await?
        else {
            return Err(OAuthCode::InvalidGrant.reject("subject_token is not active for this API"));
        };
        if std::iter::successors(claims.act.as_ref(), |a| a.act.as_deref()).count() >= 3 {
            return Err(OAuthCode::InvalidRequest.reject("delegation is limited to three actors"));
        }
        let target = tx
            .resources()
            .find_by_identifier(&request.resource)
            .await?
            .filter(|api| api.id != resource.id)
            .ok_or_else(|| OAuthCode::InvalidTarget.reject("name another registered API"))?;
        let policy = tx
            .resources()
            .delegation_policy(resource.id, target.id)
            .await?;
        let scopes = request.scopes(policy.permitted(&claims.scope))?;
        let grant = AccessGrant {
            client: client_id,
            audience: &target.identifier,
            scopes: &scopes,
            issued_at: Utc::now(),
        };
        let exp = claims.exp.min(deadline).min(grant.expires_at());
        let expires_in = u32::try_from(exp.timestamp() - grant.issued_at.timestamp())
            .ok()
            .filter(|seconds| *seconds > 0)
            .ok_or_else(|| OAuthCode::InvalidGrant.reject("subject_token expired"))?;
        let actor = Actor {
            sub: client_id.to_string(),
            act: claims.act.map(Box::new),
        };
        let access_token = self.keys.current()?.sign(
            TokenType::Access,
            &AccessTokenClaims {
                exp,
                act: Some(actor.clone()),
                authentication: claims.authentication,
                extra: claims.extra,
                ..grant.claims(self, claims.sub)
            },
        )?;
        let response = TokenResponse {
            issued_token_type: Some(ExchangeTokenType::Access),
            expires_in,
            ..grant.response(access_token)
        };
        tx.record(
            context,
            Some(user),
            DomainEvent::Grant(GrantEvent::Exchanged {
                client_id: client_id.clone(),
                actor,
                source: resource.identifier,
                source_name: Some(resource.display_name),
                target: target.identifier,
                target_name: Some(target.display_name),
                scopes: scopes.into_stored(),
            }),
        )
        .await?;
        tx.commit().await?;
        Ok(response)
    }
}
