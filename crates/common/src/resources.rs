//! What an API, a resource (RFC 8707), offers other APIs, and what an app may ask of it.
//! Its identifier and scopes, which tokens carry, are in [`crate::protocol::resource`].

use crate::protocol::resource::{ResourceIdentifier, ResourceScope};
use serde::{Deserialize, Serialize};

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

/// A resource a client may ask for tokens for, with the scopes it may request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientResource {
    /// The resource's identifier.
    pub resource: String,
    /// The scopes of the resource the client may request.
    pub scopes: Vec<String>,
}
