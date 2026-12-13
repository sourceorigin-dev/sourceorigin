//! Private contract between the SourceOrigin catalog and Origin Auth.
use crate::{Handle, InvalidValue, UserId};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};
use uuid::Uuid;

uuid_id!(
    ProjectId,
    "Stable identifier allocated by the SourceOrigin project catalog."
);
uuid_id!(
    ReservationId,
    "One attempt to reserve a project name in Origin Auth."
);

/// A creation request. Retry with the same project ID and name.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReserveName {
    /// The account requesting the project.
    pub owner_id: UserId,
    /// The project to create.
    pub project_id: ProjectId,
    /// User input, normalized by Origin Auth.
    pub name: String,
}

/// The exact hold to confirm, inspect or release.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectReservation {
    /// The account holding this reservation.
    pub owner_id: UserId,
    /// The project that may use the name.
    pub project_id: ProjectId,
    /// The particular attempt returned by Origin Auth.
    pub reservation_id: ReservationId,
}

/// A held or confirmed project name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectName {
    /// The canonical name in the project URL.
    pub name: Handle,
    /// The project the name belongs to.
    pub project_id: ProjectId,
    /// The reservation to store with the pending project.
    pub reservation_id: ReservationId,
    /// The deadline for confirmation. A confirmed name has no deadline.
    pub expires_at: Option<DateTime<Utc>>,
    /// Starts at zero and increases with each transfer.
    pub owner_revision: i64,
}

/// SourceOrigin's attestation of an authorized project transfer.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferName {
    /// The confirmed reservation under its current owner.
    pub reservation: ProjectReservation,
    /// The ownership revision for which the transfer was authorized.
    pub owner_revision: i64,
    /// The new owner of the project alone.
    pub new_owner_id: UserId,
    /// The profile holder who explicitly agreed to this pairing, if paired.
    pub consenting_profile_id: Option<UserId>,
}
