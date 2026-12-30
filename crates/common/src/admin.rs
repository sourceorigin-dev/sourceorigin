//! The views of administration: what the admin dashboard shows and the CLI's `--json` prints,
//! and the searches the service takes, such as `EventSearch` with the `events` feature.
//!
//! The dashboard's forms and page queries are not here: `sourceorigin-ui` declares them.
//! Bodies the account settings also return come from [`crate::protocol::api`] and are
//! re-exported here, as is the [`UserAgentFamily`](crate::admin::UserAgentFamily) the session
//! and device views show.

pub use crate::protocol::api::{Identity, Passkey};
pub use crate::user_agent::{Browser, Platform, UserAgentFamily};
use crate::{
    AccountStatus, AnnouncementId, AuthenticationMethod, ClientId, ClientSecretId, DeliveryId,
    EventId, Handle, PasskeyId, PictureId, RecoveryId, ResourceId, SessionId, TokenId, TraceId,
    UserId,
    clients::{ClientKind, ClientStatus, CreatedVia, RegistrationPolicy, RelatedOrigin},
    protocol::{
        jwt::KeyId,
        oauth::{ClientAuthMethod, GrantType},
        resource::{ResourceIdentifier, ResourceScope},
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use std::{net::IpAddr, num::NonZeroU32};
use url::Url;

/// Most Unicode characters in the reason an administrator or operator gives for a
/// change. A form's `maxlength` counts UTF-16 units instead, so a character outside
/// the Basic Multilingual Plane counts as two there.
pub const MAX_REASON_CHARS: usize = 500;
/// Most Unicode characters in the subject of a message mailed to accounts, which
/// its form counts as it does a reason's.
pub const MAX_SUBJECT_CHARS: usize = 150;
/// Most Unicode characters in the text of a message mailed to accounts, which its
/// form counts as it does a reason's.
pub const MAX_BODY_CHARS: usize = 20_000;

/// An account, as search results and its detail page show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// Account ID.
    pub id: UserId,
    /// Public identifier and login name.
    pub handle: Handle,
    /// Name shown to the user and to applications.
    pub display_name: String,
    /// Whether the account can sign in.
    pub status: AccountStatus,
    /// The account's profile picture, served at `/pictures/{id}` on auth, while the
    /// account is active: auth serves it only then.
    pub picture: Option<PictureId>,
    /// When the account was created.
    pub created_at: DateTime<Utc>,
}

/// One page of accounts, by ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPage {
    /// The matching accounts.
    pub users: Vec<User>,
    /// Where the page stands among every match.
    pub paging: Paging,
}

/// Where a page of a list stands: pages count from 1, and a list with no match
/// has one empty page. Neither the page nor the page size is ever zero: build it
/// with [`Paging::new`], and decoding refuses a zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paging {
    /// The page shown, from 1.
    #[serde(deserialize_with = "Paging::non_zero")]
    pub page: u32,
    /// How many pages there are.
    pub pages: u32,
    /// How many items match, over every page.
    pub total: u64,
    /// How many items a page holds at most, at least 1.
    #[serde(deserialize_with = "Paging::non_zero")]
    pub per_page: u32,
}

impl Paging {
    /// Page `page` of `total` items, `per_page` at a time. A page past the last
    /// reads as the last, so a stale link still shows something, and a page size
    /// of 0 reads as 1.
    #[must_use]
    pub fn new(page: Option<u32>, total: u64, per_page: u32) -> Self {
        let per_page = per_page.max(1);
        let pages = total
            .div_ceil(u64::from(per_page))
            .clamp(1, u64::from(u32::MAX));
        let pages = u32::try_from(pages).unwrap_or(u32::MAX);
        Self {
            page: page.unwrap_or(1).clamp(1, pages),
            pages,
            total,
            per_page,
        }
    }

    /// How many items the pages before this one hold: the query's offset.
    #[must_use]
    pub fn offset(self) -> u64 {
        u64::from(self.page.saturating_sub(1)) * u64::from(self.per_page)
    }

    /// The numbers of the first and last item of the page, counting from 1, or
    /// `None` when nothing matches.
    #[must_use]
    pub fn range(self) -> Option<(u64, u64)> {
        (self.total > 0).then(|| {
            let first = self.offset() + 1;
            (
                first,
                (first + u64::from(self.per_page) - 1).min(self.total),
            )
        })
    }

    /// The page before this one, if there is one.
    #[must_use]
    pub const fn previous(self) -> Option<u32> {
        if self.page > 1 {
            Some(self.page - 1)
        } else {
            None
        }
    }

    /// The page after this one, if there is one.
    #[must_use]
    pub const fn next(self) -> Option<u32> {
        if self.page < self.pages {
            Some(self.page + 1)
        } else {
            None
        }
    }

    /// Decodes a page or a page size, refusing zero as [`Self::new`] never builds
    /// it, so a decoded page's offset can't underflow.
    fn non_zero<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        NonZeroU32::deserialize(deserializer).map(NonZeroU32::get)
    }
}

/// Everything an administrator sees about one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserDetail {
    /// Profile and status.
    pub user: User,
    /// Whether the account is an administrator. The dashboard changes only the
    /// accounts of non-administrators.
    pub administrator: bool,
    /// Email addresses, primary first.
    pub emails: Vec<Email>,
    /// Active passkeys, without their cryptographic contents.
    pub passkeys: Vec<Passkey>,
    /// Linked social identities.
    pub identities: Vec<Identity>,
    /// Active sessions, newest first.
    pub sessions: Vec<Session>,
    /// The browsers it knows, most recently seen first.
    pub known_devices: Vec<KnownDevice>,
    /// Remembered consents to applications.
    pub consents: Vec<Consent>,
    /// The account's deletion, while it is scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletion: Option<ScheduledDeletion>,
}

/// An account's scheduled deletion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledDeletion {
    /// When it was scheduled.
    pub requested_at: DateTime<Utc>,
    /// When the purge job may delete the account.
    pub purge_after: DateTime<Utc>,
    /// Why its purge keeps failing, once it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<PurgeFailure>,
}

/// Why an account's purge keeps failing, and when it is tried again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeFailure {
    /// Failed attempts in a row.
    pub attempts: u64,
    /// The latest failure's message chain.
    pub last_error: String,
    /// When the purge job tries again.
    pub next_attempt_at: DateTime<Utc>,
}

/// An email address of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Email {
    /// The normalized address.
    pub address: String,
    /// When it was verified, if it was.
    pub verified_at: Option<DateTime<Utc>>,
    /// Whether it is the account's primary address.
    pub primary: bool,
}

