//! What auth pushes of an account: the SCIM core User (RFC 7643 §4.1), limited
//! to what the account holder released to the app, and the changes between two.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sourceorigin_common::{AccountStatus, UserId, admin::ScimDeprovision, protocol::oauth::Scope};
use sourceorigin_database::{ScimAccount, ScimState};

/// The SCIM core User schema's URN.
const USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
/// The SCIM PATCH request's schema URN (RFC 7644 §3.5.2).
const PATCH_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:PatchOp";

/// An account as an app's SCIM endpoint holds it: built by
/// [`ScimUser::for_grant`] from the scopes the account holder approved, or read
/// back from what the app last acknowledged. Stored as JSON, without `schemas`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScimUser {
    /// The account's ID, the `sub` the app receives at sign-in: the key apps
    /// match users on.
    external_id: UserId,
    /// The handle with `profile`, else the account's ID.
    user_name: String,
    /// The display name, with `profile`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    /// The display name again, as `name.formatted`, with `profile`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<ScimName>,
    /// The primary verified address, with `email`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emails: Option<[ScimEmail; 1]>,
    /// Whether the app should let the user in.
    active: bool,
}

/// A SCIM User's `name`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ScimName {
    /// The full name, as it is displayed.
    formatted: String,
}

/// One of a SCIM User's `emails`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ScimEmail {
    /// The address.
    value: String,
    /// Whether it is the primary one: always, as auth releases only that one.
    primary: bool,
}

/// A SCIM resource as a request body: the resource with its `schemas`.
#[derive(Serialize)]
pub(crate) struct WithSchemas<'a, T> {
    /// The schemas the body follows.
    schemas: [&'static str; 1],
    /// The resource.
    #[serde(flatten)]
    body: &'a T,
}

impl ScimUser {
    /// The active User of the account `sub`, `account`, releasing only what
    /// `scopes`, the scopes approved for the app, release: the handle and the
    /// display name with `profile`, the primary verified address with `email`.
    pub(crate) fn for_grant(sub: UserId, account: &ScimAccount, scopes: &[String]) -> Self {
        let granted = |scope: Scope| scopes.iter().any(|granted| granted == scope.as_str());
        let profile = granted(Scope::Profile);
        Self {
            external_id: sub,
            user_name: if profile {
                account.handle.to_string()
            } else {
                sub.to_string()
            },
            display_name: profile.then(|| account.display_name.clone()),
            name: profile.then(|| ScimName {
                formatted: account.display_name.clone(),
            }),
            emails: account
                .email
                .clone()
                .filter(|_| granted(Scope::Email))
                .map(|value| {
                    [ScimEmail {
                        value,
                        primary: true,
                    }]
                }),
            active: true,
        }
    }

    /// The same User, inactive.
    const fn inactive(mut self) -> Self {
        self.active = false;
        self
    }

    /// The account the User is, its `externalId`.
    pub(crate) const fn external_id(&self) -> UserId {
        self.external_id
    }

    /// The request body that creates or replaces the User.
    pub(crate) const fn body(&self) -> WithSchemas<'_, Self> {
        WithSchemas {
            schemas: [USER_SCHEMA],
            body: self,
        }
    }

    /// The User as stored once the app acknowledged it.
    ///
    /// # Panics
    ///
    /// Never: a `ScimUser` always serializes.
    pub(crate) fn stored(&self) -> Value {
        #[expect(
            clippy::expect_used,
            reason = "Strings, a UUID and booleans always serialize to JSON"
        )]
        serde_json::to_value(self).expect("a SCIM User serializes")
    }

    /// Its attributes, by name.
    fn attributes(&self) -> Map<String, Value> {
        match self.stored() {
            Value::Object(attributes) => attributes,
            _ => Map::new(),
        }
    }
}

/// A SCIM PATCH request (RFC 7644 §3.5.2): `replace` for each attribute that
/// changed, `remove` for each no longer released.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct ScimPatch {
    /// The schemas the body follows.
    schemas: [&'static str; 1],
    /// The changes, by attribute name.
    #[serde(rename = "Operations")]
    operations: Vec<PatchOperation>,
}

/// One change of a [`ScimPatch`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum PatchOperation {
    /// The attribute `path` becomes `value`.
    Replace {
        /// The attribute.
        path: String,
        /// Its new value.
        value: Value,
    },
    /// The attribute `path` is removed.
    Remove {
        /// The attribute.
        path: String,
    },
}

impl ScimPatch {
    /// The changes that turn `pushed`, the User the app acknowledged, into
    /// `desired`: `replace` each attribute `desired` has with another value,
    /// `remove` each attribute only `pushed` has, such as `emails` once `email`
    /// is withdrawn or the address removed. The only way a PATCH is built.
    pub(crate) fn between(pushed: &ScimUser, desired: &ScimUser) -> Self {
        let (before, after) = (pushed.attributes(), desired.attributes());
        let removed: Vec<_> = before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .map(|path| PatchOperation::Remove { path: path.clone() })
            .collect();
        let replaced = after
            .into_iter()
            .filter(|(path, value)| before.get(path) != Some(value))
            .map(|(path, value)| PatchOperation::Replace { path, value });
        Self {
            schemas: [PATCH_SCHEMA],
            operations: removed.into_iter().chain(replaced).collect(),
        }
    }

    /// Whether it changes nothing.
    pub(crate) const fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }
}

/// What the app should hold for an account, from the account, its consent and
/// the target as they are when a delivery is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Desired {
    /// The account is active and holds a consent for the app.
    Provisioned(ScimUser),
    /// The account may no longer use the app, and the target keeps its user,
    /// inactive, with what the account still releases.
    Deactivated(ScimUser),
    /// The app should hold no user: the account was purged, or may no longer
    /// use the app and the target deletes its user.
    Absent,
}

impl Desired {
    /// What `state`'s app should hold for the account `sub`.
    pub(crate) fn of(sub: UserId, state: &ScimState) -> Self {
        let Some(account) = &state.account else {
            return Self::Absent;
        };
        let scopes = account.scopes.as_deref();
        let user = ScimUser::for_grant(sub, account, scopes.unwrap_or_default());
        match (account.status, scopes, state.deprovision) {
            (AccountStatus::Active, Some(_), _) => Self::Provisioned(user),
            (_, _, ScimDeprovision::Deactivate) => Self::Deactivated(user.inactive()),
            (_, _, ScimDeprovision::Delete) => Self::Absent,
        }
    }
}
