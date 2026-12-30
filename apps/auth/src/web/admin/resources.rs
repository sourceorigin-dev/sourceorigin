//! The APIs registered as resources: the list, one resource's page, and the
//! changes to it, as the `resource` command makes them: registering and deleting
//! one, renaming it, defining and removing its scopes, and granting and revoking
//! a client's access.

use super::{
    AdminApplication as App, Administered, ReasonForm, ReasonPage, Refusal,
    clients::{self, Client},
};
use crate::{
    AdminError,
    resources::{
        InvalidResourceInput, NewResource as Registered, ResourceEdit, ResourceRegistryError,
    },
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    ClientId, MAX_NAME_CHARS, ResourceId,
    admin::{Delegation, DelegationTerms},
    clients::MAX_SCOPE_DESCRIPTION_CHARS,
    protocol::{
        constants::MAX_IDENTIFIER_BYTES,
        resource::{ResourceIdentifier, ResourceScope},
    },
};
use sourceorigin_ui::{
    AdminResourceRow, Change, Crumb, DelegationViewer, Query, ResourcePage, ShownDelegation, Target,
};
use topcoat::{
    Result,
    context::Cx,
    router::{
        StatusCode, content::Form, href, path_param, query_params, response::Response, route,
    },
    view::{Child, View, view},
};

path_param!(pub resource: ResourceId, error = not_found);

/// The form registering a resource: its identifier and name as typed, which the
/// dashboard checks, so a malformed one is explained beside the form.
#[derive(Clone, Deserialize)]
struct NewResource {
    /// The identifier, an absolute https URI.
    identifier: String,
    /// The name consent screens show.
    display_name: String,
}

/// The form renaming a resource.
#[derive(Clone, Deserialize)]
struct Rename {
    /// The new name.
    display_name: String,
}

/// The form defining a scope of a resource.
#[derive(Clone, Deserialize)]
struct Scope {
    /// The scope, as clients request it.
    name: String,
    /// What it lets a client do, as the consent screen says it.
    description: String,
}

/// The form granting a client access to a resource.
#[derive(Clone, Deserialize)]
struct Grant {
    /// The client's ID.
    client: String,
    /// The scopes it may request, separated by spaces.
    #[serde(default)]
    scopes: String,
}

/// The query of [`remove_scope`]: the scope to remove.
#[query_params(error = bad_request)]
#[derive(Serialize)]
struct ScopeQuery {
    /// The scope, as defined.
    scope: String,
}

impl Query for ScopeQuery {}

/// The query of [`mark_sensitive`] and [`clear_sensitivity`]: the scope whose
/// sensitivity changes.
#[query_params(error = bad_request)]
struct SensitivityQuery {
    /// The scope, as defined.
    scope: ResourceScope,
}

/// The query of [`revoke`]: the client whose access ends.
#[query_params(error = bad_request)]
#[derive(Serialize)]
struct ClientQuery {
    /// The client.
    client: ClientId,
}

impl Query for ClientQuery {}

/// The query of [`revoke_delegation`]: the delegation to remove.
#[query_params(error = bad_request)]
#[derive(Serialize)]
struct DelegationQuery {
    /// The delegation, as the resource's page lists it.
    #[serde(flatten)]
    mapping: Delegation,
}

impl Query for DelegationQuery {}

/// The query of [`accept_delegation`] and [`decline_delegation`]: the delegation
/// another API offers.
#[query_params(error = bad_request)]
#[derive(Serialize)]
struct OfferQuery {
    /// The API offering it.
    target: ResourceId,
    /// The scope the resource's tokens must carry.
    from_scope: ResourceScope,
    /// The scope offered there.
    to_scope: ResourceScope,
}

impl Query for OfferQuery {}

/// `/resources`: every resource, each linking its page.
#[route(GET "/resources")]
pub(super) async fn list(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let resources = App::of(cx).service.list_resources(&admin.operator).await?;
    let rows: Vec<_> = resources
        .iter()
        .map(|resource| AdminResourceRow {
            resource,
            href: href!(detail, Resource(resource.id)).resolve(cx),
        })
        .collect();
    let (rows, new) = (&rows, &href!(create).resolve(cx));
    let page = view! { cx => sourceorigin_ui::resource_list(rows: rows, new: new) };
    App::render(cx, StatusCode::OK, "Resources", page).await
}