/// An active browser session of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Session ID, the `sid` of the tokens issued from it.
    pub id: SessionId,
    /// How the session authenticated.
    pub methods: Vec<AuthenticationMethod>,
    /// When it signed in.
    pub authenticated_at: DateTime<Utc>,
    /// When it last proved possession of a passkey.
    pub passkey_confirmed_at: Option<DateTime<Utc>>,
    /// Last recorded activity.
    pub last_seen_at: DateTime<Utc>,
    /// When it expires.
    pub expires_at: DateTime<Utc>,
    /// The client whose device it is, when a device signed in to that client
    /// with a code; absent for a browser's session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<ClientId>,
    /// The admin dashboard's sessions resting on it, newest first: an
    /// administrator's, while they last.
    pub dashboard: Vec<DashboardSession>,
}

/// A session of the admin dashboard, which rests on an auth session: it lasts
/// while that one does, until it goes unused too long or reaches `expires_at`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DashboardSession {
    /// The auth session it rests on.
    pub session_id: SessionId,
    /// When the administrator signed in to the dashboard.
    pub signed_in_at: DateTime<Utc>,
    /// Its last request.
    pub last_used_at: DateTime<Utc>,
    /// When it ends, however busy.
    pub expires_at: DateTime<Utc>,
}

impl DashboardSession {
    /// Those of `sessions` resting on the auth session `session_id`, in order.
    #[must_use]
    pub fn on(sessions: &[Self], session_id: SessionId) -> Vec<Self> {
        sessions
            .iter()
            .filter(|session| session.session_id == session_id)
            .cloned()
            .collect()
    }
}

/// A browser that signed in to an account within the last 400 days, signed in
/// now or not, as its device cookie identifies it: a sign-in from any other one
/// alerts the account's owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    /// The browser and platform it last signed in with, if recorded.
    pub device: Option<UserAgentFamily>,
    /// When it first signed in.
    pub first_seen_at: DateTime<Utc>,
    /// When it last signed in.
    pub last_seen_at: DateTime<Utc>,
}

/// The scopes granted to one application for an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// The application's client ID.
    pub client_id: String,
    /// The audience of the tokens it receives.
    pub audience: String,
    /// Whether the app received access through trust without a consent prompt.
    pub implicit: bool,
    /// The granted scopes.
    pub scopes: Vec<String>,
}

/// A signup invitation, without its secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    /// Invitation ID.
    pub id: TokenId,
    /// The normalized address it was mailed to, which the account created with
    /// it starts with. `None` for a link administrators passed on themselves.
    pub email: Option<String>,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// When it stops being accepted.
    pub expires_at: DateTime<Utc>,
    /// When an account redeemed it.
    pub redeemed_at: Option<DateTime<Utc>>,
    /// When it was revoked.
    pub revoked_at: Option<DateTime<Utc>>,
}

impl Invitation {
    /// Whether it can still be used, as of `now`.
    #[must_use]
    pub fn state(&self, now: DateTime<Utc>) -> InvitationState {
        if self.redeemed_at.is_some() {
            InvitationState::Redeemed
        } else if self.revoked_at.is_some() {
            InvitationState::Revoked
        } else if self.expires_at <= now {
            InvitationState::Expired
        } else {
            InvitationState::Open
        }
    }
}

/// Whether an invitation can still be used: the first that applies. The
/// database finds and redeems only an open one, by the same rule in SQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationState {
    /// An account was created with it.
    Redeemed,
    /// An administrator or operator revoked it.
    Revoked,
    /// Its link expired unused.
    Expired,
    /// Its link works.
    Open,
}

/// A new invitation, and how its link reaches the person it invites.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedInvitation {
    /// Invitation ID, to resend or revoke it.
    pub id: TokenId,
    /// How its link reaches them.
    pub sent: InvitationSent,
    /// When the link stops working.
    pub expires_at: DateTime<Utc>,
}

/// How a new invitation's single-use link reaches the person it invites.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationSent {
    /// The link, shown only this once, for administrators to pass on.
    Link(Url),
    /// Mailed to this normalized address. Nobody else sees the link.
    Mailed(String),
}

/// An API registered as a resource (RFC 8707): what access tokens are issued
/// for, under its identifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resource {
    /// Its ID, which never changes or comes back.
    pub id: ResourceId,
    /// The confidential client that authenticates as this API.
    pub client_id: Option<ClientId>,
    /// Its identifier, an absolute https URI: the `aud` of its tokens.
    pub identifier: String,
    /// The name consent screens show.
    pub display_name: String,
    /// The account that manages it; `None` for one operators manage.
    pub owner_id: Option<UserId>,
    /// When it was registered.
    pub created_at: DateTime<Utc>,
    /// When its name or scopes last changed.
    pub updated_at: DateTime<Utc>,
}

/// A scope a resource defines, with what the consent page says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeDefinition {
    /// The scope, as clients request it.
    pub name: String,
    /// What it lets a client do, in the user's words.
    pub description: String,
    /// Whether this scope must never be issued by exchange.
    #[serde(default)]
    pub sensitive: bool,
}

/// What an account let a client do with a resource: the resource, and the scopes
/// of it the client asked for, each as the consent page describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantedResource {
    /// The resource's identifier, the audience of the client's tokens for it.
    pub identifier: String,
    /// The name its owner gave it.
    pub display_name: String,
    /// The scopes of it the client asked for, by name.
    pub scopes: Vec<ScopeDefinition>,
    /// Permissions other APIs offer for these scopes, as shown in Connected apps.
    #[serde(default)]
    pub delegations: Vec<DelegatedScope>,
}

impl GrantedResource {
    /// Each downstream API its scopes reach, by name, with what each allows there.
    #[must_use]
    pub fn reach(&self) -> Vec<(&str, Vec<&str>)> {
        let mut reach: Vec<(&DelegatedScope, Vec<&str>)> = Vec::new();
        for scope in &self.delegations {
            match reach.last_mut() {
                Some((api, can)) if api.target == scope.target => can.push(&scope.description),
                _ => reach.push((scope, vec![&scope.description])),
            }
        }
        reach
            .into_iter()
            .map(|(api, can)| (api.target_name.as_str(), can))
            .collect()
    }
}

/// A downstream permission a scope on a connected app's token can reach, through
/// up to three exchanges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegatedScope {
    /// The downstream API's identifier.
    pub target: String,
    /// The name its owner gave the downstream API.
    pub target_name: String,
    /// The downstream scope.
    pub to_scope: String,
    /// What the downstream scope allows, as its owner described it.
    pub description: String,
}

/// A client's access to a resource: the scopes of the resource it may request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceAccess {
    /// The client.
    pub client_id: ClientId,
    /// The client's consent-screen name; empty once it is deleted.
    pub client_name: String,
    /// The scopes of the resource the client may request.
    pub scopes: Vec<String>,
    /// When the access was first granted.
    pub granted_at: DateTime<Utc>,
}

