//! Who runs an administrative operation: an administrator signed in to the admin
//! dashboard, or an operator at the terminal.

use super::{AdminError, Reason};
use crate::config::{ConfigError, VariableExt};
use crate::security::{CONFIRMATION_MAX_AGE, RequestContext};
use chrono::{DateTime, Duration, Utc};
use sourceorigin_common::{
    SessionId, UserId,
    clients::ClientOwner,
    config::Variable,
    events::{AccountEvent, Actor, DomainEvent, EventContext, RequestOrigin, RevocationReason},
    protocol::{claims::Acr, step_up::StepUpRequirement},
};
use sourceorigin_repository::{
    Database, DatabaseError, DatabaseTransaction, SessionAuthentication, StoredSession, StoredUser,
};
use std::str::FromStr;
use thiserror::Error;

/// Who runs commands at this terminal, when `--operator` does not say.
const OPERATOR: Variable = Variable::new("AUTH_OPERATOR");
/// The operating system user, who runs commands when neither `--operator` nor
/// `AUTH_OPERATOR` says who does.
const OS_USER: Variable = Variable::new("USER");
/// The machine's host name, for systems without `/proc` or where its host name
/// is blank.
const HOST_NAME: Variable = Variable::new("HOSTNAME");
/// Where Linux exposes the host name.
const HOST_NAME_FILE: &str = "/proc/sys/kernel/hostname";
/// What nobody may be named, and the host recorded when its name cannot be read.
const UNKNOWN: &str = "unknown";
/// Maximum characters in an operator's name.
const MAX_OPERATOR_CHARS: usize = 64;

/// Any passkey sign-in, however old: what every read needs.
const PASSKEY: StepUpRequirement = StepUpRequirement {
    acr: Some(Acr::PhishingResistant),
    max_age: None,
};
/// Any sign-in, a provider's included: what auth's handoff page needs before it
/// asks for the passkey proof, which confirms such a session.
const SIGNED_IN: StepUpRequirement = StepUpRequirement {
    acr: None,
    max_age: None,
};
/// A passkey confirmation recent enough for a mutation.
const RECENT_PASSKEY: StepUpRequirement = StepUpRequirement::passkey_within(CONFIRMATION_MAX_AGE);
/// How long one recorded view of an account covers the same viewer's later reads
/// of it, so an investigation reloading the account's pages records one view an
/// hour, not one per page.
const VIEW_WINDOW: Duration = Duration::hours(1);

/// Who runs an administrative operation: an administrator through the admin
/// dashboard, or an operator at the command line.
#[derive(Clone, Debug)]
pub(crate) enum Operator {
    /// An administrator, signed in to the dashboard.
    Admin(AdminSession),
    /// An operator running `auth-service`.
    Cli {
        /// Who they are.
        name: OperatorName,
        /// The machine's host name.
        host: String,
    },
}

/// Who runs a command at the terminal, as the events it causes record them: 1 to
/// 64 characters, without whitespace or control characters, and never
/// `unknown`, so no change is recorded as nobody's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OperatorName(String);

/// An operator's name that breaks [`OperatorName`]'s rule.
#[derive(Debug, Error)]
#[error("must be 1 to 64 characters without spaces, and not `unknown`")]
pub(crate) struct InvalidOperatorName;

impl FromStr for OperatorName {
    type Err = InvalidOperatorName;
    /// Accepts `value` unchanged if it satisfies the rule.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty()
            || value.chars().count() > MAX_OPERATOR_CHARS
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
            || value.eq_ignore_ascii_case(UNKNOWN)
        {
            return Err(InvalidOperatorName);
        }
        Ok(Self(value.to_owned()))
    }
}

impl OperatorName {
    /// The operator the environment names: `AUTH_OPERATOR`, else `$USER`, which
    /// `piquelctl app exec` sets neither of.
    ///
    /// # Errors
    /// [`ConfigError`] when the variable read is not a valid name.
    pub(crate) fn from_environment() -> Result<Option<Self>, ConfigError> {
        match OPERATOR.parse_optional_with()? {
            Some(name) => Ok(Some(name)),
            None => OS_USER.parse_optional_with(),
        }
    }
}