/// `/resources/new`: registers a resource operators manage.
#[route([GET, POST] "/resources/new")]
pub(super) async fn create(
    cx: &Cx,
    form: Option<Form<Administered<NewResource>>>,
) -> Result<Response> {
    let admin = App::confirmed(cx).await?;
    let service = &App::of(cx).service;
    let back = href!(list).resolve(cx);
    let refused = App::submit_reason(cx, form, back.clone(), async |new: NewResource, reason| {
        let new = Registered::typed(&new.identifier, &new.display_name)?;
        service
            .create_resource(&admin.operator, &new.identifier, &new.name, reason)
            .await
            .map(drop)
            .map_err(Refusal::from)
    })
    .await?;
    let (identifier, name, reason) = refused.as_ref().map_or(("", "", ""), |refused| {
        let new = &refused.form.change;
        (
            new.identifier.as_str(),
            new.display_name.as_str(),
            refused.reason(),
        )
    });
    let refusal = refused.as_deref();
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::RegisterResource,
            back: back.as_str(),
            refusal: refusal,
            reason: reason,
            <label>
                "Identifier"
                <input name="identifier" type="url" required="" maxlength=(ResourceIdentifier::MAX_BYTES.to_string()) autocomplete="off" placeholder="https://notes.example/api" value=(identifier) autofocus="">
            </label>
            <label>
                "Name"
                <input name="display_name" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" value=(name)>
            </label>
        )
    };
    App::render(cx, StatusCode::OK, Change::RegisterResource.title(), page).await
}

/// `/resources/{resource}`: one resource, with its scopes, the clients it admits
/// and the changes to each.
#[route(GET "/resources/{resource}")]
pub(super) async fn detail(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let id = *path_param::<Resource>(cx)?;
    let found = App::of(cx)
        .service
        .resource_detail(&admin.operator, id)
        .await?;
    let action = App::actions(admin);
    let scopes = found
        .scopes
        .iter()
        .map(|scope| {
            let query = ScopeQuery {
                scope: scope.name.clone(),
            };
            let sensitivity = if scope.sensitive {
                href!(clear_sensitivity, Resource(id)).resolve(cx)
            } else {
                href!(mark_sensitive, Resource(id)).resolve(cx)
            };
            let remove = href!(remove_scope, Resource(id)).resolve(cx);
            Ok((
                scope,
                action(query.on(&sensitivity)?),
                action(query.on(&remove)?),
            ))
        })
        .collect::<Result<_>>()?;
    let access = found
        .access
        .iter()
        .map(|access| {
            let query = ClientQuery {
                client: access.client_id.clone(),
            };
            let page = href!(revoke, Resource(id)).resolve(cx);
            let client = href!(clients::detail, Client(access.client_id.clone())).resolve(cx);
            Ok((access, client, action(query.on(&page)?)))
        })
        .collect::<Result<_>>()?;
    let delegations = found
        .delegations
        .iter()
        .map(|incoming| {
            let query = DelegationQuery {
                mapping: incoming.mapping.clone(),
            };
            let page = href!(revoke_delegation, Resource(id)).resolve(cx);
            let shown = ShownDelegation::granted(
                &found,
                incoming,
                App::delegation_viewer(cx, &incoming.terms),
            );
            Ok((shown, action(query.on(&page)?)))
        })
        .collect::<Result<_>>()?;
    let offers = found
        .outgoing
        .iter()
        .map(|outgoing| {
            let query = OfferQuery {
                target: outgoing.target_id,
                from_scope: outgoing.offer.from_scope.clone(),
                to_scope: outgoing.offer.to_scope.clone(),
            };
            let accept = (!outgoing.accepted)
                .then(|| query.on(&href!(accept_delegation, Resource(id)).resolve(cx)))
                .transpose()?
                .map(&action);
            let decline = href!(decline_delegation, Resource(id)).resolve(cx);
            let shown = ShownDelegation::offered(
                &found,
                outgoing,
                App::delegation_viewer(cx, &outgoing.terms),
            );
            Ok((shown, accept, action(query.on(&decline)?)))
        })
        .collect::<Result<_>>()?;
    let shown = ResourcePage {
        detail: &found,
        owner: (found.resource.owner_id).map(|owner| App::account(cx, owner)),
        rename: href!(rename, Resource(id)).resolve(cx),
        define: href!(define_scope, Resource(id)).resolve(cx),
        grant: href!(grant, Resource(id)).resolve(cx),
        bind: href!(bind, Resource(id)).resolve(cx),
        delegate: href!(delegate, Resource(id)).resolve(cx),
        delete: href!(delete, Resource(id)).resolve(cx),
        scopes,
        delegations,
        offers,
        access,
    };
    let page = view! { cx => sourceorigin_ui::resource_page(page: &shown) };
    let title = Crumb::Name(&found.resource.display_name);
    Box::pin(App::render(cx, StatusCode::OK, title, page)).await
}