/// One incoming permission the target API's owner has granted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delegation {
    /// The API receiving the original token.
    pub source: ResourceIdentifier,
    /// The scope its token must carry.
    pub from_scope: ResourceScope,
    /// The scope it may get at this API.
    pub to_scope: ResourceScope,
}

/// Who manages the other API of a delegation, and what its scopes let an app do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DelegationTerms {
    /// The account managing the other API, or `None` when operators do. Left out
    /// of its JSON.
    #[serde(skip)]
    pub owner_id: Option<UserId>,
    /// That account's current handle, if it has one.
    pub owner_handle: Option<Handle>,
    /// What `from_scope` lets an app do, as the source API's owner described it.
    pub from_description: String,
    /// What `to_scope` lets an app do, as the target API's owner described it.
    pub to_description: String,
    /// Whether `to_scope` is sensitive: exchange then never grants it.
    pub sensitive: bool,
}

/// An incoming permission, with its source API's name and whether that API's
/// owner accepted it: until then, exchange ignores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IncomingDelegation {
    /// The source API's name.
    pub source_name: String,
    /// The permission.
    #[serde(flatten)]
    pub mapping: Delegation,
    /// The source API's manager, and what the scopes mean.
    #[serde(flatten)]
    pub terms: DelegationTerms,
    /// Whether the source API's owner accepted it.
    pub accepted: bool,
}

/// A permission another API offers an API: its tokens carrying
/// `from_scope` may become `to_scope` at `target`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// The API offering it.
    pub target: ResourceIdentifier,
    /// The scope the API's tokens must carry.
    pub from_scope: ResourceScope,
    /// The scope it may get at `target`.
    pub to_scope: ResourceScope,
}

/// An outgoing permission, with its target API's name and whether this API's
/// owner accepted it: until then, exchange ignores it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OutgoingDelegation {
    /// The target API, as an answer names it. Left out of its JSON.
    #[serde(skip)]
    pub target_id: ResourceId,
    /// The target API's name.
    pub target_name: String,
    /// The permission.
    #[serde(flatten)]
    pub offer: Offer,
    /// The target API's manager, and what the scopes mean.
    #[serde(flatten)]
    pub terms: DelegationTerms,
    /// Whether this API's owner accepted it.
    pub accepted: bool,
}

/// A resource with its scopes and the clients it admits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResourceDetail {
    /// The resource.
    #[serde(flatten)]
    pub resource: Resource,
    /// The scopes it defines, by name.
    pub scopes: Vec<ScopeDefinition>,
    /// The clients that may ask for its tokens, by client ID.
    pub access: Vec<ResourceAccess>,
    /// The name of its API client, or `None` when it has none.
    pub client_name: Option<String>,
    /// Permissions this API gives other APIs to act for a user.
    pub delegations: Vec<IncomingDelegation>,
    /// Permissions other APIs offer this one, accepted or not.
    pub outgoing: Vec<OutgoingDelegation>,
}

impl ResourceDetail {
    /// The permission `mapping` this one gives another API, accepted or not.
    #[must_use]
    pub fn granted(&self, mapping: &Delegation) -> Option<&IncomingDelegation> {
        self.delegations
            .iter()
            .find(|known| known.mapping == *mapping)
    }

    /// The permission the API `target` offers this one, from this one's scope
    /// `from` to its scope `to`, accepted or not.
    #[must_use]
    pub fn offered(
        &self,
        target: ResourceId,
        (from, to): (&ResourceScope, &ResourceScope),
    ) -> Option<&OutgoingDelegation> {
        self.outgoing.iter().find(|known| {
            known.target_id == target
                && known.offer.from_scope == *from
                && known.offer.to_scope == *to
        })
    }

    /// Its API client as `<name> (<id>)`, or the text "None" when it has none.
    #[must_use]
    pub fn api_client(&self) -> String {
        match (&self.resource.client_id, &self.client_name) {
            (Some(id), Some(name)) => format!("{name} ({id})"),
            (Some(id), None) => id.to_string(),
            (None, _) => "None".to_owned(),
        }
    }
}

/// A resource a client may ask for tokens for, with the scopes it may request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientResource {
    /// The resource's identifier.
    pub resource: String,
    /// The scopes of the resource the client may request.
    pub scopes: Vec<String>,
}

/// An OIDC client: everything but its secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    /// Client ID.
    pub id: ClientId,
    /// Name shown on consent screens.
    pub display_name: String,
    /// Allowed authorization redirect URIs.
    pub redirect_uris: Vec<String>,
    /// Allowed post-logout redirect URIs.
    pub post_logout_uris: Vec<String>,
    /// Scopes it may request.
    pub allowed_scopes: Vec<String>,
    /// The resources it may request tokens for, beside itself, by identifier.
    #[serde(default)]
    pub resources: Vec<ClientResource>,
    /// The grants it may use at the token endpoint, under their RFC 7591 name.
    pub grant_types: Vec<GrantType>,
    /// Whether it is usable.
    pub enabled: bool,
    /// Whether it skips the consent screen.
    pub trusted: bool,
    /// Whether it must push its authorization requests (RFC 9126). Absent from
    /// auth releases that predate them.
    #[serde(default)]
    pub require_pushed_authorization_requests: bool,
    /// How it authenticates at the token endpoint.
    pub token_endpoint_auth_method: ClientAuthMethod,
    /// Where logout tokens are posted when a session it holds tokens from ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backchannel_logout_uri: Option<String>,
    /// The limits it is registered under. Absent from auth releases that predate
    /// dynamic registration, whose clients are all standard.
    #[serde(default)]
    pub registration_policy: RegistrationPolicy,
    /// The account that manages it; absent when none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<UserId>,
    /// How it was registered.
    pub created_via: CreatedVia,
    /// The registration token it registered itself with, until cleanup deletes the
    /// token; absent for any other client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_token_id: Option<TokenId>,
    /// When a token was last issued to it, to within an hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<DateTime<Utc>>,
    /// When an administrator or operator suspended it: it stays disabled, and
    /// its owner cannot enable it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspended_at: Option<DateTime<Utc>>,
    /// When it was deleted. It stays listed, disabled, so its ID is never reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<DateTime<Utc>>,
}

impl Client {
    /// Whether it signs users in, and why not.
    #[must_use]
    pub const fn status(&self) -> ClientStatus {
        ClientStatus::of(self.enabled, self.suspended_at, self.deleted_at)
    }
}

