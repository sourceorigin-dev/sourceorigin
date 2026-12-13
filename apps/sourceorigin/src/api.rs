//! The public platform API and its `OpenAPI` document.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{any, get},
};
use serde::Serialize;
use sourceorigin_auth::{
    DeclaredScope, Issuer, Resource, ResourceError, Subject, UserId,
    axum::{AuthRejection, BearerLayer, Scoped},
};
use sourceorigin_common::{
    ErrorChain, config::Origin, protocol::metadata::OPENID_CONFIGURATION_PATH,
};
use sourceorigin_database::platform::Database;
use utoipa::{
    ToSchema,
    openapi::{
        Info, OpenApi, Paths, Server,
        security::{OpenIdConnect, SecurityScheme},
    },
};
use utoipa_axum::{router::OpenApiRouter, routes};

/// The platform resource's path, independent of the API version.
const PREFIX: &str = "/api";
/// The signed-in account within the platform API.
const ME: &str = "/v1/me";
/// Public description of the platform API.
const OPENAPI: &str = "/v1/openapi.json";

sourceorigin_auth::scopes! {
    /// Scopes Origin Auth grants for the platform resource.
    mod scopes {
        ReadAccount = "platform:read",
    }
}

/// The signed-in account and its hosting limit.
#[derive(Serialize, ToSchema)]
#[cfg_attr(test, derive(ts_rs::TS))]
struct Viewer {
    /// Stable Origin Account ID.
    #[schema(value_type = String, format = Uuid)]
    #[cfg_attr(test, ts(type = "string"))]
    id: UserId,
    /// Canonical URL of this operation for the current caller.
    #[schema(format = Uri)]
    url: String,
    /// Maximum number of repositories the account can own.
    repository_limit: u32,
}

/// A machine-readable failure.
#[derive(Serialize, ToSchema)]
#[cfg_attr(test, derive(ts_rs::TS))]
struct ApiError {
    /// Stable code for the caller to handle.
    code: ErrorCode,
}

/// Reasons a platform request can fail.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
enum ErrorCode {
    /// Malformed authorization header.
    InvalidRequest,
    /// Missing or invalid access token.
    Unauthorized,
    /// The token lacks a required scope.
    InsufficientScope,
    /// The operation requires a person.
    AccountRequired,
    /// Unknown API route.
    NotFound,
    /// Unsupported method for this route.
    MethodNotAllowed,
    /// The service cannot complete the operation.
    Unavailable,
    /// A server configuration error.
    Internal,
}

impl ErrorCode {
    /// Returns this failure as a JSON response.
    fn response(self, status: StatusCode) -> Response {
        (status, Json(ApiError { code: self })).into_response()
    }
}

impl ApiError {
    /// Preserves the SDK's status and challenge alongside a JSON error.
    fn authentication(rejection: AuthRejection) -> Response {
        let (parts, _) = rejection.into_response().into_parts();
        let code = match parts.status {
            StatusCode::BAD_REQUEST => ErrorCode::InvalidRequest,
            StatusCode::UNAUTHORIZED => ErrorCode::Unauthorized,
            StatusCode::FORBIDDEN => ErrorCode::InsufficientScope,
            StatusCode::SERVICE_UNAVAILABLE => ErrorCode::Unavailable,
            _ => ErrorCode::Internal,
        };
        (parts, Json(Self { code })).into_response()
    }
}

/// State used by platform handlers.
#[derive(Clone)]
struct Platform {
    /// Public API origin, independent of request headers.
    origin: Origin,
    /// The platform runtime connection.
    database: Database,
}

/// Read your Origin Account ID and repository limit.
#[utoipa::path(
    get, path = ME,
    security(("originAuth" = [scopes::ReadAccount::NAME])),
    responses(
        (status = 200, description = "Signed-in account and hosting limit", body = Viewer),
        (status = 400, description = "Malformed request", body = ApiError,
            headers(("WWW-Authenticate" = String, description = "Bearer challenge"))),
        (status = 401, description = "Missing or invalid platform token", body = ApiError,
            headers(("WWW-Authenticate" = String, description = "Bearer challenge"))),
        (status = 403, description = "Missing scope or account", body = ApiError,
            headers(("WWW-Authenticate" = String, description = "Required scopes when missing"))),
        (status = 500, description = "Server configuration error", body = ApiError),
        (status = 503, description = "Signing keys or hosting limits unavailable", body = ApiError)
    )
)]
async fn me(
    caller: Result<Scoped<scopes::ReadAccount>, AuthRejection>,
    State(platform): State<Platform>,
) -> Response {
    let Scoped(token) = match caller {
        Ok(caller) => caller,
        Err(rejection) => return ApiError::authentication(rejection),
    };
    let Subject::User(id) = token.subject() else {
        return ErrorCode::AccountRequired.response(StatusCode::FORBIDDEN);
    };
    match platform.database.repository_limit().await {
        Ok(repository_limit) => Json(Viewer {
            id: *id,
            url: platform.origin.join(&format!("{PREFIX}{ME}")),
            repository_limit,
        })
        .into_response(),
        Err(error) => {
            tracing::error!(error = %ErrorChain(&error), "could not read platform limits");
            ErrorCode::Unavailable.response(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// Returns the platform routes and their `OpenAPI` document for `origin` and `issuer`.
fn contract(origin: &Origin, issuer: &str) -> (Router<Platform>, OpenApi) {
    let (routes, operations) = OpenApiRouter::default()
        .routes(routes!(me))
        .split_for_parts();
    let mut document =
        OpenApi::new(Info::new("SourceOrigin", "1"), Paths::new()).nest(PREFIX, operations);
    document.servers = Some(vec![Server::new(origin.serialized())]);
    document
        .components
        .get_or_insert_default()
        .add_security_scheme(
            "originAuth",
            SecurityScheme::OpenIdConnect(OpenIdConnect::with_description(
                format!("{issuer}{OPENID_CONFIGURATION_PATH}"),
                format!(
                    "Request an access token for resource `{}`.",
                    origin.join(PREFIX)
                ),
            )),
        );
    (routes, document)
}

/// Returns the protected routes and their public `OpenAPI` document.
/// Fails if `origin` cannot identify the platform resource.
pub(crate) fn router(
    origin: Origin,
    issuer: &Issuer,
    database: Database,
) -> Result<Router, ResourceError> {
    let (routes, document) = contract(&origin, issuer.issuer());
    let resource = Resource::new(&origin.join(PREFIX))?;
    let not_found = || async { ErrorCode::NotFound.response(StatusCode::NOT_FOUND) };
    let api = routes
        .route_layer(BearerLayer::new(issuer.resource(resource)))
        .route(OPENAPI, get(move || std::future::ready(Json(document))))
        .method_not_allowed_fallback(|| async {
            ErrorCode::MethodNotAllowed.response(StatusCode::METHOD_NOT_ALLOWED)
        })
        .fallback(not_found)
        .with_state(Platform { origin, database });
    Ok(Router::new()
        .nest(PREFIX, api)
        .route(&format!("{PREFIX}/"), any(not_found)))
}

#[cfg(test)]
mod tests;
