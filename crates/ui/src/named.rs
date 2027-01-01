//! An account, app or API wherever a page names one: by its current name.

use sourceorigin_common::{AccountRef, ClientId, Nameable, Named, ResourceId, UserId};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// The dashboard's page of each account, app and API.
pub trait Pages: Sync {
    /// The account's page.
    fn account(&self, id: UserId) -> String;
    /// The client's page.
    fn client(&self, id: &ClientId) -> String;
    /// The API's page.
    fn api(&self, id: ResourceId) -> String;
}

/// `to` by its current name, or that it was deleted, linking its page, `href`,
/// when the reader has one.
#[component]
pub(crate) async fn name_link<'a, I: Nameable>(
    /// The account, app or API.
    to: &'a Named<I>,
    #[into]
    #[default]
    /// Its page.
    href: Option<String>,
) -> Result<impl View> {
    let name = to.to_string();
    Ok(view! {
        match &href {
            Some(href) => <a href=(href.as_str())><bdi>(name.as_str())</bdi></a>,
            None => <bdi>(name.as_str())</bdi>,
        }
    })
}

/// Who manages an app or API: its `owner`, linking its page, or `Operators` for
/// one no account owns.
#[component]
pub(crate) async fn managed_by<'a>(
    /// The account that manages it.
    owner: Option<&'a AccountRef>,
    /// The dashboard's pages.
    pages: &'a dyn Pages,
) -> Result<impl View> {
    Ok(view! {
        match owner {
            Some(owner) => name_link(to: owner, href: pages.account(owner.id)),
            None => "Operators",
        }
    })
}