/// One OIDC client as its page and `client show` show it: the client as listed,
/// with its kind, when it was registered and changed, whether it manages its own
/// registration, and its secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientDetail {
    /// The client, as the list shows it.
    #[serde(flatten)]
    pub client: Client,
    /// Public, or confidential with secrets.
    pub kind: ClientKind,
    /// When it was registered.
    pub created_at: DateTime<Utc>,
    /// When its registration last changed.
    pub updated_at: DateTime<Utc>,
    /// Whether a registration access token manages its registration (RFC 7592).
    pub registration_access: bool,
    /// A confidential client's secrets, oldest first, expired ones included.
    pub secrets: Vec<SecretLifetime>,
}

/// One of a confidential client's secrets: when it was made and when it stops
/// working, never its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretLifetime {
    /// The secret.
    pub id: ClientSecretId,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When a rotation made it stop working, if one did.
    pub expires_at: Option<DateTime<Utc>>,
}

/// Where an account recovery stands. The database crate computes it as it reads
/// one; the migration's `undoable_recovery` is the one SQL copy, which the
/// database's backstops use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecoveryState {
    /// Its link works: not used, cancelled or undone, and not expired.
    Open,
    /// Its link was used and its probation has not ended: its passkey signs in
    /// but never confirms a session, and a passkey from before it can undo it.
    Probation {
        /// When the probation ends.
        settles_at: DateTime<Utc>,
    },
    /// Its probation ended: its passkey is an ordinary passkey.
    Settled,
    /// It expired unused, or was cancelled or undone.
    Ended,
}

impl RecoveryState {
    /// Whether the recovery can still be undone: its link works, or it is in
    /// probation.
    #[must_use]
    pub const fn undoable(self) -> bool {
        matches!(self, Self::Open | Self::Probation { .. })
    }
}

/// A recent recovery of an account, as support reviews it before starting
/// another: where it stands, and the passkey its link enrolled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    /// The recovery.
    pub id: RecoveryId,
    /// When it started.
    pub started_at: DateTime<Utc>,
    /// When its link stops, or stopped, working unused.
    pub expires_at: DateTime<Utc>,
    /// When its link enrolled a passkey, if it did.
    pub completed_at: Option<DateTime<Utc>>,
    /// When it was cancelled before its link was used.
    pub cancelled_at: Option<DateTime<Utc>>,
    /// When it was undone, by its owner or by support.
    pub undone_at: Option<DateTime<Utc>>,
    /// Where it stands now.
    pub state: RecoveryState,
    /// The passkey its link enrolled, if it did.
    pub passkey: Option<RecoveryPasskey>,
}

impl Recovery {
    /// Where it stands, as people read it: its state, with why one ended.
    #[must_use]
    pub const fn standing(&self) -> RecoveryStanding {
        match self.state {
            RecoveryState::Open => RecoveryStanding::Unused,
            RecoveryState::Probation { settles_at } => RecoveryStanding::Probation { settles_at },
            RecoveryState::Settled => RecoveryStanding::Settled,
            RecoveryState::Ended => match (self.undone_at, self.cancelled_at) {
                (Some(at), _) => RecoveryStanding::Undone(at),
                (None, Some(at)) => RecoveryStanding::Cancelled(at),
                (None, None) => RecoveryStanding::Expired,
            },
        }
    }
}

/// Where a recovery stands, as the dashboard and the CLI say it: its
/// [`RecoveryState`], with an ended one split by why it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryStanding {
    /// Its link works, and was not used yet.
    Unused,
    /// Its link was used: its passkey signs in, confirms no change, and the
    /// recovery can be undone until `settles_at`.
    Probation {
        /// When the probation ends.
        settles_at: DateTime<Utc>,
    },
    /// Its probation ended.
    Settled,
    /// It was undone, after its link was used.
    Undone(DateTime<Utc>),
    /// It was cancelled before its link was used.
    Cancelled(DateTime<Utc>),
    /// Its link expired unused.
    Expired,
}

/// The passkey a recovery's link enrolled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryPasskey {
    /// The passkey.
    pub id: PasskeyId,
    /// Its label, while its row exists.
    pub friendly_name: Option<String>,
    /// Whether it is still active.
    pub active: bool,
}

/// The event list's query. Every filter is optional.
#[cfg(feature = "events")]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventSearch {
    /// Only this event, whatever its kind: an administrator's view of an account
    /// is found by its ID without asking for the views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<EventId>,
    /// Only events concerning this account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<UserId>,
    /// Only events of this kind, e.g. `session_revoked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::events::EventKind>,
    /// Whether administrators' views of accounts are listed too. They are left
    /// out unless asked for, here or as the `kind`, so the list shows changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub views: bool,
    /// The page wanted, counting from 1 at the newest; the first when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// One page of domain events, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPage {
    /// The matching events.
    pub events: Vec<Event>,
    /// Where the page stands among every match.
    pub paging: Paging,
}

/// A recorded domain event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Event ID.
    pub id: EventId,
    /// When it was recorded.
    pub occurred_at: DateTime<Utc>,
    /// Who caused it, e.g. `{"type": "admin", "user_id": …, "session_id": …}`.
    pub actor: serde_json::Value,
    /// The current handle of the administrator who caused it, when one did and
    /// their account still exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub administrator: Option<Handle>,
    /// The account it concerns, if any.
    pub subject: Option<UserId>,
    /// The trace of the request or job that recorded it, to look up in telemetry
    /// while the trace is kept. Absent for events recorded outside a trace, such as
    /// by the command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
    /// What happened: `{"kind": …, "data": …}`, as auth stores it. Personal values
    /// read `{"$personal": value}`, or `"$erased"` once deleted. An event of a kind
    /// or payload version the serving release does not know, written by a newer
    /// one, also carries its `version`.
    pub event: serde_json::Value,
    /// Why the administrator or operator who caused it did, as they wrote it,
    /// while kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The request's IP address, while kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<IpAddr>,
    /// The request's browser and platform, while kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<UserAgentFamily>,
    /// Whether retention or a purge deleted its personal data: the IP address,
    /// device and reason.
    #[serde(default)]
    pub erased: bool,
}

impl Event {
    /// Who caused it.
    ///
    /// # Errors
    ///
    /// Returns why its stored `actor` is not one this release knows.
    #[cfg(feature = "events")]
    pub fn actor(&self) -> Result<crate::events::Actor, serde_json::Error> {
        crate::events::Actor::deserialize(&self.actor)
    }

    /// Its kind, e.g. `session_revoked`, if its stored `event` names one.
    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        self.event.get("kind").and_then(serde_json::Value::as_str)
    }
}

