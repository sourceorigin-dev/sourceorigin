//! Private calls from the SourceOrigin project catalog. Every change is
//! conditional on the owner, project and particular reservation.
use crate::{
    routes::project_names as routes,
    security::{ApiError, HttpSecurityError, PresentedSecret, REQUEST_TIMEOUT},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::post,
};
use sourceorigin_common::{
    AccountStatus, Handle, Personal, UserId,
    events::{Actor, DomainEvent, EventContext, HandleEvent},
    project_names::{ProjectName, ProjectReservation, ReserveName},
    protocol::challenge::AuthScheme,
};
use sourceorigin_crypto::Digest;
use sourceorigin_database::{Database, DatabaseError, DatabaseTransaction};
use sourceorigin_telemetry::HttpTelemetry;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Maximum concurrent authenticated requests on the catalog listener.
const MAX_IN_FLIGHT: usize = 4;

/// Project name operations on the private listener.
pub(crate) struct ProjectNames {
    /// Digest of the catalog credential.
    digest: Digest,
    /// Request slots shared by the listener's routes.
    in_flight: Semaphore,
}

impl ProjectNames {
    /// Requires the catalog credential before reading a request body.
    pub(crate) fn routes(database: Database, digest: Digest) -> Router {
        let listener = Arc::new(Self {
            digest,
            in_flight: Semaphore::new(MAX_IN_FLIGHT),
        });
        let api = Router::new()
            .route(routes::RESERVE, post(Self::reserve))
            .route(routes::CONFIRM, post(Self::confirm))
            .route(routes::RELEASE, post(Self::release))
            .with_state(database)
            .layer(DefaultBodyLimit::max(crate::MAX_REQUEST_BODY_BYTES))
            .layer(middleware::from_fn_with_state(listener, Self::authenticate));
        HttpTelemetry::default().listener("catalog").wrap(api)
    }

    /// Accepts one bearer credential and bounds the time to read and process the call.
    async fn authenticate(
        State(listener): State<Arc<Self>>,
        request: Request,
        next: Next,
    ) -> Result<Response, ApiError> {
        let refuse = || ApiError::unauthorized("The project catalog credential is required.");
        let mut values = request.headers().get_all(header::AUTHORIZATION).iter();
        let token = values
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| AuthScheme::Bearer.credentials(value))
            .ok_or_else(refuse)?;
        let presented = PresentedSecret(token).secret(refuse)?;
        if values.next().is_some()
            || !Digest::constant_time_eq(presented.digest().as_bytes(), listener.digest.as_bytes())
        {
            return Err(refuse());
        }
        let Ok(_permit) = listener.in_flight.try_acquire() else {
            return Err(HttpSecurityError::Overloaded.into());
        };
        tokio::time::timeout(REQUEST_TIMEOUT, next.run(request))
            .await
            .map_err(ApiError::unavailable)
    }

    /// Locks the owner until commit or rollback and returns its current status, if present.
    async fn lock_owner(
        tx: &mut DatabaseTransaction<'_>,
        owner: UserId,
    ) -> Result<Option<AccountStatus>, ApiError> {
        Ok(tx
            .users()
            .find_by_id_for_update(owner)
            .await?
            .map(|user| user.status))
    }

    /// Returns a conflict for a claim that requires an active account.
    fn inactive() -> ApiError {
        ApiError::conflict("An active Origin Account is required.")
    }

    /// Locks the owner and holds an available name. A retry returns the
    /// existing reservation without extending its deadline.
    async fn reserve(
        State(db): State<Database>,
        Json(request): Json<ReserveName>,
    ) -> Result<Json<ProjectName>, ApiError> {
        let name = Handle::parse(&request.name)?;
        let mut tx = db.begin().await?;
        let status = Self::lock_owner(&mut tx, request.owner_id).await?;
        let mut handles = tx.handles();
        if let Some(existing) = handles
            .existing_project(request.owner_id, request.project_id)
            .await?
        {
            if existing.name != name {
                return Err(ApiError::conflict(
                    "The project already has a different name.",
                ));
            }
            return Ok(Json(existing));
        }
        if status != Some(AccountStatus::Active) {
            return Err(Self::inactive());
        }
        super::Handles::check_reservations(&mut handles, &name).await?;
        let held = handles
            .hold_project(request.owner_id, request.project_id, &name)
            .await?
            .ok_or_else(|| ApiError::conflict("The project name is unavailable."))?;
        tx.commit().await?;
        Ok(Json(held))
    }

    /// The same response for any missing, stale or mismatched attempt.
    fn missing() -> ApiError {
        ApiError::not_found("No matching live reservation.")
    }

    /// Locks the owner and reservation. Confirms a live hold or returns
    /// the existing confirmation without recording another event.
    async fn confirm(
        State(db): State<Database>,
        Json(key): Json<ProjectReservation>,
    ) -> Result<Json<ProjectName>, ApiError> {
        let mut tx = db.begin().await?;
        let status = Self::lock_owner(&mut tx, key.owner_id).await?;
        let mut handles = tx.handles();
        let mut name = handles.lock_project(key).await?.ok_or_else(Self::missing)?;
        if name.expires_at.is_some() {
            if !handles.confirm_project(key).await? {
                return Err(Self::missing());
            }
            if status != Some(AccountStatus::Active) {
                return Err(Self::inactive());
            }
            name.expires_at = None;
            Self::record(&mut tx, key.owner_id, &name).await?;
        }
        tx.commit().await?;
        Ok(Json(name))
    }

    /// Locks the owner and matching reservation and cancels an unconfirmed hold.
    /// Returns success for a missing match and a conflict for a confirmed one.
    async fn release(
        State(db): State<Database>,
        Json(key): Json<ProjectReservation>,
    ) -> Result<StatusCode, ApiError> {
        let mut tx = db.begin().await?;
        if Self::lock_owner(&mut tx, key.owner_id).await?.is_none() {
            return Ok(StatusCode::NO_CONTENT);
        }
        let mut handles = tx.handles();
        if let Some(held) = handles.lock_project(key).await? {
            if held.expires_at.is_none() {
                return Err(ApiError::conflict("This project name is confirmed."));
            }
            handles.release_project(key).await?;
        }
        tx.commit().await?;
        Ok(StatusCode::NO_CONTENT)
    }

    /// Records a confirmed project name in its owner's history.
    async fn record(
        tx: &mut DatabaseTransaction<'_>,
        owner: UserId,
        name: &ProjectName,
    ) -> Result<(), DatabaseError> {
        let context = EventContext {
            actor: Actor::Catalog,
            origin: sourceorigin_common::events::RequestOrigin::default(),
            reason: None,
        };
        let event = DomainEvent::Handle(HandleEvent::ProjectNameConfirmed {
            name: Personal::Value(name.name.clone()),
            project_id: name.project_id,
        });
        tx.record(&context, Some(owner), event).await?;
        Ok(())
    }
}

/// Private listener and registry lifecycle on `PostgreSQL`.
#[cfg(test)]
mod tests;
