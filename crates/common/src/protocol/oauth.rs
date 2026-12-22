//! OAuth 2.0 and `OpenID` Connect wire vocabulary, shared by the OIDC provider, the
//! social-login client and the SDKs so every side spells the protocol identically.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::BTreeSet, fmt, str::FromStr};
use thiserror::Error;
use url::Url;

crate::str_enum! {
    /// Token endpoint grants (RFC 6749 §4.1.3, §4.4 and §6, RFC 8628 §3.4).
    pub enum GrantType {
        /// Exchange a single-use authorization code, bound to PKCE.
        AuthorizationCode = "authorization_code",
        /// Rotate a refresh token.
        RefreshToken = "refresh_token",
        /// Poll for the tokens of a device authorization the user approves on
        /// another device (RFC 8628).
        DeviceCode = "urn:ietf:params:oauth:grant-type:device_code",
        /// A confidential client's own credentials, for a token that acts for no
        /// user (RFC 6749 §4.4).
        ClientCredentials = "client_credentials",
        /// Exchange a user's token for a delegated access token (RFC 8693).
        TokenExchange = "urn:ietf:params:oauth:grant-type:token-exchange",
    }
}

crate::str_enum! {
    /// Authorization response types. Only the code flow is supported.
    pub enum ResponseType {
        /// Return an authorization code to the redirect URI.
        Code = "code",
    }
}

crate::str_enum! {
    /// Authorization response modes. Only the query string is supported.
    pub enum ResponseMode {
        /// Code and state go in the redirect's query string.
        Query = "query",
    }
}

crate::str_enum! {
    /// Client authentication methods at the token and revocation endpoints.
    pub enum ClientAuthMethod {
        /// Public client, identified by its ID alone.
        None = "none",
        /// Confidential client, authenticated by HTTP Basic.
        ClientSecretBasic = "client_secret_basic",
    }
}

crate::str_enum! {
    /// OIDC subject identifier types.
    pub enum SubjectType {
        /// Every client sees the same account ID.
        Public = "public",
    }
}

crate::str_enum! {
    /// PKCE code challenge methods (RFC 7636). `plain` is deliberately absent.
    pub enum CodeChallengeMethod {
        /// The challenge is the base64url SHA-256 of the verifier.
        S256 = "S256",
    }
}

crate::str_enum! {
    /// OIDC `prompt` values controlling browser interaction.
    pub enum Prompt {
        /// Fail instead of showing any page.
        None = "none",
        /// Require a fresh sign-in.
        Login = "login",
        /// Require explicit consent.
        Consent = "consent",
        /// Let the user choose an account.
        SelectAccount = "select_account",
    }
}

crate::str_enum! {
    /// The browser interaction an authorization request allows, from its `prompt`
    /// values. `none` excludes every other value (OIDC Core §3.1.2.1), so no
    /// variant both forbids pages and forces one. The spellings are storage values,
    /// not wire ones: build it from the request with [`Self::from_prompts`].
    pub enum Interaction {
        /// No `prompt`: show the sign-in and consent pages only when needed.
        AsNeeded = "as_needed",
        /// `login` or `select_account`: sign in again even with a session.
        Login = "login",
        /// `consent`: ask for consent even for trusted or already consented clients.
        Consent = "consent",
        /// `login` or `select_account`, and `consent`.
        LoginAndConsent = "login_consent",
        /// `none`: fail rather than show the user a page.
        None = "none",
    }
}