/// An origin approved for a client's pages to sign users in with passkeys, which
/// `/.well-known/webauthn` lists as a `WebAuthn` related origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedOrigin {
    /// The origin, as browsers send it.
    pub origin: RelatedOrigin,
    /// The client whose pages are on it.
    pub client_id: ClientId,
    /// When it was approved.
    pub approved_at: DateTime<Utc>,
}

/// An administrator account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Administrator {
    /// The administrator's account.
    pub user_id: UserId,
    /// The account's handle.
    pub handle: Handle,
    /// The account's profile picture, served at `/pictures/{id}` on auth, while the
    /// account is active: auth serves it only then.
    pub picture: Option<PictureId>,
    /// When the rights were granted.
    pub granted_at: DateTime<Utc>,
}

/// An announcement to accounts, such as a security incident or a change to the
/// privacy policy: a draft until it is sent, and unchanged once it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    /// Announcement ID.
    pub id: AnnouncementId,
    /// The email's subject, and its title in the recipients' settings.
    pub subject: String,
    /// Its text, as typed: paragraphs separated by blank lines.
    pub body: String,
    /// Whether it goes to every account, rather than to chosen ones.
    pub everyone: bool,
    /// Whether it is emailed to every recipient with a primary verified address,
    /// whatever their preference, as a security incident or a change to the
    /// privacy policy or terms must be.
    pub essential: bool,
    /// Counts its draft's changes: sending names the one its sender checked.
    pub revision: u64,
    /// How many accounts it goes to: the chosen ones, or every account, as of
    /// now for a draft and as of its sending once sent. Purged accounts no longer
    /// count.
    pub recipients: u64,
    /// Whether auth still knows whom it went to: cleanup deletes its recipients
    /// a year after it is sent, and `recipients`, with how many were mailed or
    /// read it, then count none.
    pub recipients_kept: bool,
    /// When it was drafted.
    pub created_at: DateTime<Utc>,
    /// When its draft last changed.
    pub updated_at: DateTime<Utc>,
    /// When it was sent; `None` while it is a draft.
    pub sent_at: Option<DateTime<Utc>>,
}

impl Announcement {
    /// Whom its email reaches, after how many: e.g. "12 with a primary verified
    /// address".
    #[must_use]
    pub const fn emailed(&self) -> &'static str {
        if self.essential {
            "with a primary verified address"
        } else {
            "with a primary verified address who receive announcements by email"
        }
    }

    /// Whether it is essential, as its pages and the CLI say it.
    #[must_use]
    pub const fn essentiality(&self) -> &'static str {
        if self.essential {
            "Yes: emailed whatever the recipient's preference"
        } else {
            "No: recipients who turned announcement emails off only find it in their inbox"
        }
    }

    /// The paragraphs of an announcement's text `body`, split at blank lines, each
    /// a list of its lines, so every page and email shows the line breaks it was
    /// written with.
    #[must_use]
    pub fn paragraphs(body: &str) -> Vec<Vec<&str>> {
        let mut paragraphs = Vec::new();
        let mut paragraph = Vec::new();
        for line in body.lines().map(str::trim_end) {
            if line.trim().is_empty() {
                if !paragraph.is_empty() {
                    paragraphs.push(std::mem::take(&mut paragraph));
                }
            } else {
                paragraph.push(line);
            }
        }
        if !paragraph.is_empty() {
            paragraphs.push(paragraph);
        }
        paragraphs
    }
}

/// One announcement, with who its email reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnouncementDetail {
    /// The announcement.
    pub announcement: Announcement,
    /// The accounts it was chosen for, by handle; empty for one to everyone.
    pub accounts: Vec<User>,
    /// How many of its recipients have a primary verified address, which its
    /// email goes to, as of now: the others only see it in their inbox.
    pub mailed: u64,
    /// How many of its recipients have read it in their inbox, once it is sent.
    pub read: u64,
    /// Its emails in the delivery queue, by status, once it is sent. The queue
    /// deletes them 7 days after they succeed, 30 after they fail.
    pub emails: AnnouncementEmails,
}

/// An announcement's emails in the delivery queue, by status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnouncementEmails {
    /// Waiting for an attempt, or being attempted.
    pub pending: u64,
    /// Accepted by the relay.
    pub succeeded: u64,
    /// Refused for good, or past their retries.
    pub failed: u64,
    /// Cancelled by an administrator or operator.
    pub cancelled: u64,
}

/// The result of verifying the audit chain, as `auth-service audit verify` prints
/// it and the audit log records it, as `AuditEvent::ChainVerified`, for
/// the dashboard's audit page to show. Verification stops at the first problem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditVerification {
    /// The first position that does not match, or `None` if the chain is intact.
    pub broken: Option<ChainBreak>,
    /// Sealed events whose hash was recomputed.
    pub events_checked: u64,
    /// Checkpoints whose signature was checked.
    pub checkpoints_checked: u64,
    /// Events not sealed yet. They are sealed within seconds, once every older
    /// transaction has finished.
    pub unsealed: u64,
    /// The checkpoint the chain was last pruned through, which it extends.
    pub anchor: Option<ChainPoint>,
    /// The newest sealed event.
    pub newest: Option<ChainPoint>,
    /// The newest checkpoint.
    pub latest_checkpoint: Option<ChainPoint>,
    /// The keys checkpoint signatures were checked against.
    pub keys: VerificationKeys,
}

/// A position on the audit chain and the chain hash through it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainPoint {
    /// The position, from 1.
    pub position: u64,
    /// The chain hash, in standard base64 as checkpoints write it.
    pub hash: String,
}

impl std::fmt::Display for ChainPoint {
    /// Writes the position and hash, e.g. `3037 b3Fx…=`.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {}", self.position, self.hash)
    }
}

/// Where the audit chain stops matching.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainBreak {
    /// The first position that does not match. The change may also be a removal
    /// or insertion just before it.
    pub position: u64,
    /// What does not match there.
    pub problem: ChainProblem,
}

/// What does not match at a [`ChainBreak`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainProblem {
    /// No sealed event has the position.
    MissingEvent,
    /// A sealed event remains at or before the anchor, which pruning would have
    /// deleted: the anchor was moved to hide it.
    EventBeforeAnchor,
    /// The event's content or position does not match its stored chain hash.
    EventChanged,
    /// The event was sealed out of the order events were recorded in, which
    /// histories list them in: its transaction and sequence, which the chain does
    /// not cover, do not come after the previous event's.
    OutOfOrder,
    /// The chain recomputed through the position does not match the checkpoint
    /// signed there: an event before it was changed and the stored hashes
    /// recomputed.
    CheckpointMismatch,
    /// The checkpoint's signature does not verify against the keys.
    CheckpointSignature,
    /// The checkpoint's note does not match its stored position and head.
    CheckpointMalformed,
    /// A checkpoint was signed at the position, but the chain ends before it:
    /// newer events were deleted.
    CheckpointBeyondChain,
}

