//! The developer console's resources: the APIs an account registered, which
//! access tokens are issued for, with the scopes each defines and the clients
//! each admits.

use crate::{
    delegations::{DelegationViewer, ShownDelegation, delegation},
    form::{Checkbox, Precision, Query, change_form, time},
    icons::Icon,
    layout::{dialog, dialog_button, info, page_head},
    named::name_link,
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    ClientRef, MAX_NAME_CHARS, ResourceId,
    admin::{Resource, ResourceDetail, ScopeDefinition},
    clients::MAX_SCOPE_DESCRIPTION_CHARS,
    protocol::{constants::MAX_IDENTIFIER_BYTES, resource::ResourceIdentifier},
};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// The change the resources page posts, named by its `action` field: registering
/// one, with what its form's inputs hold.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ResourcesChange {
    /// Registers a resource.
    Register {
        /// Its identifier, an absolute https URI, as typed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        identifier: String,
        /// The name consent screens show, as typed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        display_name: String,
    },
}

/// A change a resource's page posts, named by its `action` field. What the user
/// types is left empty in the change a form sends, whose inputs hold it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ResourceChange {
    /// Gives it another name.
    Rename {
        /// The new name, as typed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        display_name: String,
    },
    /// Defines a scope, or describes it anew.
    DefineScope {
        /// The scope, as clients request it.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        /// What it lets a client do, as the consent screen says it.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        description: String,
    },
    /// Removes a scope.
    RemoveScope {
        /// The scope, as defined.
        name: String,
    },
    /// Lets a client ask for its tokens.
    Grant {
        /// The client's ID, as typed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        client: String,
        /// The scopes it may request, separated by spaces, as typed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        scopes: String,
    },
    /// Ends a client's access to it.
    Revoke {
        /// The client's ID.
        client: String,
    },
    /// Sets or clears the client that represents this API.
    Bind {
        /// The API client, blank to clear it.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        client: String,
    },
    /// Changes whether exchange must exclude a scope.
    Sensitivity {
        /// The scope to change.
        name: String,
        /// Whether it is sensitive.
        #[serde(default, skip_serializing_if = "Checkbox::is_off")]
        sensitive: Checkbox,
    },
    /// Adds or removes an incoming delegation.
    Delegate {
        /// The other API's identifier.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        source: String,
        /// Required scope on its token.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        from_scope: String,
        /// The scope delegated here.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        to_scope: String,
        /// Whether to remove the mapping.
        #[serde(default, skip_serializing_if = "Checkbox::is_off")]
        revoke: Checkbox,
    },
    /// Accepts or declines, as the source API, a delegation another API offers.
    Answer {
        /// The API offering it.
        target: ResourceId,
        /// Required scope on this API's token.
        from_scope: String,
        /// The scope offered there.
        to_scope: String,
        /// Whether to accept it; declining removes it.
        #[serde(default, skip_serializing_if = "Checkbox::is_off")]
        accept: Checkbox,
    },
    /// Deletes it for good.
    Delete {},
}

/// A change of the developer console's resources whose dialog shows open again,
/// holding what was typed into it, because the change was refused. Only a
/// refusal opens one: a link never does.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(bound = "")]
pub struct Reopened<C> {
    /// The refused change.
    #[serde(skip)]
    pub change: Option<C>,
}

impl<C> Default for Reopened<C> {
    fn default() -> Self {
        Self { change: None }
    }
}

impl<C> Query for Reopened<C> {}

impl ResourceChange {
    /// Whether a refusal opens the change's dialog again.
    #[must_use]
    pub const fn in_dialog(&self) -> bool {
        matches!(
            self,
            Self::Bind { .. }
                | Self::Delegate {
                    revoke: Checkbox(false),
                    ..
                }
                | Self::Rename { .. }
                | Self::DefineScope { .. }
                | Self::Grant { .. }
        )
    }
}

/// The element ID of the dialog registering an API.
const REGISTER_DIALOG: &str = "dialog-register-api";
/// The element ID of the dialog renaming an API.
const RENAME_DIALOG: &str = "dialog-rename-api";
/// The element ID of the dialog defining a scope.
const DEFINE_DIALOG: &str = "dialog-define-scope";
/// The element ID of the dialog granting an app access.
const GRANT_DIALOG: &str = "dialog-grant-access";

