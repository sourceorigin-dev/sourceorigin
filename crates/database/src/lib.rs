//! The sole `SQLx` boundary for the SourceOrigin workspace.
//!
//! Applications receive typed repositories and never a pool, executor, row, or
//! `SQLx` error. Repositories expose only the operations used by the service, plus
//! read-only helpers and fixtures behind the `test-util` feature for other
//! crates' tests.
#![warn(clippy::print_stdout, clippy::print_stderr)]
/// Validated `PostgreSQL` transport and bounded connection pools.
mod connection;
/// Typed persistence and connection failures.
mod error;
/// Advisory locks for jobs that run on one replica at a time.
mod exclusive;
/// What database tests start from.
#[cfg(any(test, feature = "test-util"))]
#[expect(
    clippy::expect_used,
    reason = "test-only fixtures; each documents when it panics under `# Panics`"
)]
mod fixtures;
/// What every table holds about the people behind accounts.
mod inventory;
/// SourceOrigin’s hosting database, separate from Origin Auth.
pub mod platform;
/// Typed repository families with private SQL execution.
mod repositories;
/// Committed events and pool connections, reported to telemetry.
mod telemetry;
/// Explicit transactions spanning typed repository operations.
mod transaction;

pub use connection::{Database, DatabaseConfig, RuntimeRole};
pub(crate) use connection::{Limit, Scope};
pub use error::{DatabaseConnectionError, DatabaseError, DecodeFailure, OperationError};
pub use exclusive::{ExclusiveConnection, LockKey};
pub use inventory::{Holds, Table};
#[cfg(any(test, feature = "test-util"))]
pub use repositories::audit::Tamper;
pub use repositories::{
    AccountDeletionRepository, AdministratorRepository, AlertRepository, AnnouncementRepository,
    AuditRepository, DashboardRepository, DeliveryRepository, EmailRepository, EventRepository,
    ExportRepository, FederationRepository, HandleRepository, MaintenanceRepository,
    NotificationRepository, OidcRepository, PasskeyRepository, PictureRepository,
    RecoveryRepository, ResourceRepository, SecurityRepository, SessionRepository,
    SigningKeyRepository, TokenRepository, UserRepository,
    administrators::AdministratorsLocked,
    announcements::{DraftedAnnouncement, Recipients, SentAnnouncement},
    audit::{ChainLink, ChainedEvent, Checkpoint, EventContent, SealedEvent},
    dashboard::{EndedDashboardSession, InsertHandoff, RedeemedHandoff, StoredDashboardSession},
    deletions::{AccountDeletion, RestoreToken},
    deliveries::{
        Announcement, AnnouncementEmail, BackchannelLogout, Channel, Delivery, DeliveryBacklog,
        DeliveryOutcome, DeliveryStatus, DeliverySummary, Email, EmailMessage, Invitation,
        LogoutRecipient, NewDelivery, PendingAddress, PendingRecovery,
    },
    emails::{InsertUnverifiedEmail, InsertVerifiedEmail, PendingVerification, StoredEmail},
    events::{EventCursor, EventFilter, RecordedActor, RecordedEvent, StoredEvent, Verifications},
    exports::{AnnouncementRecord, IdentityRecord, SessionRecord},
    federation::{
        ConsumedFederationTransaction, InsertExternalIdentity, InsertFederationTransaction,
        PendingFederation, StoredExternalIdentity,
    },
    handles::{StoredHandle, StoredReservation},
    maintenance::{DigestUsage, DigestedSecret},
    notifications::{NotificationRecord, Notified, StoredNotification},
    oidc::{
        ClientDeletionLocked, CodeRedemptionError, ConsumedAuthorizationCode,
        DeviceAuthorizationState, InsertAuthorizationCode, InsertAuthorizationRequest,
        InsertDeviceAuthorization, OidcRedirectKind, OwnedClientCounts, PendingDeviceAuthorization,
        PolledDeviceAuthorization, StoredApp, StoredAuthorizationRequest, StoredClientSecret,
        StoredOidcClient,
    },
    passkeys::{CeremonyKind, ConsumedCeremony, InsertCeremony, InsertPasskey, StoredPasskey},
    pictures::StoredPicture,
    recoveries::{InsertRecovery, StoredRecovery},
    resources::DelegationPolicy,
    security::{InsertInvitation, InvitationKey, OpenInvitation},
    sessions::{
        InsertSession, LAST_SEEN_INTERVAL, SessionAuthentication, SessionScope, StoredSession,
    },
    signing_keys::{InsertSigningKey, SigningKeyState, SigningKeyType, StoredSigningKey},
    tokens::{
        InsertRefreshFamily, InsertRefreshToken, REFRESH_REUSE_SECONDS, RedeemedRefreshToken,
        RefreshOutcome, RefreshRedemption, RefreshRedemptionError, RefreshSuccessor, RevokedFamily,
        StoredGrant,
    },
    users::{InsertUser, StoredUser},
};
pub use telemetry::{EventRecorded, PoolSampled};
pub use transaction::DatabaseTransaction;