impl std::fmt::Display for ChainProblem {
    /// Explains the problem in a sentence fragment.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::MissingEvent => "no sealed event has this position",
            Self::EventBeforeAnchor => {
                "a sealed event remains here, at or before the anchor it was pruned through"
            }
            Self::EventChanged => "the event does not match its chain hash",
            Self::OutOfOrder => {
                "the event's recorded order does not come after the previous event's"
            }
            Self::CheckpointMismatch => {
                "the recomputed chain does not match the checkpoint signed here"
            }
            Self::CheckpointSignature => "the checkpoint's signature does not verify",
            Self::CheckpointMalformed => {
                "the checkpoint's note does not match its stored position and head"
            }
            Self::CheckpointBeyondChain => {
                "a checkpoint was signed here, but the chain ends before it"
            }
        })
    }
}

/// The keys checkpoint signatures were checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationKeys {
    /// The keys committed to the repository (`docs/dev/security/audit-key.pub`).
    Committed,
    /// Keys the operator gave on the command line.
    Given,
    /// The server's own key, since none is committed for its environment, as on a
    /// preview. A compromised server could have signed with it.
    Uncommitted,
}

impl std::fmt::Display for VerificationKeys {
    /// Describes the keys.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Committed => "committed",
            Self::Given => "given with --key",
            Self::Uncommitted => "this server's own, which is not committed",
        })
    }
}

/// The dashboard's audit page: the chain as stored, the newest verification the
/// audit log records, and one page of the checkpoints after the anchor, newest
/// first. Reading it recomputes nothing, so it costs the same however long the
/// history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditPage {
    /// The chain as stored, not verified.
    pub chain: StoredChain,
    /// The newest verification recorded, if any.
    pub verified: Option<RecordedVerification>,
    /// The page's checkpoints, judged by `verified`.
    pub checkpoints: Vec<AuditCheckpoint>,
    /// Where the page stands among every checkpoint after the anchor.
    pub paging: Paging,
}

/// The audit chain as stored, read without recomputing or checking anything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredChain {
    /// The checkpoint the chain was last pruned through, which it extends.
    pub anchor: Option<ChainPoint>,
    /// The newest sealed event, or the anchor once every sealed event was pruned.
    pub newest: Option<ChainPoint>,
    /// Events not sealed yet.
    pub unsealed: u64,
}

/// A verification of the audit chain, and when the audit log recorded it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedVerification {
    /// When it was recorded, just after it finished.
    pub at: DateTime<Utc>,
    /// What it found.
    pub verification: AuditVerification,
}

/// A signed checkpoint, and whether the chain may be pruned through it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditCheckpoint {
    /// Its position and the head it signs.
    pub point: ChainPoint,
    /// When it was signed.
    pub signed_at: DateTime<Utc>,
    /// Whether `auth-service audit prune --through` its position would prune.
    pub pruning: Pruning,
}

/// Whether the chain may be pruned through a checkpoint, by the rules `audit
/// prune` applies, as far as a verification shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pruning {
    /// It may: the anchor precedes it, and the verification found no break at or
    /// before it.
    Prunable,
    /// The chain was already pruned through it or a later checkpoint.
    Pruned {
        /// The anchor's position.
        anchor: u64,
    },
    /// The chain breaks at or before it.
    Broken(ChainBreak),
}

impl Pruning {
    /// Whether the chain, pruned through `anchor` and found `broken` by a
    /// verification, may be pruned through the checkpoint at `position`. `audit
    /// prune` judges by a verification it just made, and the dashboard's audit page
    /// by the newest one recorded.
    #[must_use]
    pub fn of(anchor: Option<&ChainPoint>, broken: Option<&ChainBreak>, position: u64) -> Self {
        match (anchor, broken) {
            (Some(anchor), _) if anchor.position >= position => Self::Pruned {
                anchor: anchor.position,
            },
            (_, Some(broken)) if broken.position <= position => Self::Broken(broken.clone()),
            _ => Self::Prunable,
        }
    }
}

crate::str_enum! {
    /// Where a delivery is in its life.
    pub enum DeliveryStatus {
        /// Waiting for its next attempt, or being attempted.
        Pending = "pending",
        /// The receiver accepted it.
        Succeeded = "succeeded",
        /// A permanent error, or retryable errors past the channel's maximum age.
        Failed = "failed",
        /// An administrator or operator cancelled it.
        Cancelled = "cancelled",
    }
}

crate::str_enum! {
    /// A delivery channel, by the name its deliveries store. Never rename a
    /// released one.
    pub enum DeliveryChannel {
        /// Logout tokens, telling apps that a session ended.
        BackchannelLogout = "backchannel_logout",
        /// Messages to account holders about their account.
        Email = "email",
        /// Announcements' emails.
        Announcement = "announcement",
        /// Invitations' emails.
        Invitation = "invitation",
    }
}

impl DeliveryChannel {
    /// Its name, where a list of deliveries is filtered.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BackchannelLogout => "Back-channel logouts",
            Self::Email => "Account emails",
            Self::Announcement => "Announcements",
            Self::Invitation => "Invitations",
        }
    }
}

crate::str_enum! {
    /// What a delivery sends: the kind of message, on the `email` channel, and
    /// the channel itself on one that sends a single kind. A kind only a newer
    /// release queues reads as `Other`.
    pub enum DeliveryKind {
        /// The link that verifies a newly added address.
        VerifyAddress = "verify_address",
        /// A recovery's link.
        RecoveryLink = "recovery_link",
        /// A notification's email: [`DeliverySummary::notification`] says which.
        Notification = "notification",
        /// An announcement's email.
        Announcement = "announcement",
        /// An invitation's link.
        Invitation = "invitation",
        /// A logout token, telling an app that a session ended.
        BackchannelLogout = "backchannel_logout",
        /// A kind this release does not know.
        Other = "other",
    } else Other
}

