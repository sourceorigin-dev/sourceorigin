//! An account, app or API wherever a page names one: by its current name.

use sourceorigin_common::{AccountRef, ClientId, Nameable, Named, ResourceId, UserId};
use std::fmt::Display;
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

/// `to` by its current name, or its ID once deleted, linking its page, `href`,
/// when it has one.
#[component]
pub(crate) async fn name_or_id_link<'a, I: Nameable + Display>(
    /// The account, app or API.
    to: &'a Named<I>,
    #[into]
    #[default]
    /// Its page.
    href: Option<String>,
) -> Result<impl View> {
    Ok(view! {
        match (&to.name, href) {
            (Some(_), href) => name_link(to: to, href: href),
            (None, Some(href)) => <a class="mono" href=(href)>(to.id.to_string())</a>,
            (None, None) => <span class="mono">(to.id.to_string())</span>,
        }
    })
}

/// Who manages an app or API: its `owner`, linking its page, or `otherwise`,
/// `Operators` by default, for one no account owns.
#[component]
pub(crate) async fn managed_by<'a>(
    /// The account that manages it.
    owner: Option<&'a AccountRef>,
    #[default("Operators")]
    /// Who does without an owner.
    otherwise: &'static str,
    /// The dashboard's pages.
    pages: &'a dyn Pages,
) -> Result<impl View> {
    Ok(view! {
        match owner {
            Some(owner) => name_link(to: owner, href: pages.account(owner.id)),
            None => (otherwise),
        }
    })
}