/// `/resources/{resource}/rename`: gives the resource another name.
#[route([GET, POST] "/resources/{resource}/rename")]
pub(super) async fn rename(cx: &Cx, form: Option<Form<Administered<Rename>>>) -> Result<Response> {
    let (back, refused) = App::edit_resource(cx, form, |rename: Rename| {
        ResourceEdit::rename(&rename.display_name)
    })
    .await?;
    let (name, reason) = refused.as_ref().map_or(("", ""), |refused| {
        (refused.form.change.display_name.as_str(), refused.reason())
    });
    let (refusal, target) = (refused.as_deref(), App::target(cx).await);
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::RenameResource,
            target: target,
            back: back.as_str(),
            refusal: refusal,
            reason: reason,
            <label>
                "Name"
                <input name="display_name" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" value=(name) autofocus="">
            </label>
        )
    };
    App::render(cx, StatusCode::OK, Change::RenameResource.title(), page).await
}

/// `/resources/{resource}/scopes/define`: defines a scope of the resource, or
/// describes it anew.
#[route([GET, POST] "/resources/{resource}/scopes/define")]
pub(super) async fn define_scope(
    cx: &Cx,
    form: Option<Form<Administered<Scope>>>,
) -> Result<Response> {
    let (back, refused) = App::edit_resource(cx, form, |scope: Scope| {
        ResourceEdit::put_scope(&scope.name, &scope.description)
    })
    .await?;
    let (name, description, reason) = refused.as_ref().map_or(("", "", ""), |refused| {
        let scope = &refused.form.change;
        (
            scope.name.as_str(),
            scope.description.as_str(),
            refused.reason(),
        )
    });
    let (refusal, target) = (refused.as_deref(), App::target(cx).await);
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::DefineScope,
            target: target,
            back: back.as_str(),
            refusal: refusal,
            reason: reason,
            <label>
                "Scope"
                <input name="name" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" placeholder="notes:read" value=(name) autofocus="">
            </label>
            <label>
                "Description"
                <input name="description" required="" maxlength=(MAX_SCOPE_DESCRIPTION_CHARS.to_string()) autocomplete="off" placeholder="Read your notes" value=(description)>
            </label>
        )
    };
    App::render(cx, StatusCode::OK, Change::DefineScope.title(), page).await
}

/// `/resources/{resource}/scopes/remove?scope=…`: removes a scope from the
/// resource, and from what every client may request of it.
#[route([GET, POST] "/resources/{resource}/scopes/remove")]
pub(super) async fn remove_scope(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    let scope = query_params::<ScopeQuery>(cx)?.scope.clone();
    let edit = ResourceEdit::RemoveScope(scope.clone());
    App::resource_reason_change(cx, form, Change::RemoveScope, Some(&scope), edit, ()).await
}

