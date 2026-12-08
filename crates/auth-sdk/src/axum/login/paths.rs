//! The paths of the login routes, under the mount point.

/// Starts a login.
pub(super) const LOGIN: &str = "/login";
/// Completes a login: the client's redirect URI.
pub(super) const CALLBACK: &str = "/callback";
/// Ends the session.
pub(super) const LOGOUT: &str = "/logout";
/// Receives auth's logout tokens.
pub(super) const BACKCHANNEL_LOGOUT: &str = "/backchannel-logout";