impl Interaction {
    /// Combines a request's `prompt` values, repeats allowed. Returns `None` when
    /// `none` comes with any other value.
    ///
    /// ```
    /// use sourceorigin_common::protocol::oauth::{Interaction, Prompt};
    ///
    /// let both = Interaction::from_prompts([Prompt::Consent, Prompt::SelectAccount]);
    /// assert_eq!(both, Some(Interaction::LoginAndConsent));
    /// assert_eq!(Interaction::from_prompts([]), Some(Interaction::AsNeeded));
    /// let repeated = Interaction::from_prompts([Prompt::Login, Prompt::Login]);
    /// assert_eq!(repeated, Some(Interaction::Login));
    /// assert_eq!(Interaction::from_prompts([Prompt::None, Prompt::Login]), None);
    /// ```
    pub fn from_prompts(prompts: impl IntoIterator<Item = Prompt>) -> Option<Self> {
        let (mut none, mut login, mut consent) = (false, false, false);
        for prompt in prompts {
            match prompt {
                Prompt::None => none = true,
                Prompt::Login | Prompt::SelectAccount => login = true,
                Prompt::Consent => consent = true,
            }
        }
        match (none, login, consent) {
            (true, false, false) => Some(Self::None),
            (true, _, _) => None,
            (false, false, false) => Some(Self::AsNeeded),
            (false, true, false) => Some(Self::Login),
            (false, false, true) => Some(Self::Consent),
            (false, true, true) => Some(Self::LoginAndConsent),
        }
    }

    /// Whether the user must sign in again even with a session.
    #[must_use]
    pub const fn forces_login(self) -> bool {
        matches!(self, Self::Login | Self::LoginAndConsent)
    }

    /// Whether the user must consent again even if they already did.
    #[must_use]
    pub const fn forces_consent(self) -> bool {
        matches!(self, Self::Consent | Self::LoginAndConsent)
    }

    /// Whether the request fails rather than show the user a page.
    #[must_use]
    pub const fn is_silent(self) -> bool {
        matches!(self, Self::None)
    }
}

crate::str_enum! {
    /// Standard OIDC scopes. Clients may also be granted registered extension scopes.
    pub enum Scope {
        /// Issue an ID token and allow `UserInfo`.
        OpenId = "openid",
        /// Include profile claims.
        Profile = "profile",
        /// Include email claims.
        Email = "email",
        /// Allow refresh tokens when the client has the refresh token grant.
        OfflineAccess = "offline_access",
    }
}

/// A set of scope tokens (RFC 6749 §3.3), deduplicated and sorted so its space-separated
/// wire form is stable. Holds strings because applications declare their own scopes
/// besides the standard [`Scope`] values.
///
/// ```
/// use sourceorigin_common::protocol::oauth::{InvalidScope, Scopes};
///
/// let granted: Scopes = "profile openid notes:read profile".parse()?;
/// assert_eq!(granted.to_string(), "notes:read openid profile");
/// assert!(granted.contains("notes:read"));
/// assert!("openid".parse::<Scopes>()?.is_subset(&granted));
/// assert_eq!(r#"say"hi""#.parse::<Scopes>(), Err(InvalidScope));
/// # Ok::<(), InvalidScope>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scopes(BTreeSet<String>);

/// A scope list that breaks RFC 6749 §3.3 syntax.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("scope tokens must be printable ASCII without spaces, `\"` or `\\`")]
pub struct InvalidScope;

