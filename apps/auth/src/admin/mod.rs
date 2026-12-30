//! Administration: [`AdminService`], which the admin dashboard and the CLI both
//! call in-process, and signing administrators in to the dashboard.
//!
//! Every operation takes the [`Operator`] who runs it and authorizes them itself:
//! an administrator signed in to the dashboard, whom only [`DashboardSignIn`]
//! finds, from the dashboard's session cookie, or an operator at the terminal.

/// The dashboard's Analytics page.
mod analytics;
/// The databases, which reads reach only once their operator is checked.
mod database;
/// Admin failures and their status and message.
mod error;
/// The list of operations the CLI covers.
mod operation;
/// Who runs an administrative operation.
mod operator;
/// The dashboard's overview.
mod overview;
/// The service shared by the dashboard and the CLI.
mod service;
/// Signing administrators in to the dashboard.
mod sign_in;
/// The dashboard's trace page.
mod traces;
/// Validated inputs.
mod types;

pub(crate) use analytics::Analytics;
pub(crate) use database::AdminAnalytics;
use database::AdminDatabase;
pub(crate) use error::AdminError;
pub(crate) use operation::AdminOperation;
use operator::AdminSession;
pub(crate) use operator::{InvalidOperatorName, Operator, OperatorName};
pub(crate) use overview::{Kinds, Overview, Problem};
pub(crate) use service::{ALERTS_SHOWN, AdminService};
pub(crate) use sign_in::{DashboardCookie, DashboardSignIn, SignedInAdmin};
pub(crate) use traces::{SHOWN, Trace};
pub(crate) use types::{
    AnnouncementDraft, AnnouncementRecipients, GracePeriod, HandleProblem, InvalidLifetime,
    InviteExpiry, Letter, Reason, RegistrationExpiry, UserRef,
};

/// Administrative scenarios over the service, and the harness the shared
/// settings' tests also use.
#[cfg(test)]
pub(crate) mod tests;
