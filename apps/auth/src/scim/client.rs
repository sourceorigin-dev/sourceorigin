//! Auth as a SCIM client (RFC 7644): the requests that bring an app's user for
//! an account to the desired state.

use super::{Desired, ScimPatch, ScimUser};
use crate::deliveries::{DeliveryError, Failure, OutboundClient};
use axum::http::{
    Method, StatusCode,
    header::{ACCEPT, CONTENT_TYPE},
};
use reqwest::RequestBuilder;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sourceorigin_common::{ErrorChain, UserId};
use sourceorigin_database::ScimResource;
use url::Url;

/// The SCIM media type (RFC 7644 §8.1), of every request and response body.
const SCIM_JSON: &str = "application/scim+json";
/// The most of a response's body read: a SCIM User or a one-user list.
const RESPONSE_LIMIT: usize = 64 * 1024;

/// One app's SCIM endpoint, with the bearer token it takes.
pub(crate) struct ScimEndpoint<'a> {
    /// Sends requests to public HTTPS addresses only.
    outbound: &'a OutboundClient,
    /// `/Users` under the app's base URL.
    users: Url,
    /// The bearer token, opened for this send.
    token: &'a str,
}

/// What reconciling an account changed in what auth knows of the app's user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reconciled {
    /// The app holds this user for the account now.
    Saved(ScimResource),
    /// The app holds no user for the account now.
    Forgotten,
    /// Nothing changed.
    Unchanged,
}

/// A SCIM list response (RFC 7644 §3.4.2), of which only the IDs are read.
#[derive(Deserialize)]
struct ListResponse {
    /// The users found.
    #[serde(rename = "Resources", default)]
    resources: Vec<Identified>,
}

/// A SCIM resource, of which only its ID is read.
#[derive(Deserialize)]
struct Identified {
    /// The app's ID for it.
    id: String,
}

impl<'a> ScimEndpoint<'a> {
    /// The endpoint under `base_url`, taking `token`, sent through `outbound`.
    ///
    /// # Errors
    ///
    /// Fails permanently with [`Failure::InvalidDestination`] for a base URL that
    /// does not parse or cannot have a path.
    pub(crate) fn new(
        outbound: &'a OutboundClient,
        base_url: &str,
        token: &'a str,
    ) -> Result<Self, DeliveryError> {
        let invalid = DeliveryError::Permanent(Failure::InvalidDestination);
        let mut users = Url::parse(base_url).map_err(|error| {
            tracing::error!(error = %ErrorChain(&error), "stored SCIM base URL does not parse");
            invalid
        })?;
        users
            .path_segments_mut()
            .map_err(|()| invalid)?
            .pop_if_empty()
            .push("Users");
        Ok(Self {
            outbound,
            users,
            token,
        })
    }

    /// Makes the app hold what `desired` says for the account, given `known`,
    /// the user auth last knew the app held for it. A user to create is looked
    /// up by `externalId` first and adopted with PUT when found, also when the
    /// create answers 409 and a second lookup finds it. A known user is patched
    /// (replaced whole when what it was pushed as does not decode) or deleted;
    /// one the app answers 404 for is created again while provisioned, and
    /// forgotten otherwise.
    ///
    /// # Errors
    ///
    /// Returns the request's [`DeliveryError`], or a retryable
    /// [`Failure::Response`] for a successful answer that is not SCIM.
    pub(crate) async fn reconcile(
        &self,
        known: Option<&ScimResource>,
        desired: &Desired,
    ) -> Result<Reconciled, DeliveryError> {
        let gone = |error| {
            matches!(
                error,
                DeliveryError::Permanent(Failure::Status(StatusCode::NOT_FOUND))
            )
        };
        match (known, desired) {
            (None, Desired::Provisioned(user)) => self.create(user).await,
            (None, Desired::Deactivated(_) | Desired::Absent) => Ok(Reconciled::Unchanged),
            (Some(known), Desired::Absent) => match self.delete(&known.remote_id).await {
                Ok(()) => Ok(Reconciled::Forgotten),
                Err(error) if gone(error) => Ok(Reconciled::Forgotten),
                Err(error) => Err(error),
            },
            (Some(known), Desired::Provisioned(user) | Desired::Deactivated(user)) => {
                match self.update(known, user).await {
                    Err(error) if gone(error) => match desired {
                        Desired::Provisioned(_) => self.create(user).await,
                        Desired::Deactivated(_) | Desired::Absent => Ok(Reconciled::Forgotten),
                    },
                    result => result,
                }
            }
        }
    }

    /// Checks that the app answers, with this token, a lookup by `externalId`
    /// for an account it has no user for.
    ///
    /// # Errors
    ///
    /// Returns the lookup's [`DeliveryError`].
    pub(crate) async fn check(&self) -> Result<(), DeliveryError> {
        self.find(UserId::new()).await.map(drop)
    }