crate::str_enum! {
    /// Which notification an email delivers, by the `kind` it is stored under,
    /// as `Notification::kind` gives it. One only a newer release writes reads
    /// as `Other`.
    pub enum NotificationKind {
        /// Another verified address became the primary one.
        PrimaryEmailChanged = "primary_email_changed",
        /// An address was removed.
        EmailRemoved = "email_removed",
        /// Support secured the account.
        AccountSecured = "account_secured",
        /// A recovery's link enrolled a passkey.
        Recovered = "recovered",
        /// A recovery was undone.
        RecoveryUndone = "recovery_undone",
        /// Support changed the handle.
        HandleChanged = "handle_changed",
        /// Support changed the display name.
        DisplayNameChanged = "display_name_changed",
        /// Support renamed a passkey.
        PasskeyRenamed = "passkey_renamed",
        /// Support removed the profile picture.
        PictureRemoved = "picture_removed",
        /// The account was disabled.
        AccountDisabled = "account_disabled",
        /// The account was enabled again.
        AccountEnabled = "account_enabled",
        /// The account was scheduled for deletion.
        DeletionScheduled = "deletion_scheduled",
        /// The account was restored.
        AccountRestored = "account_restored",
        /// A new browser signed in.
        NewDeviceSignIn = "new_device_sign_in",
        /// An app was given access.
        AppAuthorized = "app_authorized",
        /// A device was approved to sign in.
        DeviceApproved = "device_approved",
        /// A passkey was added.
        PasskeyAdded = "passkey_added",
        /// A passkey was removed.
        PasskeyRemoved = "passkey_removed",
        /// A social sign-in was linked.
        IdentityLinked = "identity_linked",
        /// A social sign-in was unlinked.
        IdentityUnlinked = "identity_unlinked",
        /// An address was added.
        EmailAdded = "email_added",
        /// An app's refresh token was used twice.
        TokenReused = "token_reused",
        /// Support started a recovery.
        RecoveryStarted = "recovery_started",
        /// Support signed the account out.
        SignedOutBySupport = "signed_out_by_support",
        /// The owner reported activity as not theirs.
        CompromiseReported = "compromise_reported",
        /// A copied passkey's sign-in was refused.
        PasskeyCopied = "passkey_copied",
        /// A sign-in was refused.
        SignInRefused = "sign_in_refused",
        /// An announcement.
        Announcement = "announcement",
        /// A message from administrators.
        Message = "message",
        /// An alert, to an administrator.
        AlertRaised = "alert_raised",
        /// A kind this release does not know.
        Other = "other",
    } else Other
}

impl NotificationKind {
    /// What it tells, in a few words, as a list of deliveries names it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrimaryEmailChanged => "Primary address changed",
            Self::EmailRemoved => "Address removed",
            Self::AccountSecured => "Account secured",
            Self::Recovered => "Recovery used",
            Self::RecoveryUndone => "Recovery undone",
            Self::HandleChanged => "Handle changed",
            Self::DisplayNameChanged => "Display name changed",
            Self::PasskeyRenamed => "Passkey renamed",
            Self::PictureRemoved => "Picture removed",
            Self::AccountDisabled => "Account disabled",
            Self::AccountEnabled => "Account enabled",
            Self::DeletionScheduled => "Deletion scheduled",
            Self::AccountRestored => "Account restored",
            Self::NewDeviceSignIn => "New sign-in",
            Self::AppAuthorized => "App given access",
            Self::DeviceApproved => "Device approved",
            Self::PasskeyAdded => "Passkey added",
            Self::PasskeyRemoved => "Passkey removed",
            Self::IdentityLinked => "Social sign-in linked",
            Self::IdentityUnlinked => "Social sign-in unlinked",
            Self::EmailAdded => "Address added",
            Self::TokenReused => "App access revoked",
            Self::RecoveryStarted => "Recovery started",
            Self::SignedOutBySupport => "Signed out by support",
            Self::CompromiseReported => "Compromise reported",
            Self::PasskeyCopied => "Copied passkey refused",
            Self::SignInRefused => "Sign-in refused",
            Self::Announcement => "Announcement",
            Self::Message => "Support message",
            Self::AlertRaised => "Alert",
            Self::Other => "Notification",
        }
    }
}

/// A delivery as operators list it: what it sends and to whom, read from its
/// recipient and payload, which it leaves out, an emailed address above all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliverySummary {
    /// Delivery identifier.
    pub id: DeliveryId,
    /// Its channel's name.
    pub channel: String,
    /// What it sends.
    pub kind: DeliveryKind,
    /// Which notification it emails, when it emails one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification: Option<NotificationKind>,
    /// The account it is sent to, or the one a logout token signs out. None for
    /// an invitation, whose address belongs to no account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<UserId>,
    /// That account's handle, while the account exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<Handle>,
    /// The app a logout token tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<ClientId>,
    /// That app's name, until the app is deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
    /// Where it goes, as stored: an endpoint's URL, or the IDs its sender
    /// finds an address by.
    pub destination: String,
    /// Where it is in its life.
    pub status: DeliveryStatus,
    /// Attempts so far.
    pub attempts: u64,
    /// When the next attempt is due, while pending.
    pub next_attempt_at: DateTime<Utc>,
    /// The latest attempt's error.
    pub last_error: Option<String>,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// When it succeeded, failed or was cancelled.
    pub finished_at: Option<DateTime<Utc>>,
}

impl DeliverySummary {
    /// What it sends, in words, such as "New sign-in email" or "Back-channel
    /// logout"; its channel's name for a kind this release does not know.
    #[must_use]
    pub fn what(&self) -> String {
        match self.kind {
            DeliveryKind::VerifyAddress => "Address verification email".to_owned(),
            DeliveryKind::RecoveryLink => "Recovery link email".to_owned(),
            DeliveryKind::Notification => {
                let notification = self.notification.unwrap_or(NotificationKind::Other);
                format!("{} email", notification.label())
            }
            DeliveryKind::Announcement => "Announcement email".to_owned(),
            DeliveryKind::Invitation => "Invitation email".to_owned(),
            DeliveryKind::BackchannelLogout => "Back-channel logout".to_owned(),
            DeliveryKind::Other => self.channel.clone(),
        }
    }

    /// Whom it goes to, in words: the app a logout token tells, by its name, or
    /// its ID once deleted, and the account, by its handle, or its ID once it has
    /// none, e.g. "Acme Notes, for @alice". None for an invitation, whose address
    /// belongs to no account, and for a kind this release does not know.
    #[must_use]
    pub fn recipient(&self) -> Option<String> {
        let app = self.client_name.clone().or_else(|| {
            let id = self.client_id.as_ref();
            id.map(ToString::to_string)
        });
        let account = self
            .handle
            .as_ref()
            .map(|handle| format!("@{handle}"))
            .or_else(|| self.user_id.map(|id| id.to_string()));
        match (app, account) {
            (Some(app), Some(account)) => Some(format!("{app}, for {account}")),
            (name, None) | (None, name) => name,
        }
    }

    /// What happened to it last or happens next, and when: "delivered",
    /// "failed" or "cancelled" at the moment it finished, or its "next attempt"
    /// at the moment it is due.
    #[must_use]
    pub fn when(&self) -> (&'static str, DateTime<Utc>) {
        let next = ("next attempt", self.next_attempt_at);
        let Some(finished_at) = self.finished_at else {
            return next;
        };
        match self.status {
            DeliveryStatus::Pending => next,
            DeliveryStatus::Succeeded => ("delivered", finished_at),
            DeliveryStatus::Failed => ("failed", finished_at),
            DeliveryStatus::Cancelled => ("cancelled", finished_at),
        }
    }

