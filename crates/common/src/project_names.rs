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

/// Requests a project name. Retry with the same project ID and name.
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

/// The exact hold to confirm or release.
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
}

/// A confirmed project in the account owner's data export.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ConfirmedProject {
    /// The public name in the project URL.
    pub name: Handle,
    /// The project using that name.
    pub project_id: ProjectId,
}
