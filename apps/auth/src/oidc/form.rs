//! Forms that a client posts to authenticate itself.

use super::{OAuthError, OidcApplication};
use axum::{
    Form,
    extract::{FromRequest, Request},
};
use serde::de::DeserializeOwned;
use sourceorigin_database::StoredOidcClient;

/// The parameters of a form that a client posts with its credentials.
pub(super) trait ClientRequest: DeserializeOwned + Send {
    /// What a rejection of a form that cannot be read calls it.
    const NAME: &'static str;

    /// The form's `client_id`, if it was sent.
    ///
    /// # Errors
    /// Fails if this form requires one and it is missing.
    fn client_id(&self) -> Result<Option<&str>, OAuthError>;
}

/// Extracts a form's parameters and the client that authenticated to post it, as
/// [`OidcApplication::authenticate_client`] does. A form that cannot be read is
/// refused before its client is authenticated.
pub(super) struct ClientForm<T> {
    /// The form's parameters.
    pub(super) form: T,
    /// The authenticated client.
    pub(super) client: StoredOidcClient,
}

impl<T: ClientRequest> FromRequest<OidcApplication> for ClientForm<T> {
    type Rejection = OAuthError;

    async fn from_request(request: Request, app: &OidcApplication) -> Result<Self, OAuthError> {
        let headers = request.headers().clone();
        let Form(form) = Form::<T>::from_request(request, app)
            .await
            .map_err(|error| OAuthError::malformed(T::NAME, error))?;
        let client = app.authenticate_client(&headers, form.client_id()?).await?;
        Ok(Self { form, client })
    }
}
