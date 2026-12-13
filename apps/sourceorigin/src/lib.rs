//! SourceOrigin's public site and platform API.

/// Authenticated platform operations and their public contract.
mod api;
/// sourceorigin.dev's pages.
mod pages;
/// The public router.
mod site;

pub use site::Site;
