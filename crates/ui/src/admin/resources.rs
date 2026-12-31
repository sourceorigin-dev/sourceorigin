//! The APIs registered as resources: the list, and one resource's page, with the
//! scopes it defines and the clients it admits.

use super::{Action, Change, confirm, data_table, moment};
use crate::{
    delegations::{ShownDelegation, delegation},
    form::icon_link,
    icons::Icon,
    layout::page_head,
    named::{Pages, managed_by, name_link},
    resources::{api_client, defined_scope},
};
use sourceorigin_common::admin::{Resource, ResourceAccess, ResourceDetail, ScopeDefinition};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// A resource on the dashboard's list.
#[derive(Clone, Debug)]
pub struct AdminResourceRow<'a> {
    /// The resource.
    pub resource: &'a Resource,
    /// Its page.
    pub href: String,
}

/// One resource's page: the resource, and where each change to it is made.
#[derive(Clone, Debug)]
pub struct ResourcePage<'a> {
    /// The resource, its scopes and the clients it admits.
    pub detail: &'a ResourceDetail,
    /// The page renaming it.
    pub rename: String,
    /// The page defining a scope.
    pub define: String,
    /// The page granting a client access.
    pub grant: String,
    /// Where its API client is set.
    pub bind: String,
    /// The page adding a delegation.
    pub delegate: String,
    /// The page deleting it.
    pub delete: String,
    /// Each scope it defines, with the change marking it sensitive, or clearing
    /// that, and the change removing it.
    pub scopes: Vec<(&'a ScopeDefinition, Action, Action)>,
    /// Each delegation it allows, with the change revoking it.
    pub delegations: Vec<(ShownDelegation<'a>, Action)>,
    /// Each delegation another API offers it, with the change accepting it, until
    /// it is, and the change declining it.
    pub offers: Vec<(ShownDelegation<'a>, Option<Action>, Action)>,
    /// Each client it admits, with the change revoking its access.
    pub access: Vec<(&'a ResourceAccess, Action)>,
}

/// The resources, each linking its page, with the page registering one at `new`.
#[component]
pub async fn resource_list<'a>(
    /// The resources.
    rows: &'a [AdminResourceRow<'a>],
    /// The dashboard's pages, which the accounts managing them link.
    pages: &'a dyn Pages,
    /// Where a resource is registered.
    new: &'a str,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Resources",
            tip: Some("APIs that access tokens are issued for, each with its own scopes and the clients it admits."),
            actions: view! {
                <a class="button" href=(new)>"Register a resource"</a>
            },
        )
        <section class="card">
            data_table(
                headings: &["name", "identifier", "managed by", "registered"],
                empty: "No resource is registered.",
                filled: !rows.is_empty(),
                for row in rows {
                    let resource = row.resource;
                    <tr>
                        <td><a href=(row.href.as_str())>(resource.display_name.as_str())</a></td>
                        <td><code>(resource.identifier.as_str())</code></td>
                        <td>managed_by(owner: resource.owner.as_ref(), pages: pages)</td>
                        <td>moment(at: resource.created_at)</td>
                    </tr>
                }
            )
        </section>
    })
}