/// An administrator signed in to the admin dashboard. Its fields are private to
/// the admin module, so only [`DashboardSignIn`](super::DashboardSignIn) creates
/// one, from the dashboard's session cookie: no other code can act as an
/// administrator.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AdminSession {
    /// The administrator's account.
    pub(super) user_id: UserId,
    /// The auth session the dashboard's session rests on.
    pub(super) session_id: SessionId,
    /// When a passkey last confirmed the dashboard's session, for it: a
    /// confirmation of the auth session never counts.
    pub(super) confirmed_at: Option<DateTime<Utc>>,
    /// Where the administrator's request came from.
    pub(super) context: RequestContext,
}

impl Operator {
    /// `name` running a command at this terminal, on this host, or `unknown` where
    /// its name cannot be read.
    pub(crate) fn terminal(name: OperatorName) -> Result<Self, ConfigError> {
        let file = std::fs::read_to_string(HOST_NAME_FILE).ok();
        Ok(Self::Cli {
            name,
            host: Self::host_name(file, || Ok(HOST_NAME.optional()?))?,
        })
    }

    /// The host's name: `file`'s, the host name file's contents if it could be
    /// read, else `fallback`'s, which runs only when `file` names none, so an
    /// invalid `HOSTNAME` fails a command only when the host name file names no
    /// host; `unknown` when neither names one. Whitespace around a name is no part of it.
    fn host_name(
        file: Option<String>,
        fallback: impl FnOnce() -> Result<Option<String>, ConfigError>,
    ) -> Result<String, ConfigError> {
        let named = |host: String| Some(host.trim().to_owned()).filter(|host| !host.is_empty());
        Ok(match file.and_then(named) {
            Some(host) => host,
            None => fallback()?
                .and_then(named)
                .unwrap_or_else(|| UNKNOWN.to_owned()),
        })
    }

    /// Attributes a change's events to this operator, with their `reason`: the
    /// only way to attribute one, so no change is recorded without why. Its owner,
    /// when it changes an account, sees the reason in their history.
    #[must_use]
    pub(crate) fn context(&self, reason: &Reason) -> EventContext {
        EventContext {
            reason: Some(reason.clone().into_inner()),
            ..self.reading()
        }
    }

    /// Attributes what a read records, a view of an account or an audit
    /// verification, to this operator: an administrator from their browser's
    /// request, an operator from the terminal, which has no client origin. A read
    /// changes nothing, so it has no reason; a change takes [`Self::context`].
    #[must_use]
    pub(crate) fn reading(&self) -> EventContext {
        match self.clone() {
            Self::Admin(session) => session.context.actor(Actor::Admin {
                user_id: session.user_id,
                session_id: session.session_id,
            }),
            Self::Cli { name, host } => EventContext {
                actor: Actor::Cli {
                    os_user: name.0,
                    host,
                },
                origin: RequestOrigin::default(),
                reason: None,
            },
        }
    }

    /// Records in `tx` that this operator viewed `user_id`'s account, which holds
    /// personal data, unless they already did, in this same session, within
    /// [`VIEW_WINDOW`]. Two reads at once may both record; a page's reads run one
    /// after another.
    pub(crate) async fn record_view(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        user_id: UserId,
    ) -> Result<(), DatabaseError> {
        let context = self.reading();
        let event = DomainEvent::Account(AccountEvent::Viewed {});
        let since = Utc::now() - VIEW_WINDOW;
        if !tx
            .events()
            .caused_since(&context.actor, user_id, event.kind(), since)
            .await?
        {
            tx.record(&context, Some(user_id), event).await?;
        }
        Ok(())
    }

    /// Whether the operator's passkey confirmation will still meet a mutation's
    /// requirement `ahead` from now, so that a form shown now can still be
    /// submitted. The terminal needs none.
    pub(crate) fn is_confirmed(&self, ahead: Duration) -> bool {
        self.confirmation_left() >= ahead
    }