impl Scopes {
    /// Whether `scope` is a valid scope token: one or more printable ASCII characters
    /// other than space, `"` and `\`.
    /// A `const fn`, so macros can reject invalid scope names at compile time.
    #[must_use]
    pub const fn is_token(scope: &str) -> bool {
        let bytes = scope.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if !Self::is_token_byte(bytes[index]) {
                return false;
            }
            index += 1;
        }
        !bytes.is_empty()
    }

    /// Whether `byte` may appear in a scope token: printable ASCII other than
    /// space, `"` and `\`.
    const fn is_token_byte(byte: u8) -> bool {
        matches!(byte, 0x21 | 0x23..=0x5B | 0x5D..=0x7E)
    }

    /// Adds a standard scope, always a valid one.
    pub fn insert(&mut self, scope: Scope) {
        self.0.insert(scope.as_str().to_owned());
    }

    /// Whether the set contains `scope`.
    #[must_use]
    pub fn contains(&self, scope: &str) -> bool {
        self.0.contains(scope)
    }

    /// Whether every scope in `self` is also in `other`.
    #[must_use]
    pub fn is_subset(&self, other: &Self) -> bool {
        self.0.is_subset(&other.0)
    }

    /// Number of distinct scopes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the set is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Scopes in sorted order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    /// Collects scope tokens, each of which must be one valid scope, such as a grant
    /// read back from the database.
    ///
    /// ```
    /// use sourceorigin_common::protocol::oauth::{InvalidScope, Scopes};
    ///
    /// let granted = Scopes::try_from_iter(["notes:read", "openid"])?;
    /// assert_eq!(granted.to_string(), "notes:read openid");
    /// // Two scopes in one token would serialize as two.
    /// assert_eq!(Scopes::try_from_iter(["notes:read notes:write"]), Err(InvalidScope));
    /// # Ok::<(), InvalidScope>(())
    /// ```
    ///
    /// # Errors
    /// [`InvalidScope`] if any token breaks RFC 6749 §3.3 syntax.
    pub fn try_from_iter<I>(scopes: I) -> Result<Self, InvalidScope>
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        scopes
            .into_iter()
            .map(|scope| {
                let scope = scope.into();
                if Self::is_token(&scope) {
                    Ok(scope)
                } else {
                    Err(InvalidScope)
                }
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl FromIterator<super::resource::ResourceScope> for Scopes {
    /// Collects registered scopes, which already satisfy the wire syntax.
    fn from_iter<I: IntoIterator<Item = super::resource::ResourceScope>>(iter: I) -> Self {
        Self(iter.into_iter().map(String::from).collect())
    }
}

impl FromStr for Scopes {
    type Err = InvalidScope;
    /// Parses a space-separated list. Repeated whitespace is tolerated, as auth always
    /// has; every token must have valid syntax.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from_iter(value.split_ascii_whitespace())
    }
}

impl IntoIterator for Scopes {
    type Item = String;
    type IntoIter = std::collections::btree_set::IntoIter<String>;
    /// Yields the scopes in sorted order.
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl fmt::Display for Scopes {
    /// Writes the space-separated wire form.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, scope) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(" ")?;
            }
            formatter.write_str(scope)?;
        }
        Ok(())
    }
}