    /// Creates `user`, adopting the app's user for the same account if it has
    /// one.
    async fn create(&self, user: &ScimUser) -> Result<Reconciled, DeliveryError> {
        if let Some(id) = self.find(user.external_id()).await? {
            return self.adopt(id, user).await;
        }
        let created = self
            .exchange::<Identified>(Method::POST, &self.users, Some(&user.body()))
            .await;
        match created {
            Ok(created) => Ok(Self::saved(created.id, user)),
            Err(DeliveryError::Permanent(Failure::Status(StatusCode::CONFLICT))) => {
                match self.find(user.external_id()).await? {
                    Some(id) => self.adopt(id, user).await,
                    None => Err(DeliveryError::Permanent(Failure::Status(
                        StatusCode::CONFLICT,
                    ))),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// Replaces the app's user `id` with `user`, making it auth's.
    async fn adopt(&self, id: String, user: &ScimUser) -> Result<Reconciled, DeliveryError> {
        self.send(Method::PUT, &self.user(&id)?, Some(&user.body()))
            .await?;
        Ok(Self::saved(id, user))
    }

    /// Patches the app's user `known` into `user`, or replaces it whole when what
    /// it was pushed as does not decode.
    async fn update(
        &self,
        known: &ScimResource,
        user: &ScimUser,
    ) -> Result<Reconciled, DeliveryError> {
        let url = self.user(&known.remote_id)?;
        let Ok(pushed) = serde_json::from_value::<ScimUser>(known.pushed.clone()) else {
            return self.adopt(known.remote_id.clone(), user).await;
        };
        let patch = ScimPatch::between(&pushed, user);
        if patch.is_empty() {
            return Ok(Reconciled::Unchanged);
        }
        self.send(Method::PATCH, &url, Some(&patch)).await?;
        Ok(Self::saved(known.remote_id.clone(), user))
    }

    /// Deletes the app's user `id`.
    async fn delete(&self, id: &str) -> Result<(), DeliveryError> {
        self.send(Method::DELETE, &self.user(id)?, None::<&()>)
            .await
    }

    /// The ID of the app's user whose `externalId` is `sub`, if it has one.
    async fn find(&self, sub: UserId) -> Result<Option<String>, DeliveryError> {
        let mut url = self.users.clone();
        url.query_pairs_mut()
            .append_pair("filter", &format!("externalId eq \"{sub}\""));
        let found = self
            .exchange::<ListResponse>(Method::GET, &url, None::<&()>)
            .await?;
        Ok(found.resources.into_iter().next().map(|found| found.id))
    }

    /// `/Users/{id}`.
    fn user(&self, id: &str) -> Result<Url, DeliveryError> {
        let mut url = self.users.clone();
        url.path_segments_mut()
            .map_err(|()| DeliveryError::Permanent(Failure::InvalidDestination))?
            .push(id);
        Ok(url)
    }

    /// What auth knows once the app acknowledged `user` as `id`.
    fn saved(id: String, user: &ScimUser) -> Reconciled {
        Reconciled::Saved(ScimResource {
            remote_id: id,
            pushed: user.stored(),
        })
    }

    /// Sends a `method` request to `url` with `body`, if any, and the token.
    async fn send(
        &self,
        method: Method,
        url: &Url,
        body: Option<&impl Serialize>,
    ) -> Result<(), DeliveryError> {
        self.outbound
            .send(method, url.as_str(), |request| self.request(request, body))
            .await
    }

    /// [`Self::send`], reading the response's body as `T`.
    async fn exchange<T: DeserializeOwned>(
        &self,
        method: Method,
        url: &Url,
        body: Option<&impl Serialize>,
    ) -> Result<T, DeliveryError> {
        let read = self
            .outbound
            .read(
                method,
                url.as_str(),
                |request| self.request(request, body),
                RESPONSE_LIMIT,
            )
            .await?;
        serde_json::from_slice(&read).map_err(|error| {
            tracing::warn!(
                kind = ?error.classify(),
                line = error.line(),
                column = error.column(),
                "SCIM endpoint answered with a body that is not SCIM"
            );
            DeliveryError::retryable(Failure::Response)
        })
    }

    /// Adds the token, the SCIM media type and `body`, if any, to `request`.
    fn request(&self, request: RequestBuilder, body: Option<&impl Serialize>) -> RequestBuilder {
        let request = request.bearer_auth(self.token).header(ACCEPT, SCIM_JSON);
        match body.map(serde_json::to_vec) {
            Some(Ok(json)) => request.header(CONTENT_TYPE, SCIM_JSON).body(json),
            Some(Err(_)) | None => request,
        }
    }
}
