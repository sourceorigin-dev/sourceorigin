//! Private calls from the SourceOrigin project catalog. Every change is
//! conditional on the owner, project and particular reservation.
use crate::{
    routes::project_names as routes,
    security::{ApiError, PresentedSecret, REQUEST_TIMEOUT},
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
    Handle, Personal, UserId,
    events::{Actor, DomainEvent, EventContext, HandleEvent},
    project_names::{ProjectName, ProjectReservation, ReserveName, TransferName},
};
use sourceorigin_crypto::Digest;
use sourceorigin_database::{Database, DatabaseError, DatabaseTransaction};
use sourceorigin_telemetry::HttpTelemetry;

/// Project name operations on the private listener.
pub(crate) struct ProjectNames;

impl ProjectNames {
    /// Requires the catalog credential before reading a request body.
    pub(crate) fn routes(database: Database, digest: Digest) -> Router {
        let api = Router::new()
            .route(routes::RESERVE, post(Self::reserve))
            .route(routes::CONFIRM, post(Self::confirm))
            .route(routes::STATUS, post(Self::status))
            .route(routes::RELEASE, post(Self::release))
            .route(routes::TRANSFER, post(Self::transfer))
            .with_state(database)
            .layer(DefaultBodyLimit::max(crate::MAX_REQUEST_BODY_BYTES))
            .layer(middleware::from_fn_with_state(digest, Self::authenticate));
        HttpTelemetry::default().listener("catalog").wrap(api)
    }

    /// Accepts one bearer credential and bounds the time to read and process the call.
    async fn authenticate(
        State(digest): State<Digest>,
        request: Request,
        next: Next,
    ) -> Result<Response, ApiError> {
        let refuse = || ApiError::unauthorized("The project catalog credential is required.");
        let mut values = request.headers().get_all(header::AUTHORIZATION).iter();
        let token = values
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(refuse)?;
        let presented = PresentedSecret(token).secret(refuse)?;
        if values.next().is_some()
            || !Digest::constant_time_eq(presented.digest().as_bytes(), digest.as_bytes())
        {
            return Err(refuse());
        }
        tokio::time::timeout(REQUEST_TIMEOUT, next.run(request))
            .await
            .map_err(ApiError::unavailable)
    }

    /// Serializes the owner's requests with profile changes and account deletion.
    async fn lock_owner(tx: &mut DatabaseTransaction<'_>, owner: UserId) -> Result<(), ApiError> {
        tx.users()
            .find_active_by_id_for_update(owner)
            .await?
            .ok_or_else(|| ApiError::conflict("An active Origin Account is required."))?;
        Ok(())
    }

    /// Locks the owner and holds an available name. A retry returns the
    /// existing reservation without extending its deadline.
    async fn reserve(
        State(db): State<Database>,
        Json(request): Json<ReserveName>,
    ) -> Result<Json<ProjectName>, ApiError> {
        let name = Handle::parse(&request.name)?;
        let mut tx = db.begin().await?;
        Self::lock_owner(&mut tx, request.owner_id).await?;
        let mut handles = tx.handles();
        if let Some(existing) = handles
            .project(request.owner_id, request.project_id)
            .await?
        {
            if existing.name != name {
                return Err(ApiError::conflict(
                    "The project already has a different name.",
                ));
            }
            return Ok(Json(existing));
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

    /// Returns only this attempt, even if the project later tried again.
    async fn status(
        State(db): State<Database>,
        Json(key): Json<ProjectReservation>,
    ) -> Result<Json<ProjectName>, ApiError> {
        db.handles()
            .project(key.owner_id, key.project_id)
            .await?
            .filter(|row| row.reservation_id == key.reservation_id)
            .map(Json)
            .ok_or_else(Self::missing)
    }

    /// Locks the owner and reservation. Confirms a live hold or returns
    /// the existing confirmation without recording another event.
    async fn confirm(
        State(db): State<Database>,
        Json(key): Json<ProjectReservation>,
    ) -> Result<Json<ProjectName>, ApiError> {
        let mut tx = db.begin().await?;
        Self::lock_owner(&mut tx, key.owner_id).await?;
        let mut handles = tx.handles();
        let mut name = handles.lock_project(key).await?.ok_or_else(Self::missing)?;
        if name.expires_at.is_some() {
            if !handles.confirm_project(key).await? {
                return Err(Self::missing());
            }
            name.expires_at = None;
            Self::record(&mut tx, key.owner_id, &name, true).await?;
        }
        tx.commit().await?;
        Ok(Json(name))
    }

    /// Locks the matching reservation and cancels an unconfirmed hold.
    /// Returns success for a missing match and a conflict for a confirmed one.
    async fn release(
        State(db): State<Database>,
        Json(key): Json<ProjectReservation>,
    ) -> Result<StatusCode, ApiError> {
        let mut tx = db.begin().await?;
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

    /// Locks both owners and the reservation. Transfers a confirmed project
    /// only with the catalog's attestation of any separate profile holder's consent.
    async fn transfer(
        State(db): State<Database>,
        Json(request): Json<TransferName>,
    ) -> Result<Json<ProjectName>, ApiError> {
        let mut tx = db.begin().await?;
        let key = request.reservation;
        let mut owners = [key.owner_id, request.new_owner_id];
        owners.sort_unstable_by_key(|owner| owner.as_uuid());
        for owner in owners {
            Self::lock_owner(&mut tx, owner).await?;
        }
        let mut handles = tx.handles();
        let name = handles.lock_project(key).await?.ok_or_else(Self::missing)?;
        if key.owner_id == request.new_owner_id || !handles.transfer_project(&request).await? {
            return Err(ApiError::conflict(
                "The transfer requires a confirmed project, a new owner and consent from any separate profile holder.",
            ));
        }
        Self::record(&mut tx, key.owner_id, &name, false).await?;
        Self::record(&mut tx, request.new_owner_id, &name, true).await?;
        tx.commit().await?;
        Ok(Json(name))
    }

    /// Records a change to an account's confirmed project names.
    async fn record(
        tx: &mut DatabaseTransaction<'_>,
        owner: UserId,
        name: &ProjectName,
        acquired: bool,
    ) -> Result<(), DatabaseError> {
        let context = EventContext {
            actor: Actor::Catalog,
            origin: sourceorigin_common::events::RequestOrigin::default(),
            reason: None,
        };
        let event = DomainEvent::Handle(HandleEvent::ProjectNameChanged {
            name: Personal::Value(name.name.clone()),
            project_id: name.project_id,
            acquired,
        });
        tx.record(&context, Some(owner), event).await?;
        Ok(())
    }
}

/// Private listener and registry lifecycle on `PostgreSQL`.
#[cfg(test)]
mod tests;