/// One resource: what it is, the scopes it defines and the clients that may ask
/// for its tokens, each with its change.
#[component]
pub async fn resource_page<'a>(
    /// The resource and its changes.
    page: &'a ResourcePage<'a>,
    /// The dashboard's pages, which the account managing it and the clients link.
    pages: &'a dyn Pages,
) -> Result<impl View> {
    let resource = &page.detail.resource;
    Ok(view! {
        page_head(
            title: resource.display_name.as_str(),
            tip: Some("An API that access tokens are issued for."),
            actions: view! {
                icon_link(href: page.rename.as_str(), kind: Icon::Pencil, name: "Rename")
                icon_link(href: page.delete.as_str(), kind: Icon::Trash, name: "Delete", class: "danger tip-end")
            },
        )
        <section class="card" aria-labelledby="resource-heading">
            <header><h2 id="resource-heading">"Resource"</h2></header>
            <div class="body">
                <dl class="facts">
                    <dt>"Identifier"</dt><dd><code>(resource.identifier.as_str())</code></dd>
                    <dt>"ID"</dt><dd><code>(resource.id.to_string())</code></dd>
                    <dt>"Managed by"</dt>
                    <dd>managed_by(owner: resource.owner.as_ref(), pages: pages)</dd>
                    <dt>"Registered"</dt><dd>moment(at: resource.created_at)</dd>
                    <dt>"Changed"</dt><dd>moment(at: resource.updated_at)</dd>
                </dl>
            </div>
        </section>
        <section class="card" aria-labelledby="scopes-heading">
            <header>
                <h2 id="scopes-heading">"Scopes " <span class="count">(page.scopes.len().to_string())</span></h2>
                icon_link(href: page.define.as_str(), kind: Icon::Plus, name: "Define a scope", class: "tip-end")
            </header>
            if page.scopes.is_empty() {
                <p class="empty">"It defines no scope: a client's tokens for it carry only Origin Auth's own scopes."</p>
            } else {
                <ul class="list">
                    for (scope, sensitivity, remove) in &page.scopes {
                        <li>
                            defined_scope(scope: scope)
                            let marking = if scope.sensitive { Change::ClearSensitivity } else { Change::MarkSensitive };
                            confirm(action: sensitivity, change: marking, subject: scope.name.as_str())
                            confirm(action: remove, change: Change::RemoveScope, glyph: Icon::Trash, subject: scope.name.as_str())
                        </li>
                    }
                </ul>
            }
        </section>
        token_exchange(page: page, pages: pages)
        <section class="card" aria-labelledby="access-heading">
            <header>
                <h2 id="access-heading">"Clients with access " <span class="count">(page.access.len().to_string())</span></h2>
                icon_link(href: page.grant.as_str(), kind: Icon::Plus, name: "Grant a client access", class: "tip-end")
            </header>
            if page.access.is_empty() {
                <p class="empty">"No client may ask for its tokens."</p>
            } else {
                <ul class="list">
                    for (access, revoke) in &page.access {
                        let client = access.client.name_and_id();
                        <li>
                            <div class="text">
                                <strong>name_link(to: &access.client, href: pages.client(&access.client.id))</strong>
                                <small>
                                    if let Some(id) = access.client.id_beside_name() { <code>(id.as_str())</code> " · " }
                                    if access.scopes.is_empty() {
                                        "no scope of its own"
                                    } else {
                                        <code>(access.scopes.join(" "))</code>
                                    }
                                    " · since " moment(at: access.granted_at)
                                </small>
                            </div>
                            confirm(action: revoke, change: Change::RevokeAccess, glyph: Icon::Trash, subject: client.as_str(), about: Child::new(view! {
                                <p><strong>api_client(client: &access.client)</strong></p>
                            }))
                        </li>
                    }
                </ul>
            }
        </section>
    })
}

/// The API client and the scope mappings that permit other APIs to call this one.
#[component]
async fn token_exchange<'a>(
    /// The resource and its changes.
    page: &'a ResourcePage<'a>,
    /// The dashboard's pages, which its API client links.
    pages: &'a dyn Pages,
) -> Result<impl View> {
    let client = page.detail.resource.client.as_ref();
    Ok(view! {
        <section class="card" aria-labelledby="exchange-heading">
            <header>
                <h2 id="exchange-heading">"Token exchange"</h2>
                icon_link(href: page.bind.as_str(), kind: Icon::Pencil, name: "Set the API client")
                icon_link(href: page.delegate.as_str(), kind: Icon::Plus, name: "Add a delegation", class: "tip-end")
            </header>
            <div class="body">
                <dl class="facts">
                    <dt>"API client"</dt>
                    <dd>api_client(client: client, href: client.map(|client| pages.client(&client.id)))</dd>
                </dl>
            </div>
            <ul class="list">
                for (incoming, revoke) in &page.delegations {
                    let subject = incoming.summary();
                    <li>
                        delegation(shown: incoming)
                        confirm(action: revoke, change: Change::RevokeDelegation, glyph: Icon::Trash, subject: subject.as_str(), about: Child::new(view! { delegation(shown: incoming) }))
                    </li>
                }
            </ul>
            if page.delegations.is_empty() { <p class="empty">"No incoming delegations."</p> }
        </section>
        <section class="card" aria-labelledby="outgoing-heading">
            <header><h2 id="outgoing-heading">"Other APIs it may call"</h2></header>
            <ul class="list">
                for (outgoing, accept, decline) in &page.offers {
                    let subject = outgoing.summary();
                    <li>
                        delegation(shown: outgoing)
                        if let Some(accept) = accept {
                            confirm(action: accept, change: Change::AcceptDelegation, subject: subject.as_str(), about: Child::new(view! { delegation(shown: outgoing) }))
                        }
                        confirm(action: decline, change: Change::DeclineDelegation, glyph: Icon::Trash, subject: subject.as_str(), about: Child::new(view! { delegation(shown: outgoing) }))
                    </li>
                }
            </ul>
            if page.offers.is_empty() { <p class="empty">"No API offers it delegated access."</p> }
        </section>
    })
}