/// The inputs defining a scope of an API, holding what was typed.
#[component]
pub async fn scope_fields<'a>(
    /// The scope typed.
    #[into]
    name: Option<&'a str>,
    /// The description typed.
    #[into]
    description: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        <label>
            "Scope"
            <input name="name" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" placeholder="notes:read" value=(name) autofocus="">
        </label>
        <label>
            "Description"
            <input name="description" required="" maxlength=(MAX_SCOPE_DESCRIPTION_CHARS.to_string()) autocomplete="off" placeholder="Read your notes" value=(description)>
        </label>
    })
}

/// The inputs of a delegation an API gives another one, holding what was typed.
#[component]
pub async fn delegation_fields<'a>(
    /// The other API's identifier, as typed.
    #[into]
    source: Option<&'a str>,
    /// The scope typed that the other API's token must carry.
    #[into]
    from_scope: Option<&'a str>,
    /// The scope typed that it may get at this API.
    #[into]
    to_scope: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        <label>"Source API identifier"
            <input name="source" type="url" required="" maxlength=(ResourceIdentifier::MAX_BYTES.to_string()) value=(source) autofocus="">
        </label>
        <label>"Required source scope"
            <input name="from_scope" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) value=(from_scope)>
        </label>
        <label>"Scope to grant here"
            <input name="to_scope" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) value=(to_scope)>
        </label>
    })
}

/// A scope an API defines, in the row of its page's list that changes it: its
/// name, its description and whether it is sensitive.
#[component]
pub(crate) async fn defined_scope<'a>(
    /// The scope.
    scope: &'a ScopeDefinition,
) -> Result<impl View> {
    Ok(view! {
        <div class="text">
            <strong><code>(scope.name.as_str())</code></strong>
            <small>(scope.description.as_str())</small>
            if scope.sensitive { <small>"Sensitive · excluded from token exchange"</small> }
        </div>
    })
}

/// The account's resources, each with its page in `rows`, and the plus in the
/// card's header opening the dialog registering one, which posts to `page`, and
/// which a `refused` registration opens again, saying the `alert`. Unless
/// `confirmed`, a passkey confirms the registration first.
#[component]
pub async fn owned_resources<'a>(
    /// Where the registration posts.
    page: &'a str,
    /// The resources, each with its page.
    rows: &'a [(&'a Resource, String)],
    /// Whether a passkey confirmed the session recently enough to register.
    confirmed: bool,
    /// The registration just refused, if one was.
    #[default]
    refused: Option<&'a ResourcesChange>,
    /// Why it was refused.
    #[default]
    alert: Option<&'a str>,
) -> Result<impl View> {
    let register = ResourcesChange::Register {
        identifier: String::new(),
        display_name: String::new(),
    };
    let (identifier, name) = match refused {
        Some(ResourcesChange::Register {
            identifier,
            display_name,
        }) => (Some(identifier.as_str()), Some(display_name.as_str())),
        None => (None, None),
    };
    Ok(view! {
        page_head(
            title: "Your APIs",
            tip: Some("APIs you registered as resources: apps you give access get access tokens for them, with the scopes you define."),
        )
        <section class="card" aria-labelledby="resources-heading">
            <header>
                <h2 id="resources-heading">"APIs " <span class="count">(rows.len().to_string())</span></h2>
                dialog_button(id: REGISTER_DIALOG, kind: Icon::Plus, name: "Register an API", class: "tip-end")
            </header>
            <ul class="list">
                for (resource, href) in rows {
                    <li>
                        <div class="text">
                            <a href=(href.as_str())><strong>(resource.display_name.as_str())</strong></a>
                            <small>
                                <code>(resource.identifier.as_str())</code>
                                " · registered " time(at: resource.created_at, precision: Precision::Day)
                            </small>
                        </div>
                    </li>
                }
            </ul>
            if rows.is_empty() {
                <p class="empty">"You have no API yet. Register one to give apps access tokens for it."</p>
            }
        </section>
        dialog(id: REGISTER_DIALOG, title: "Register an API", shown: refused.is_some(), back: page, alert: alert,
            change_form(
                action: page,
                change: register,
                label: "Register API",
                confirm: !confirmed,
                <label>
                    "Identifier"
                    <input name="identifier" type="url" required="" maxlength=(ResourceIdentifier::MAX_BYTES.to_string()) autocomplete="off" placeholder="https://notes.example/api" value=(identifier) aria-describedby="identifier-help" autofocus="">
                </label>
                <small class="field-help" id="identifier-help">
                    "The https address your API checks its tokens' aud claim against, which apps name in the resource parameter. It can’t change later."
                </small>
                <label>
                    "Name"
                    <input name="display_name" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" value=(name) aria-describedby="name-help">
                </label>
                <small class="field-help" id="name-help">"Users see it when an app asks for access to your API."</small>
            )
        )
    })
}