impl Serialize for Scopes {
    /// Writes the space-separated wire form.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Scopes {
    /// Parses the space-separated wire form, rejecting invalid scope syntax.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

crate::open_str_enum! {
    /// OAuth and OIDC error codes auth returns from its endpoints and in authorization
    /// error redirects (RFC 6749 §4.1.2.1 and §5.2, OIDC Core §3.1.2.6). Open, so an
    /// SDK still reads an error body carrying a code added after it was built.
    pub enum ErrorCode {
        /// Request parameters break the endpoint's contract.
        InvalidRequest = "invalid_request",
        /// Client authentication failed.
        InvalidClient = "invalid_client",
        /// The client may not use this grant or way of asking, such as a client
        /// that must push its requests sending one through the browser.
        UnauthorizedClient = "unauthorized_client",
        /// An authorization code or refresh token is unusable.
        InvalidGrant = "invalid_grant",
        /// Requested scopes exceed the grant or the client's policy.
        InvalidScope = "invalid_scope",
        /// The requested `resource` is invalid, is not one the client has access
        /// to, or is not the one its grant was issued for (RFC 8707 §2).
        InvalidTarget = "invalid_target",
        /// Bearer or browser authentication failed.
        InvalidToken = "invalid_token",
        /// The access token lacks a scope the request needs (RFC 6750 §3.1).
        InsufficientScope = "insufficient_scope",
        /// The authorization endpoint does not support the requested
        /// `response_type`.
        UnsupportedResponseType = "unsupported_response_type",
        /// The token endpoint does not support the requested grant.
        UnsupportedGrantType = "unsupported_grant_type",
        /// A `prompt=none` request needs the user to sign in.
        LoginRequired = "login_required",
        /// A `prompt=none` request needs the user's consent.
        ConsentRequired = "consent_required",
        /// The user signed in again during the authorization, and still cannot
        /// meet its `acr_values` (`OpenID` Connect Unmet Authentication Requirements
        /// 1.0), as a recovered passkey cannot during its probation.
        UnmetAuthenticationRequirements = "unmet_authentication_requirements",
        /// Signed `request` objects are not supported.
        RequestNotSupported = "request_not_supported",
        /// A `request_uri` is not one this server pushed, or is expired, already
        /// used or another client's (RFC 9101 §6.2, RFC 9126 §4).
        InvalidRequestUri = "invalid_request_uri",
        /// The user declined consent, or refused a device authorization.
        AccessDenied = "access_denied",
        /// The user has not decided on a device authorization yet: poll again
        /// after its interval (RFC 8628 §3.5).
        AuthorizationPending = "authorization_pending",
        /// A device authorization was polled before its interval passed, which
        /// grows by five seconds from now on (RFC 8628 §3.5).
        SlowDown = "slow_down",
        /// A device authorization expired before the user decided: start a new
        /// one (RFC 8628 §3.5).
        ExpiredToken = "expired_token",
        /// A registration's redirect URI is invalid (RFC 7591 §3.2.2).
        InvalidRedirectUri = "invalid_redirect_uri",
        /// A registration's metadata, other than its redirect URIs, is invalid
        /// or not supported (RFC 7591 §3.2.2).
        InvalidClientMetadata = "invalid_client_metadata",
        /// An internal operation failed.
        ServerError = "server_error",
    }
}

/// An `error_description` (RFC 6749 §5.2, RFC 6750 §3): printable ASCII without `"`
/// or `\`. The restriction keeps it valid inside a `WWW-Authenticate` quoted string,
/// so no description can break or inject a header.
///
/// ```
/// use sourceorigin_common::protocol::oauth::ErrorDescription;
///
/// assert!("the code expired".parse::<ErrorDescription>().is_ok());
/// assert!("line\nbreak".parse::<ErrorDescription>().is_err());
/// // Text quoting a library error becomes a valid description.
/// let quoted = ErrorDescription::lossy("expected \"S256\" here\n");
/// assert_eq!(quoted.as_str(), "expected 'S256' here?");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ErrorDescription(String);

/// A description with characters RFC 6749 §5.2 forbids.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("error_description must be printable ASCII without `\"` or `\\`")]
pub struct InvalidDescription;

impl ErrorDescription {
    /// Whether `byte` may appear in a description: a space, or what a scope
    /// token allows.
    const fn allowed(byte: u8) -> bool {
        byte == b' ' || Scopes::is_token_byte(byte)
    }

    /// Makes any text a valid description: `"` becomes `'`, and other forbidden
    /// characters become `?`. For descriptions that quote library errors.
    #[must_use]
    pub fn lossy(text: &str) -> Self {
        Self(
            text.chars()
                .map(|character| match character {
                    '"' => '\'',
                    _ if character.is_ascii() && Self::allowed(character as u8) => character,
                    _ => '?',
                })
                .collect(),
        )
    }

    /// The description text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ErrorDescription {
    type Err = InvalidDescription;
    /// Accepts only the characters RFC 6749 §5.2 allows.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.bytes().all(Self::allowed) {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidDescription)
        }
    }
}

text_conversions!(ErrorDescription, display);

/// JSON error body of auth's OAuth endpoints (RFC 6749 §5.2).
///
/// ```
/// use sourceorigin_common::protocol::oauth::{ErrorCode, ErrorResponse};
///
/// let body: ErrorResponse =
///     serde_json::from_str(r#"{"error":"invalid_grant","error_description":"code expired"}"#)?;
/// assert_eq!(body.error, ErrorCode::InvalidGrant);
/// // A code added after this version is kept rather than failing the body.
/// let newer: ErrorResponse = serde_json::from_str(r#"{"error":"temporarily_unavailable"}"#)?;
/// assert_eq!(newer.error, ErrorCode::Other("temporarily_unavailable".into()));
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(optional_fields))]
pub struct ErrorResponse {
    /// What went wrong.
    pub error: ErrorCode,
    /// What the client should fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_description: Option<ErrorDescription>,
}