/// `/resources/{resource}/access/grant`: lets a client ask for the resource's
/// tokens, with the scopes typed.
#[route([GET, POST] "/resources/{resource}/access/grant")]
pub(super) async fn grant(cx: &Cx, form: Option<Form<Administered<Grant>>>) -> Result<Response> {
    let (back, refused) = App::edit_resource(cx, form, |grant: Grant| {
        ResourceEdit::grant(&grant.client, &grant.scopes)
    })
    .await?;
    let (client, scopes, reason) = refused.as_ref().map_or(("", "", ""), |refused| {
        let grant = &refused.form.change;
        (
            grant.client.as_str(),
            grant.scopes.as_str(),
            refused.reason(),
        )
    });
    let (refusal, target) = (refused.as_deref(), App::target(cx).await);
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::GrantAccess,
            target: target,
            back: back.as_str(),
            refusal: refusal,
            reason: reason,
            <label>
                "Client ID"
                <input name="client" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" value=(client) autofocus="">
            </label>
            <label>
                "Scopes"
                <input name="scopes" autocomplete="off" placeholder="notes:read notes:write" value=(scopes) aria-describedby="scopes-help">
            </label>
            <small class="field-help" id="scopes-help">
                "The resource's scopes the client may request, separated by spaces. None: its tokens for the resource carry only Origin Auth's own scopes."
            </small>
        )
    };
    App::render(cx, StatusCode::OK, Change::GrantAccess.title(), page).await
}

/// `/resources/{resource}/access/revoke?client=…`: ends a client's access to the
/// resource, with its refresh tokens for it.
#[route([GET, POST] "/resources/{resource}/access/revoke")]
pub(super) async fn revoke(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    let client = query_params::<ClientQuery>(cx)?.client.clone();
    let edit = ResourceEdit::Revoke(client.clone());
    App::resource_reason_change(
        cx,
        form,
        Change::RevokeAccess,
        Some(client.as_str()),
        edit,
        (),
    )
    .await
}

/// `/resources/{resource}/delete`: deletes the resource for good.
#[route([GET, POST] "/resources/{resource}/delete")]
pub(super) async fn delete(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    App::resource_reason_change(
        cx,
        form,
        Change::DeleteResource,
        None,
        ResourceEdit::Delete,
        (),
    )
    .await
}

impl From<InvalidResourceInput> for Refusal {
    /// The form says what its field takes.
    fn from(error: InvalidResourceInput) -> Self {
        Self::Form(error.into())
    }
}

impl App {
    /// Makes the edit `read` finds in a posted `form` to the resource the path
    /// names, once the dashboard is confirmed, then goes back to the resource's
    /// page. Returns that page, where Cancel leads too, and the form as refused,
    /// if it was, for the change's page to show again.
    async fn edit_resource<I: Clone>(
        cx: &Cx,
        form: Option<Form<Administered<I>>>,
        read: impl FnOnce(I) -> std::result::Result<ResourceEdit, InvalidResourceInput>,
    ) -> Result<(String, Option<super::Refused<Administered<I>>>)> {
        let admin = Self::confirmed(cx).await?;
        let service = &Self::of(cx).service;
        let id = *path_param::<Resource>(cx)?;
        let back = href!(detail, Resource(id)).resolve(cx);
        let refused = Self::submit_reason(cx, form, back.clone(), async |input: I, reason| {
            let edit = read(input)?;
            service
                .edit_resource(&admin.operator, id, edit, reason)
                .await
                .map_err(Refusal::from)
        })
        .await?;
        Ok((back, refused))
    }

    /// The page of `change`, which asks only why, making `edit` to the resource
    /// the path names: removing the scope or revoking the client `subject` names,
    /// then back to the resource's page, or deleting the resource, then back to
    /// the list. The page shows `child` above the reason.
    async fn resource_reason_change(
        cx: &Cx,
        form: Option<Form<ReasonForm>>,
        change: Change,
        subject: Option<&str>,
        edit: ResourceEdit,
        child: impl View,
    ) -> Result<Response> {
        let admin = Self::confirmed(cx).await?;
        let service = &Self::of(cx).service;
        let id = *path_param::<Resource>(cx)?;
        let back = href!(detail, Resource(id)).resolve(cx);
        let done = match edit {
            ResourceEdit::Delete => href!(list).resolve(cx),
            ResourceEdit::Rename(_)
            | ResourceEdit::PutScope(..)
            | ResourceEdit::RemoveScope(_)
            | ResourceEdit::Grant(..)
            | ResourceEdit::Delegate { .. }
            | ResourceEdit::Answer { .. }
            | ResourceEdit::Sensitivity(..)
            | ResourceEdit::Bind(_)
            | ResourceEdit::Revoke(_) => back.clone(),
        };
        let resource = id.to_string();
        let page = ReasonPage {
            target: subject.map(|name| Target {
                name,
                id: Some(&resource),
            }),
            ..ReasonPage::new(change, &back)
        };
        let refused = Self::submit_reason(cx, form, done, async |(), reason| {
            service
                .edit_resource(&admin.operator, id, edit, reason)
                .await
        })
        .await?;
        Self::reason_page(cx, page, refused, child).await
    }