/// One of the account's resources: its identifier and name, the scopes it
/// defines and the apps it admits, each changed from its card: a pencil
/// renames it, a plus adds a scope or an app, and a row's bin removes it. Each
/// change posts to `page`; unless `confirmed`, a passkey confirms it first. The
/// dialog of a `refused` change shows open again, saying the `alert`.
#[component]
pub async fn resource_settings<'a>(
    /// Where the changes post.
    page: &'a str,
    /// The resource, its scopes and the clients it admits.
    detail: &'a ResourceDetail,
    /// The page of its API client, when it has one.
    client_page: Option<&'a str>,
    /// Whether a passkey confirmed the session recently enough to change it.
    confirmed: bool,
    /// The change just refused, if one was.
    #[default]
    refused: Option<&'a ResourceChange>,
    /// Why it was refused.
    #[default]
    alert: Option<&'a str>,
) -> Result<impl View> {
    let resource = &detail.resource;
    let rename = ResourceChange::Rename {
        display_name: String::new(),
    };
    let renamed = match refused {
        Some(ResourceChange::Rename { display_name }) => Some(display_name.as_str()),
        _ => None,
    };
    Ok(view! {
        let scopes = Child::new(view! {
            resource_scopes(page: page, detail: detail, confirmed: confirmed, refused: refused, alert: alert)
        });
        let access = Child::new(view! {
            resource_access(page: page, detail: detail, confirmed: confirmed, refused: refused, alert: alert)
        });
        let delegations = Child::new(view! {
            delegation_settings(page: page, detail: detail, client_page: client_page, confirmed: confirmed, refused: refused, alert: alert)
        });
        let outgoing = Child::new(view! {
            outgoing_delegations(page: page, detail: detail, confirmed: confirmed)
        });
        page_head(
            title: resource.display_name.as_str(),
            tip: Some("An API that access tokens are issued for."),
        )
        <section class="card" aria-labelledby="resource-heading">
            <header>
                <h2 id="resource-heading">"API"</h2>
                dialog_button(id: RENAME_DIALOG, kind: Icon::Pencil, name: "Rename", class: "tip-end")
            </header>
            <div class="body">
                <dl class="facts">
                    <dt>"Identifier"</dt><dd><code>(resource.identifier.as_str())</code></dd>
                    <dt>"Registered"</dt><dd>time(at: resource.created_at, precision: Precision::Day)</dd>
                </dl>
            </div>
        </section>
        dialog(id: RENAME_DIALOG, title: "Rename the API", shown: renamed.is_some(), back: page, alert: alert,
            change_form(
                action: page,
                change: rename,
                label: "Rename",
                confirm: !confirmed,
                <label>
                    "Name"
                    <input name="display_name" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" value=(renamed.unwrap_or(&resource.display_name)) autofocus="">
                </label>
            )
        )
        (scopes)
        (access)
        (delegations)
        (outgoing)
        <section class="card" aria-labelledby="danger-heading">
            <header><h2 id="danger-heading">"Danger zone"</h2></header>
            <ul class="list">
                <li>
                    <div class="text">
                        <strong>"Delete this API"</strong>
                        <small>"No app gets tokens for it any more, and every refresh token and consent for it ends. This cannot be undone."</small>
                    </div>
                    change_form(
                        action: page,
                        change: ResourceChange::Delete {},
                        label: "Delete",
                        class: "danger small",
                        confirm: !confirmed,
                    )
                </li>
            </ul>
        </section>
    })
}