    /// Whether an administrator or operator may attempt it again: once it failed
    /// or was cancelled.
    #[must_use]
    pub const fn retryable(&self) -> bool {
        matches!(
            self.status,
            DeliveryStatus::Failed | DeliveryStatus::Cancelled
        )
    }

    /// Whether an administrator or operator may cancel it: while pending or
    /// failed.
    #[must_use]
    pub const fn cancellable(&self) -> bool {
        matches!(
            self.status,
            DeliveryStatus::Pending | DeliveryStatus::Failed
        )
    }
}

crate::str_enum! {
    /// Where a signing key is in its lifecycle.
    pub enum SigningKeyState {
        /// Published ahead of use, so verifiers have it before it signs.
        Next = "next",
        /// Signs new tokens; one per key type.
        Active = "active",
        /// No longer signs, but stays published while its tokens may be valid.
        Retiring = "retiring",
        /// Unpublished, its private key erased; verifies only `id_token_hint`s.
        Retired = "retired",
    }
}

crate::str_enum! {
    /// The family of a signing key, which fixes the algorithms it signs with.
    pub enum SigningKeyType {
        /// RSA, signing RS256.
        Rsa = "rsa",
    }
}

/// A signing key, without its public or private key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningKey {
    /// The key's `kid`.
    pub id: KeyId,
    /// Its family.
    pub key_type: SigningKeyType,
    /// Where it is in its lifecycle.
    pub state: SigningKeyState,
    /// When it was generated.
    pub created_at: DateTime<Utc>,
    /// When it started signing.
    pub activated_at: Option<DateTime<Utc>>,
    /// When it stopped signing.
    pub deactivated_at: Option<DateTime<Utc>>,
    /// When it left the key set.
    pub retired_at: Option<DateTime<Utc>>,
}

/// A handle an administrator or operator reserved: nobody takes it, or a
/// look-alike, until one gives it to an account or removes it from the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservedHandle {
    /// The reserved handle.
    pub handle: Handle,
    /// Who or what it is kept for.
    pub reason: String,
    /// When it was reserved.
    pub reserved_at: DateTime<Utc>,
}

/// A handle no account holds, but that is kept from others until an
/// administrator or operator releases it: one an account held before, which
/// only it may claim again, or a purged account's last one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasedHandle {
    /// The handle.
    pub handle: Handle,
    /// The account that held it, or `None` once purged.
    pub user_id: Option<UserId>,
    /// When the account stopped using it, or `None` for a purged account's last one.
    pub released_at: Option<DateTime<Utc>>,
}

crate::str_enum! {
    /// How far a sign-in to an app got, as the `authorization_steps` analytics
    /// table counts it, in the order a sign-in passes the steps.
    pub enum AuthorizationStepKind {
        /// The app sent the browser here, started a sign-in on its own page, or
        /// a device of it asked for a code.
        Requested = "requested",
        /// Auth sent the browser to the sign-in page.
        SignIn = "sign_in",
        /// Auth sent the browser to the consent page, or showed the person what
        /// a device asks.
        Consent = "consent",
        /// The app got its code, or the person approved its device.
        Authorized = "authorized",
        /// The person declined, on the consent page or for a device.
        Denied = "denied",
        /// One a newer or older release counts, which this one doesn't know:
        /// only read, never recorded.
        Other = "other",
    } else Other
}

crate::str_enum! {
    /// How a passkey can be reached, as the browser said when it was added, as
    /// the `passkeys_used` analytics table counts it.
    pub enum PasskeyTransport {
        /// Built in to the device.
        Internal = "internal",
        /// On a phone, through the browser's phone flow.
        Hybrid = "hybrid",
        /// Over USB.
        Usb = "usb",
        /// Over NFC.
        Nfc = "nfc",
        /// Over Bluetooth.
        Ble = "ble",
        /// Not said, or not one of these.
        Unknown = "unknown",
    } else Unknown
}

/// An initial access token and the clients it registered, without the secret.
#[derive(Clone, Debug, Serialize)]
pub struct RegistrationToken {
    /// Identifies the token for revocation.
    pub id: TokenId,
    /// The account that manages the token and its clients, or none for an operator.
    pub owner_id: Option<UserId>,
    /// The owner's current handle, if any.
    #[serde(skip)]
    pub owner_handle: Option<Handle>,
    /// The name its creator gave it.
    pub label: String,
    /// Registrations left, or none for unlimited use.
    pub remaining_uses: Option<i32>,
    /// When it was issued.
    pub created_at: DateTime<Utc>,
    /// When it stops working.
    pub expires_at: DateTime<Utc>,
    /// When it was revoked, if ever.
    pub revoked_at: Option<DateTime<Utc>>,
    /// Clients in registration order, including deleted clients.
    #[serde(serialize_with = "RegistrationToken::client_ids")]
    pub clients: Vec<TokenClient>,
}

/// A client registered with an initial access token.
#[derive(Clone, Debug, Deserialize)]
pub struct TokenClient {
    /// The ID that links to this client's page.
    pub id: ClientId,
    /// Current display name, empty after deletion.
    pub name: String,
}

impl std::fmt::Display for TokenClient {
    /// Writes the client ID.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id.as_str())
    }
}

/// Whether an initial access token can register another client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationTokenState {
    /// The token can register clients.
    Active,
    /// The last allowed registration used the token.
    Exhausted,
    /// Its lifetime has ended.
    Expired,
    /// Its owner or an operator or administrator revoked it.
    Revoked,
}

impl RegistrationToken {
    /// Writes the client IDs to the account export and CLI output.
    fn client_ids<S: serde::Serializer>(
        clients: &[TokenClient],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(clients.iter().map(|client| &client.id))
    }

    /// The token's state at `now`, in order of precedence: revoked, expired, exhausted, active.
    #[must_use]
    pub fn state(&self, now: DateTime<Utc>) -> RegistrationTokenState {
        if self.revoked_at.is_some() {
            RegistrationTokenState::Revoked
        } else if self.expires_at <= now {
            RegistrationTokenState::Expired
        } else if self.remaining_uses == Some(0) {
            RegistrationTokenState::Exhausted
        } else {
            RegistrationTokenState::Active
        }
    }

    /// Whether this token can still register a client at `now`.
    #[must_use]
    pub fn active(&self, now: DateTime<Utc>) -> bool {
        self.state(now) == RegistrationTokenState::Active
    }
}