crate::str_enum! {
    /// OAuth token type identifiers (RFC 8693 §3). Origin Auth only exchanges access tokens.
    pub enum ExchangeTokenType {
        /// An access token.
        Access = "urn:ietf:params:oauth:token-type:access_token",
        /// A refresh token.
        Refresh = "urn:ietf:params:oauth:token-type:refresh_token",
        /// An `OpenID` Connect ID token.
        Id = "urn:ietf:params:oauth:token-type:id_token",
    }
}

super::sdk_constants! {
    /// The input and output token type for delegated access (RFC 8693).
    pub const ACCESS_TOKEN_TYPE: &str = ExchangeTokenType::Access.as_str();
}

/// The token endpoint's success response (RFC 6749 §5.1), omitting the tokens the
/// grant did not issue.
#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(optional_fields))]
pub struct TokenResponse {
    /// Short-lived signed bearer token for the resource audience.
    pub access_token: String,
    /// The issued token type on an exchange (RFC 8693 §2.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_token_type: Option<ExchangeTokenType>,
    /// The access token's HTTP authentication scheme: auth sends `Bearer`, which
    /// clients compare without regard to case.
    pub token_type: String,
    /// Access token lifetime, in seconds.
    pub expires_in: u32,
    /// Granted scopes.
    pub scope: Scopes,
    /// Signed client-bound identity token, with the `openid` scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_token: Option<String>,
    /// Opaque refresh token: the first of a grant refresh policy permits, or the
    /// replacement of a rotated one. A client that keeps its token gets none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
}

/// The pushed authorization endpoint's success response (RFC 9126 §2.2).
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(optional_fields))]
pub struct PushedAuthorization {
    /// What the browser brings to the authorization endpoint, with `client_id`.
    pub request_uri: String,
    /// Seconds until `request_uri` expires. Auth always sends it; clients redirect
    /// the browser at once, so they ignore it.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u32>,
}

/// The device authorization endpoint's success response (RFC 8628 §3.2). It
/// holds the device code, a credential, so it has no `Debug`.
#[derive(Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(optional_fields))]
pub struct DeviceAuthorization {
    /// What the device polls the token endpoint with. Only the device holds it.
    pub device_code: String,
    /// What the user types at [`Self::verification_uri`], such as `BDFG-HJKL`.
    pub user_code: String,
    /// The page where the user types the code, short enough to type by hand.
    pub verification_uri: Url,
    /// The same page with the code filled in, for a QR code or a link. The user
    /// still confirms there that the code is the one their device shows.
    pub verification_uri_complete: Url,
    /// Seconds until both codes expire.
    pub expires_in: u32,
    /// Seconds the device waits between two polls. A device that polls sooner is
    /// answered `slow_down`, and waits five seconds more from then on.
    pub interval: u32,
}

#[cfg(test)]
mod tests {
    //! Scope list syntax.
    use super::*;

    /// Lists are sorted and deduplicated, and tokens outside RFC 6749 §3.3 are rejected.
    #[test]
    fn scopes_follow_rfc_6749_syntax() {
        let scopes: Scopes = "profile  openid profile notes:read"
            .parse()
            .expect("scopes");
        assert_eq!(scopes.to_string(), "notes:read openid profile");
        assert_eq!(
            serde_json::from_str::<Scopes>("\"openid profile\"").expect("deserialize"),
            "profile openid".parse().expect("scopes")
        );
        for invalid in ["say\"hi\"", "back\\slash", "caf\u{e9}"] {
            assert_eq!(invalid.parse::<Scopes>(), Err(InvalidScope), "{invalid}");
        }
    }
}