/// The scopes `detail` defines, each with the bin removing it, and the plus
/// opening the dialog defining one, which a `refused` definition opens again,
/// saying the `alert`. They post to `page`.
#[component]
async fn resource_scopes<'a>(
    /// Where the changes post.
    page: &'a str,
    /// The resource and its scopes.
    detail: &'a ResourceDetail,
    /// Whether a passkey confirmed the session recently enough to change it.
    confirmed: bool,
    /// The change just refused, if one was.
    refused: Option<&'a ResourceChange>,
    /// Why it was refused.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let define = ResourceChange::DefineScope {
        name: String::new(),
        description: String::new(),
    };
    let defining = match refused {
        Some(ResourceChange::DefineScope { name, description }) => {
            Some((name.as_str(), description.as_str()))
        }
        _ => None,
    };
    Ok(view! {
        <section class="card" aria-labelledby="scopes-heading">
            <header>
                <h2 id="scopes-heading">"Scopes " <span class="count">(detail.scopes.len().to_string())</span></h2>
                info(text: "What an app can ask to do with your API. The consent screen shows each description to the user.")
                dialog_button(id: DEFINE_DIALOG, kind: Icon::Plus, name: "Define a scope", class: "tip-end")
            </header>
            <ul class="list">
                for scope in &detail.scopes {
                    let named = format!("Remove the scope {}", scope.name);
                    <li>
                        defined_scope(scope: scope)
                        let label = if scope.sensitive { "Clear sensitivity" } else { "Mark sensitive" };
                        change_form(
                            action: page,
                            change: ResourceChange::Sensitivity { name: scope.name.clone(), sensitive: Checkbox(!scope.sensitive) },
                            label: label,
                            aria_label: format!("{label} for {}", scope.name),
                            class: "small",
                            confirm: !confirmed,
                        )
                        change_form(
                            action: page,
                            change: ResourceChange::RemoveScope { name: scope.name.clone() },
                            label: (Icon::Trash, "Remove"),
                            aria_label: named,
                            class: "icon-button danger tip-end",
                            confirm: !confirmed,
                        )
                    </li>
                }
            </ul>
            if detail.scopes.is_empty() {
                <p class="empty">"No scope yet: an app’s tokens for this API carry only Origin Auth’s own scopes."</p>
            }
        </section>
        dialog(id: DEFINE_DIALOG, title: "Define a scope", shown: defining.is_some(), back: page, alert: alert,
            change_form(
                action: page,
                change: define,
                label: "Define scope",
                confirm: !confirmed,
                scope_fields(
                    name: defining.map(|(name, _)| name),
                    description: defining.map(|(_, description)| description),
                )
            )
        )
    })
}

