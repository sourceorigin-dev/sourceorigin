//! A delegation between two APIs, as either API's page and the dashboard's pages
//! changing it show it: who manages the other API, and what it lets that API or
//! this one do.

use sourceorigin_common::{
    admin::{DelegationTerms, IncomingDelegation, OutgoingDelegation, ResourceDetail},
    protocol::resource::{ResourceIdentifier, ResourceScope},
};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// Who looks at an API's delegations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DelegationViewer {
    /// The API's owner, on the developer console.
    Owner,
    /// An administrator, with the page of the account managing the other API,
    /// unless operators do.
    Administrator(Option<String>),
}

/// A delegation, as the page of one of its two APIs shows it.
#[derive(Clone, Debug)]
pub struct ShownDelegation<'a> {
    /// The other API's name.
    name: &'a str,
    /// The other API's identifier.
    identifier: &'a ResourceIdentifier,
    /// Who manages the other API: `you`, a handle, or words for one without.
    manager: String,
    /// The page of the account managing the other API, if the viewer has one.
    account: Option<String>,
    /// The name of the API whose tokens are exchanged, with its scope.
    source: (&'a str, &'a ResourceScope),
    /// The name of the API the new tokens are for, with its scope.
    target: (&'a str, &'a ResourceScope),
    /// What the scopes mean.
    terms: &'a DelegationTerms,
    /// Whose answer it waits for, until it is accepted.
    waiting: Option<String>,
}

impl<'a> ShownDelegation<'a> {
    /// The delegation `incoming`, which the API of `detail` gives another one, as
    /// `viewer` sees it.
    #[must_use]
    pub fn granted(
        detail: &'a ResourceDetail,
        incoming: &'a IncomingDelegation,
        viewer: DelegationViewer,
    ) -> Self {
        let mapping = &incoming.mapping;
        let manager = viewer.manager(detail, &incoming.terms);
        Self {
            name: &incoming.source_name,
            identifier: &mapping.source,
            waiting: (!incoming.accepted).then(|| format!("Waiting for {manager} to accept")),
            manager,
            account: viewer.account(),
            source: (&incoming.source_name, &mapping.from_scope),
            target: (&detail.resource.display_name, &mapping.to_scope),
            terms: &incoming.terms,
        }
    }

    /// The delegation `outgoing`, which another API offers the API of `detail`, as
    /// `viewer` sees it.
    #[must_use]
    pub fn offered(
        detail: &'a ResourceDetail,
        outgoing: &'a OutgoingDelegation,
        viewer: DelegationViewer,
    ) -> Self {
        let offer = &outgoing.offer;
        let answer = match viewer {
            DelegationViewer::Owner => "Waiting for your answer",
            DelegationViewer::Administrator(_) => "Waiting for an answer",
        };
        Self {
            name: &outgoing.target_name,
            identifier: &offer.target,
            waiting: (!outgoing.accepted).then(|| answer.to_owned()),
            manager: viewer.manager(detail, &outgoing.terms),
            account: viewer.account(),
            source: (&detail.resource.display_name, &offer.from_scope),
            target: (&outgoing.target_name, &offer.to_scope),
            terms: &outgoing.terms,
        }
    }

    /// The delegation as one line, unlike any other on its page:
    /// `<identifier> · <from scope> allows <to scope>`.
    pub(crate) fn summary(&self) -> String {
        let Self {
            identifier,
            source: (_, from),
            target: (_, to),
            ..
        } = self;
        format!("{identifier} · {from} allows {to}")
    }
}

impl DelegationViewer {
    /// Who manages the other API of a delegation of the API of `detail`, by its
    /// `terms`.
    fn manager(&self, detail: &ResourceDetail, terms: &DelegationTerms) -> String {
        match (terms.owner_id, &terms.owner_handle) {
            (None, _) => "operators".to_owned(),
            (owner, _) if *self == Self::Owner && owner == detail.resource.owner_id => {
                "you".to_owned()
            }
            (Some(_), Some(handle)) => format!("@{handle}"),
            (Some(_), None) => "an account".to_owned(),
        }
    }

    /// The page of the account managing the other API, if the viewer has one.
    fn account(self) -> Option<String> {
        match self {
            Self::Owner => None,
            Self::Administrator(account) => account,
        }
    }
}

/// The delegation `shown`: the other API, who manages it, what an app must be
/// allowed at the first API and what that API can then do at the second, and
/// whose answer it waits for, if it does.
#[component]
pub async fn delegation<'a>(
    /// The delegation.
    shown: &'a ShownDelegation<'a>,
) -> Result<impl View> {
    let ((source, from), (target, to)) = (shown.source, shown.target);
    Ok(view! {
        <div class="text delegation">
            <p>
                <strong><bdi>(shown.name)</bdi></strong>
                <span class="muted">" managed by "</span>
                <strong>
                    match &shown.account {
                        Some(account) => <a href=(account.as_str())>(shown.manager.as_str())</a>,
                        None => (shown.manager.as_str()),
                    }
                </strong>
            </p>
            <small class="mono">(shown.identifier.as_str())</small>
            <dl>
                <dt>"When someone lets an app do this with " <bdi>(source)</bdi> ":"</dt>
                <dd><bdi>(shown.terms.from_description.as_str())</bdi> " " <code>(from.as_str())</code></dd>
                <dt><bdi>(source)</bdi> " can also do this for them with " <bdi>(target)</bdi> ":"</dt>
                <dd>
                    <bdi>(shown.terms.to_description.as_str())</bdi> " " <code>(to.as_str())</code>
                    if shown.terms.sensitive { <small>"Sensitive · excluded from token exchange"</small> }
                </dd>
            </dl>
            if let Some(waiting) = &shown.waiting {
                <span class="badge warning">(waiting.as_str())</span>
            }
        </div>
    })
}

#[cfg(test)]
mod tests;