    /// How much longer the operator's passkey confirmation meets a mutation's
    /// requirement: less than zero once it ended, and the least there is without
    /// one. The terminal's never ends.
    pub(crate) fn confirmation_left(&self) -> Duration {
        match self {
            Self::Admin(session) => session.confirmed_at.map_or(Duration::MIN, |at| {
                at + Duration::seconds(CONFIRMATION_MAX_AGE.into()) - Utc::now()
            }),
            Self::Cli { .. } => Duration::MAX,
        }
    }

    /// Who manages a client or resource this operator registers, recording
    /// whether the dashboard or the terminal registered it.
    pub(crate) const fn client_owner(&self) -> ClientOwner {
        match self {
            Self::Admin(_) => ClientOwner::Administrator,
            Self::Cli { .. } => ClientOwner::Operator,
        }
    }

    /// Why the sessions this operator ends end: an administrator's revocation,
    /// or an operator's.
    pub(crate) const fn revocation(&self) -> RevocationReason {
        match self {
            Self::Admin(_) => RevocationReason::Admin,
            Self::Cli { .. } => RevocationReason::Operator,
        }
    }

    /// The auth session an administrator acts in; the terminal has none.
    pub(crate) const fn session(&self) -> Option<SessionId> {
        match self {
            Self::Admin(session) => Some(session.session_id),
            Self::Cli { .. } => None,
        }
    }

    /// The administrator's account, if an administrator acts.
    pub(super) const fn administrator(&self) -> Option<UserId> {
        match self {
            Self::Admin(session) => Some(session.user_id),
            Self::Cli { .. } => None,
        }
    }

    /// Refuses an administrator changing their own rights, which the CLI may.
    pub(super) fn refuse_own_rights(&self, user_id: UserId) -> Result<(), AdminError> {
        match self.administrator() {
            Some(administrator) if administrator == user_id => Err(AdminError::OwnRights),
            _ => Ok(()),
        }
    }

    /// Locks the account `user_id` for a change, and returns it. An administrator
    /// may not change another administrator's account, which only the CLI may:
    /// granting rights takes the same account lock, so the account cannot become an
    /// administrator before `tx` commits, and a known administrator is refused
    /// before waiting for the lock, too.
    pub(crate) async fn lock(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        user_id: UserId,
    ) -> Result<StoredUser, AdminError> {
        let checked = self.administrator().is_some();
        if checked && tx.administrators().contains(user_id).await? {
            return Err(AdminError::AdministratorTarget);
        }
        let user = tx
            .users()
            .find_by_id_for_update(user_id)
            .await?
            .ok_or(AdminError::UserNotFound)?;
        if checked && tx.administrators().contains(user_id).await? {
            return Err(AdminError::AdministratorTarget);
        }
        Ok(user)
    }

    /// Requires an administrator to still hold their rights, their session and a passkey
    /// confirmation recent enough for a mutation. The rights stay share-locked until `tx` ends,
    /// so revoking them waits for the operation, or wins before it. Mutations call it after their
    /// last write, just before committing (see `AdminService::finish`); the session is read then,
    /// not locked, so a sign-out that commits in between does not stop the operation.
    pub(crate) async fn authorize(
        &self,
        tx: &mut DatabaseTransaction<'_>,
    ) -> Result<(), AdminError> {
        let Self::Admin(session) = self else {
            return Ok(());
        };
        let held = tx
            .administrators()
            .contains_for_share(session.user_id)
            .await?;
        let stored = tx.sessions().find_active_by_id(session.session_id).await?;
        session.check(stored, held, RECENT_PASSKEY)
    }

    /// Share-locks an administrator's rights until `tx` ends, refusing one who no
    /// longer holds them, before anything in `tx` locks their account: a purge
    /// of them, which deletes the rights first, then waits rather than
    /// deadlocks. Verifying the audit chain takes it before recording what it
    /// found, which may raise an alert notifying every administrator, and that
    /// locks their rights too. Checks nothing else, so what the caller needs
    /// stays as it was.
    pub(crate) async fn hold_rights(
        &self,
        tx: &mut DatabaseTransaction<'_>,
    ) -> Result<(), AdminError> {
        let Self::Admin(session) = self else {
            return Ok(());
        };
        Self::hold_rights_of(tx, session.user_id).await
    }