/// The apps `detail` admits, each with the bin revoking its access, and the
/// plus opening the dialog granting one access, which a `refused` grant opens
/// again, saying the `alert`. They post to `page`.
#[component]
async fn resource_access<'a>(
    /// Where the changes post.
    page: &'a str,
    /// The resource and the clients it admits.
    detail: &'a ResourceDetail,
    /// Whether a passkey confirmed the session recently enough to change it.
    confirmed: bool,
    /// The change just refused, if one was.
    refused: Option<&'a ResourceChange>,
    /// Why it was refused.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let grant = ResourceChange::Grant {
        client: String::new(),
        scopes: String::new(),
    };
    let granting = match refused {
        Some(ResourceChange::Grant { client, scopes }) => Some((client.as_str(), scopes.as_str())),
        _ => None,
    };
    Ok(view! {
        <section class="card" aria-labelledby="access-heading">
            <header>
                <h2 id="access-heading">"Apps with access " <span class="count">(detail.access.len().to_string())</span></h2>
                info(text: "These apps can request tokens directly for your API. Users still approve each app, unless Origin Auth trusts it.")
                dialog_button(id: GRANT_DIALOG, kind: Icon::Plus, name: "Give an app access", class: "tip-end")
            </header>
            <ul class="list">
                for access in &detail.access {
                    let named = format!("Revoke the access of {}", access.client.name_and_id());
                    <li>
                        <div class="text">
                            <strong>name_link(to: &access.client)</strong>
                            <small>
                                if let Some(id) = access.client.id_beside_name() { <code>(id.as_str())</code> " · " }
                                if access.scopes.is_empty() {
                                    "no scope of this API"
                                } else {
                                    <code>(access.scopes.join(" "))</code>
                                }
                            </small>
                        </div>
                        change_form(
                            action: page,
                            change: ResourceChange::Revoke { client: access.client.id.to_string() },
                            label: (Icon::Trash, "Revoke access"),
                            aria_label: named,
                            class: "icon-button danger tip-end",
                            confirm: !confirmed,
                        )
                    </li>
                }
            </ul>
            if detail.access.is_empty() {
                <p class="empty">"No app has access yet."</p>
            }
        </section>
        dialog(id: GRANT_DIALOG, title: "Give an app access", shown: granting.is_some(), back: page, alert: alert,
            change_form(
                action: page,
                change: grant,
                label: "Grant access",
                confirm: !confirmed,
                <label>
                    "Client ID"
                    <input name="client" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" value=(granting.map(|(client, _)| client)) aria-describedby="client-help" autofocus="">
                </label>
                <small class="field-help" id="client-help">"The app’s client ID, yours or someone else’s. Granting again replaces the scopes it may request."</small>
                <label>
                    "Scopes"
                    <input name="scopes" autocomplete="off" placeholder="notes:read notes:write" value=(granting.map(|(_, scopes)| scopes)) aria-describedby="scopes-help">
                </label>
                <small class="field-help" id="scopes-help">"The scopes of this API the app may request, separated by spaces."</small>
            )
        )
    })
}

/// Each delegation other APIs offer this API, accepted or not, with a form to
/// accept one that waits and to decline or remove each.
#[component]
async fn outgoing_delegations<'a>(
    /// Where the changes post.
    page: &'a str,
    /// The API being edited.
    detail: &'a ResourceDetail,
    /// Whether a passkey recently confirmed the session.
    confirmed: bool,
) -> Result<impl View> {
    Ok(view! {
        <section class="card" aria-labelledby="outgoing-heading">
            <header>
                <h2 id="outgoing-heading">"Other APIs it may call"</h2>
                info(text: "Owners of other APIs can let this API act for their users. Accept an offer before your API client exchanges tokens there. Offers between your own APIs need no answer.")
            </header>
            <ul class="list">
                for outgoing in &detail.outgoing {
                    let offer = &outgoing.offer;
                    let shown = &ShownDelegation::offered(detail, outgoing, DelegationViewer::Owner);
                    let answer = |accept| ResourceChange::Answer {
                        target: outgoing.target.id, from_scope: offer.from_scope.to_string(),
                        to_scope: offer.to_scope.to_string(), accept: Checkbox(accept),
                    };
                    let mapping = shown.summary();
                    let decline = if outgoing.accepted { "Remove delegation" } else { "Decline delegation" };
                    <li>
                        delegation(shown: shown)
                        if !outgoing.accepted {
                            change_form(
                                action: page, change: answer(true), label: "Accept",
                                aria_label: format!("Accept delegation from {mapping}"),
                                class: "small", confirm: !confirmed,
                            )
                        }
                        change_form(
                            action: page, change: answer(false), label: (Icon::Trash, decline),
                            aria_label: format!("{decline} from {mapping}"),
                            class: "icon-button danger tip-end", confirm: !confirmed,
                        )
                    </li>
                }
            </ul>
            if detail.outgoing.is_empty() { <p class="empty">"No other API has offered this one delegated access."</p> }
        </section>
    })
}