    /// How an administrator sees a delegation of `terms`: with the page of the
    /// account managing the other API, unless operators do.
    fn delegation_viewer(cx: &Cx, terms: &DelegationTerms) -> DelegationViewer {
        DelegationViewer::Administrator(terms.owner_id.map(|owner| Self::account(cx, owner)))
    }

    /// The page of `change`, which accepts the delegation the query names, or, if
    /// not `accept`, declines it. One no longer offered is not found.
    async fn answer_change(
        cx: &Cx,
        form: Option<Form<ReasonForm>>,
        change: Change,
        accept: bool,
    ) -> Result<Response> {
        let query = query_params::<OfferQuery>(cx)?;
        let admin = Self::admin(cx).await?;
        let id = *path_param::<Resource>(cx)?;
        let service = &Self::of(cx).service;
        let found = service.resource_detail(&admin.operator, id).await?;
        let offered = found
            .offered(query.target, (&query.from_scope, &query.to_scope))
            .ok_or(AdminError::from(ResourceRegistryError::UnknownDelegation))?;
        let shown =
            &ShownDelegation::offered(&found, offered, Self::delegation_viewer(cx, &offered.terms));
        let about = Child::new(view! { cx => sourceorigin_ui::delegation(shown: shown) });
        let edit = ResourceEdit::Answer {
            target: query.target,
            from_scope: query.from_scope.clone(),
            to_scope: query.to_scope.clone(),
            accept,
        };
        Self::resource_reason_change(cx, form, change, None, edit, about).await
    }

    /// The page of `change`, which marks the scope the query names `sensitive`, or
    /// clears the mark.
    async fn sensitivity_change(
        cx: &Cx,
        form: Option<Form<ReasonForm>>,
        change: Change,
        sensitive: bool,
    ) -> Result<Response> {
        let scope = &query_params::<SensitivityQuery>(cx)?.scope;
        let edit = ResourceEdit::Sensitivity(scope.clone(), sensitive);
        Self::resource_reason_change(cx, form, change, Some(scope.as_str()), edit, ()).await
    }
}

/// The API's client ID, empty to unbind.
#[derive(Clone, Deserialize)]
struct Binding {
    /// The client the owner manages.
    client: String,
}

/// Changes which client represents this API.
#[route([GET, POST] "/resources/{resource}/bind")]
pub(super) async fn bind(cx: &Cx, form: Option<Form<Administered<Binding>>>) -> Result<Response> {
    let (back, refused) = App::edit_resource(cx, form, |binding: Binding| {
        ResourceEdit::bind(&binding.client)
    })
    .await?;
    let (client, reason) = refused.as_ref().map_or(("", ""), |refused| {
        (refused.form.change.client.as_str(), refused.reason())
    });
    let (refusal, target) = (refused.as_deref(), App::target(cx).await);
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::BindResource, target: target, back: back.as_str(), refusal: refusal, reason: reason,
            <label>"API client ID"
                <input name="client" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) autocomplete="off" value=(client) autofocus="">
            </label>
        )
    };
    App::render(cx, StatusCode::OK, Change::BindResource.title(), page).await
}

/// The form adding a delegation to the API on the page.
#[derive(Clone, Deserialize, Default)]
struct NewDelegation {
    /// The source API's identifier.
    source: String,
    /// The required scope on the incoming token.
    from_scope: String,
    /// The scope issued for this API.
    to_scope: String,
}

