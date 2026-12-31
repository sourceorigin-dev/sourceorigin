//! An account, app or API wherever a page names one: by its current name.

use sourceorigin_common::{ClientId, Nameable, Named, UserId};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// The dashboard's page of each account and app.
pub trait Pages: Sync {
    /// The account's page.
    fn account(&self, id: UserId) -> String;
    /// The client's page.
    fn client(&self, id: &ClientId) -> String;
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
        <bdi>
            match &href {
                Some(href) => <a href=(href.as_str())>(name.as_str())</a>,
                None => (name.as_str()),
            }
        </bdi>
    })
}