/// The API's own client and each incoming scope mapping.
#[component]
async fn delegation_settings<'a>(
    /// Where the changes post.
    page: &'a str,
    /// The API being edited.
    detail: &'a ResourceDetail,
    /// The page of its API client, when it has one.
    client_page: Option<&'a str>,
    /// Whether a passkey recently confirmed the session.
    confirmed: bool,
    /// A refused edit, with the values typed.
    refused: Option<&'a ResourceChange>,
    /// Why the change was refused.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let bound = detail.resource.client.as_ref();
    let client = bound.map_or("", |client| client.id.as_str());
    let binding = match refused {
        Some(ResourceChange::Bind { client }) => Some(client.as_str()),
        _ => None,
    };
    let mapping = match refused {
        Some(ResourceChange::Delegate {
            source,
            from_scope,
            to_scope,
            revoke: Checkbox(false),
        }) => Some((source.as_str(), from_scope.as_str(), to_scope.as_str())),
        _ => None,
    };
    let add = ResourceChange::Delegate {
        source: String::new(),
        from_scope: String::new(),
        to_scope: String::new(),
        revoke: Checkbox(false),
    };
    Ok(view! {
        <section class="card" aria-labelledby="exchange-heading">
            <header>
                <h2 id="exchange-heading">"Token exchange"</h2>
                info(text: "Your API client can inspect incoming tokens and exchange them at other APIs. Each delegation below lets another API act for users here, once its owner accepts it.")
                dialog_button(id: "bind-api", kind: Icon::Pencil, name: "Set the API client")
                dialog_button(id: "delegate-api", kind: Icon::Plus, name: "Add a delegation", class: "tip-end")
            </header>
            <div class="body">
                <dl class="facts">
                    <dt>"API client"</dt><dd>api_client(client: bound, href: client_page.map(str::to_owned))</dd>
                </dl>
            </div>
            <ul class="list">
                for incoming in &detail.delegations {
                    let item = &incoming.mapping;
                    let shown = &ShownDelegation::granted(detail, incoming, DelegationViewer::Owner);
                    let remove = ResourceChange::Delegate {
                        source: item.source.to_string(), from_scope: item.from_scope.to_string(),
                        to_scope: item.to_scope.to_string(), revoke: Checkbox(true),
                    };
                    <li>
                        delegation(shown: shown)
                        change_form(
                            action: page, change: remove, label: (Icon::Trash, "Revoke delegation"),
                            aria_label: format!("Revoke delegation from {}", shown.summary()),
                            class: "icon-button danger tip-end", confirm: !confirmed,
                        )
                    </li>
                }
            </ul>
            if detail.delegations.is_empty() { <p class="empty">"No incoming delegations."</p> }
        </section>
        dialog(id: "bind-api", title: "Set the API client", shown: binding.is_some(), back: page, alert: alert,
            change_form(
                action: page, change: ResourceChange::Bind { client: String::new() },
                label: "Save API client", confirm: !confirmed,
                <label>"API client ID"
                    <input name="client" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" value=(binding.unwrap_or(client)) autofocus="">
                </label>
                <small class="field-help">"Use one of your apps with a backend. Clear this field to remove the binding."</small>
            )
        )
        dialog(id: "delegate-api", title: "Add a delegation", shown: mapping.is_some(), back: page, alert: alert,
            change_form(
                action: page, change: add, label: "Allow delegation", confirm: !confirmed,
                delegation_fields(
                    source: mapping.map(|m| m.0),
                    from_scope: mapping.map(|m| m.1),
                    to_scope: mapping.map(|m| m.2),
                )
                <small class="field-help">"The source API's owner accepts it on their API's page. Between your own APIs, it counts at once."</small>
            )
        )
    })
}

/// A `client` by name, with its ID and linking its page, `href`, when the reader
/// has one, or `None` for an API that no client authenticates as.
#[component]
pub(crate) async fn api_client<'a>(
    /// The client.
    #[into]
    client: Option<&'a ClientRef>,
    #[default]
    /// Its page.
    href: Option<String>,
) -> Result<impl View> {
    Ok(view! {
        match client {
            Some(client) => {
                name_link(to: client, href: href.clone())
                if let Some(id) = client.id_beside_name() { " " <code>(id.as_str())</code> }
            },
            None => "None",
        }
    })
}