    /// Requires `user_id` to hold administrator rights, share-locked until `tx`
    /// ends, so a revocation of them waits for `tx`.
    pub(super) async fn hold_rights_of(
        tx: &mut DatabaseTransaction<'_>,
        user_id: UserId,
    ) -> Result<(), AdminError> {
        if tx.administrators().contains_for_share(user_id).await? {
            Ok(())
        } else {
            Err(AdminError::NotAdministrator)
        }
    }

    /// Requires an administrator to still hold their rights and their session,
    /// signed in with a passkey: what every read needs, before it reads. Reads
    /// lock nothing, so this reads `database` directly. The CLI may always read.
    pub(crate) async fn authorize_read(&self, database: &Database) -> Result<(), AdminError> {
        self.authorize_signed_in(database, PASSKEY).await
    }

    /// Requires an administrator to still hold their rights and their session,
    /// however it signed in: what auth's handoff page needs before it asks for
    /// the passkey proof of the handoff, which confirms a session that signed in
    /// without one. It lets nothing be read: [`Self::authorize_read`] does.
    pub(super) async fn authorize_proof(&self, database: &Database) -> Result<(), AdminError> {
        self.authorize_signed_in(database, SIGNED_IN).await
    }

    /// Requires an administrator to still hold their rights and their session,
    /// as `database` has them now, the session meeting `requirement`. The CLI
    /// needs neither.
    async fn authorize_signed_in(
        &self,
        database: &Database,
        requirement: StepUpRequirement,
    ) -> Result<(), AdminError> {
        let Self::Admin(session) = self else {
            return Ok(());
        };
        session.check(
            database
                .sessions()
                .find_active_by_id(session.session_id)
                .await?,
            database.administrators().contains(session.user_id).await?,
            requirement,
        )
    }
}

impl AdminSession {
    /// Requires `stored`, the auth session as read now, to be active and this
    /// administrator's, the account to still be an administrator (`held`), and the
    /// session to meet `requirement`: signed in with a passkey, unless it is
    /// about to prove one to auth's handoff page, and for a mutation, the
    /// dashboard's own confirmation recent enough. Every check of an
    /// administrator comes down to this one.
    fn check(
        &self,
        stored: Option<StoredSession>,
        held: bool,
        requirement: StepUpRequirement,
    ) -> Result<(), AdminError> {
        let stored = stored
            .filter(|session| session.user_id == self.user_id && session.expires_at > Utc::now())
            .ok_or(AdminError::SessionEnded)?;
        if !held {
            return Err(AdminError::NotAdministrator);
        }
        let signed_in = SessionAuthentication::from(&stored).acr;
        requirement
            .check(Some(&signed_in), self.confirmed_at, Utc::now())
            .map_err(AdminError::StepUpRequired)
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, HOST_NAME, Operator, UNKNOWN, VariableExt};

    /// The host for a host name file of `file` and a `HOSTNAME` that reads as `env`.
    fn host(
        file: Option<&str>,
        env: Result<Option<&str>, ConfigError>,
    ) -> Result<String, ConfigError> {
        Operator::host_name(file.map(str::to_owned), || {
            env.map(|v| v.map(str::to_owned))
        })
    }

    /// The file's name wins without reading `HOSTNAME`, which may then be invalid;
    /// without one, `HOSTNAME` names the host, and fails when invalid.
    #[test]
    fn host_name_reads_hostname_only_without_a_name_in_the_file() {
        let invalid = || Err(HOST_NAME.refuse("must contain UTF-8 text"));
        assert_eq!(host(Some("box\n"), invalid()).expect("the file's"), "box");
        assert_eq!(host(Some(" \n"), Ok(Some("env"))).expect("HOSTNAME"), "env");
        assert_eq!(host(None, Ok(Some("env"))).expect("HOSTNAME"), "env");
        assert_eq!(host(Some(""), Ok(None)).expect("no name"), UNKNOWN);
        host(None, invalid()).expect_err("should be rejected");
    }
}