/// `/resources/{resource}/delegations/add`: adds an incoming delegation.
#[route([GET, POST] "/resources/{resource}/delegations/add")]
pub(super) async fn delegate(
    cx: &Cx,
    form: Option<Form<Administered<NewDelegation>>>,
) -> Result<Response> {
    let (back, refused) = App::edit_resource(cx, form, |d: NewDelegation| {
        ResourceEdit::delegate(&d.source, &d.from_scope, &d.to_scope, false)
    })
    .await?;
    let empty = NewDelegation::default();
    let (d, reason) = refused.as_ref().map_or((&empty, ""), |refused| {
        (&refused.form.change, refused.reason())
    });
    let (refusal, target) = (refused.as_deref(), App::target(cx).await);
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::AddDelegation, target: target, back: back.as_str(), refusal: refusal, reason: reason,
            <label>"Source API identifier"
                <input name="source" type="url" required="" maxlength=(ResourceIdentifier::MAX_BYTES.to_string()) value=(d.source.as_str()) autofocus="">
            </label>
            <label>"Required source scope"
                <input name="from_scope" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) value=(d.from_scope.as_str())>
            </label>
            <label>"Scope to grant here"
                <input name="to_scope" required="" maxlength=(MAX_IDENTIFIER_BYTES.to_string()) value=(d.to_scope.as_str())>
            </label>
        )
    };
    App::render(cx, StatusCode::OK, Change::AddDelegation.title(), page).await
}

/// `/resources/{resource}/delegations/revoke?source=…&from_scope=…&to_scope=…`:
/// removes one incoming delegation. One the resource no longer gives is not
/// found.
#[route([GET, POST] "/resources/{resource}/delegations/revoke")]
pub(super) async fn revoke_delegation(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    let mapping = query_params::<DelegationQuery>(cx)?.mapping.clone();
    let admin = App::admin(cx).await?;
    let id = *path_param::<Resource>(cx)?;
    let service = &App::of(cx).service;
    let found = service.resource_detail(&admin.operator, id).await?;
    let granted = found
        .granted(&mapping)
        .ok_or(AdminError::from(ResourceRegistryError::UnknownDelegation))?;
    let shown =
        &ShownDelegation::granted(&found, granted, App::delegation_viewer(cx, &granted.terms));
    let about = Child::new(view! { cx => sourceorigin_ui::delegation(shown: shown) });
    let edit = ResourceEdit::Delegate {
        mapping,
        revoke: true,
    };
    App::resource_reason_change(cx, form, Change::RevokeDelegation, None, edit, about).await
}

/// `/resources/{resource}/offers/accept?target=…&from_scope=…&to_scope=…`: accepts
/// a delegation another API offers this one.
#[route([GET, POST] "/resources/{resource}/offers/accept")]
pub(super) async fn accept_delegation(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    App::answer_change(cx, form, Change::AcceptDelegation, true).await
}

/// `/resources/{resource}/offers/decline?target=…&from_scope=…&to_scope=…`: removes
/// a delegation another API offers this one, accepted or not.
#[route([GET, POST] "/resources/{resource}/offers/decline")]
pub(super) async fn decline_delegation(
    cx: &Cx,
    form: Option<Form<ReasonForm>>,
) -> Result<Response> {
    App::answer_change(cx, form, Change::DeclineDelegation, false).await
}

/// `/resources/{resource}/scopes/mark-sensitive?scope=…`: excludes the scope from
/// token exchange.
#[route([GET, POST] "/resources/{resource}/scopes/mark-sensitive")]
pub(super) async fn mark_sensitive(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    App::sensitivity_change(cx, form, Change::MarkSensitive, true).await
}

/// `/resources/{resource}/scopes/clear-sensitivity?scope=…`: lets token exchange
/// grant the scope again.
#[route([GET, POST] "/resources/{resource}/scopes/clear-sensitivity")]
pub(super) async fn clear_sensitivity(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    App::sensitivity_change(cx, form, Change::ClearSensitivity, false).await
}
