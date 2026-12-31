//! A delegation between two APIs, as either API's page and the dashboard's pages
//! changing it show it: who manages the other API, and what it lets that API or
//! this one do.

use crate::named::{Pages, name_link};
use sourceorigin_common::{
    AccountRef, ApiRef,
    admin::{DelegationTerms, IncomingDelegation, OutgoingDelegation, ResourceDetail},
    protocol::resource::{ResourceIdentifier, ResourceScope},
};
use std::{borrow::Cow, fmt};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// Who looks at an API's delegations.
#[derive(Clone, Copy)]
pub enum DelegationViewer<'a> {
    /// The API's owner, on the developer console.
    Owner,
    /// An administrator, with the dashboard's pages.
    Administrator(&'a dyn Pages),
}

/// Who manages the other API of a delegation.
#[derive(Clone, Copy, Debug)]
enum Manager<'a> {
    /// The viewer.
    You,
    /// Operators, as no account owns the API.
    Operators,
    /// This account.
    Account(&'a AccountRef),
}

impl fmt::Display for Manager<'_> {
    /// It within a sentence: `you`, `operators` or `@alice`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::You => f.write_str("you"),
            Self::Operators => f.write_str("operators"),
            Self::Account(account) => account.fmt(f),
        }
    }
}

/// The answer a delegation waits for.
#[derive(Clone, Debug)]
struct Awaited {
    /// Whose it is, as its badge says.
    from: Cow<'static, str>,
    /// What accepting it is, after "if".
    accepted: Cow<'static, str>,
}

/// A delegation, as the page of one of its two APIs shows it.
#[derive(Clone, Debug)]
pub struct ShownDelegation<'a> {
    /// The other API.
    other: &'a ApiRef,
    /// The other API's page, if the viewer has one.
    page: Option<String>,
    /// The other API's identifier.
    identifier: &'a ResourceIdentifier,
    /// Who manages the other API.
    manager: Manager<'a>,
    /// The page of the account managing the other API, if the viewer has one.
    account: Option<String>,
    /// The name of the API whose tokens are exchanged, with its scope.
    source: (String, &'a ResourceScope),
    /// The name of the API the new tokens are for, with its scope.
    target: (String, &'a ResourceScope),
    /// What the scopes mean.
    terms: &'a DelegationTerms,
    /// The answer it waits for, until it is accepted.
    awaited: Option<Awaited>,
}

impl<'a> ShownDelegation<'a> {
    /// The delegation `incoming`, which the API of `detail` gives another one, as
    /// `viewer` sees it.
    #[must_use]
    pub fn granted(
        detail: &'a ResourceDetail,
        incoming: &'a IncomingDelegation,
        viewer: DelegationViewer<'_>,
    ) -> Self {
        let mapping = &incoming.mapping;
        let manager = viewer.manager(detail, &incoming.terms);
        let (from, accepted) = match manager {
            Manager::You => ("your answer".into(), "you accept".into()),
            Manager::Operators => ("operators to accept".into(), "operators accept".into()),
            Manager::Account(owner) => (
                format!("{owner} to accept").into(),
                format!("{owner} accepts").into(),
            ),
        };
        Self {
            other: &incoming.source,
            page: viewer.api(&incoming.source),
            identifier: &mapping.source,
            manager,
            account: viewer.account(manager),
            source: (incoming.source.to_string(), &mapping.from_scope),
            target: (detail.resource.display_name.clone(), &mapping.to_scope),
            terms: &incoming.terms,
            awaited: (!incoming.accepted).then_some(Awaited { from, accepted }),
        }
    }

    /// The delegation `outgoing`, which another API offers the API of `detail`, as
    /// `viewer` sees it.
    #[must_use]
    pub fn offered(
        detail: &'a ResourceDetail,
        outgoing: &'a OutgoingDelegation,
        viewer: DelegationViewer<'_>,
    ) -> Self {
        let offer = &outgoing.offer;
        let manager = viewer.manager(detail, &outgoing.terms);
        let (from, accepted) = match viewer {
            DelegationViewer::Owner => ("your answer".into(), "you accept".into()),
            DelegationViewer::Administrator(_) => ("an answer".into(), "it is accepted".into()),
        };
        Self {
            other: &outgoing.target,
            page: viewer.api(&outgoing.target),
            identifier: &offer.target,
            manager,
            account: viewer.account(manager),
            source: (detail.resource.display_name.clone(), &offer.from_scope),
            target: (outgoing.target.to_string(), &offer.to_scope),
            terms: &outgoing.terms,
            awaited: (!outgoing.accepted).then_some(Awaited { from, accepted }),
        }
    }

    /// The delegation as one line, which names its buttons, unlike any other on
    /// its page: the other API's identifier and manager, then the scopes, without
    /// the name its owner wrote.
    pub(crate) fn summary(&self) -> String {
        let Self {
            identifier,
            manager,
            source: (_, from),
            target: (_, to),
            ..
        } = self;
        format!("{identifier}, managed by {manager}: {from} to {to}")
    }

    /// What Origin Auth says of the second permission, around the two APIs'
    /// names: whether the first API is allowed it at the second, will be once the
    /// delegation is accepted, or never is, as its scope is sensitive.
    fn allowance(&self) -> (String, &'static str, &'static str) {
        let (condition, verb) = match (&self.awaited, self.terms.sensitive) {
            (Some(awaited), false) => (format!("If {}, ", awaited.accepted), "will be"),
            (Some(awaited), true) => (format!("Even if {}, ", awaited.accepted), "won’t be"),
            (None, false) => (String::new(), "is then"),
            (None, true) => (String::new(), "isn’t"),
        };
        let reason = if self.terms.sensitive {
            ", because this permission is marked sensitive:"
        } else {
            ":"
        };
        (condition, verb, reason)
    }
}

impl DelegationViewer<'_> {
    /// Who manages the other API of a delegation of the API of `detail`, by its
    /// `terms`.
    fn manager<'a>(self, detail: &ResourceDetail, terms: &'a DelegationTerms) -> Manager<'a> {
        match &terms.owner {
            None => Manager::Operators,
            Some(owner)
                if matches!(self, Self::Owner) && Some(owner.id) == detail.resource.owner_id() =>
            {
                Manager::You
            }
            Some(owner) => Manager::Account(owner),
        }
    }

    /// The page of `api`, if the viewer has one.
    fn api(self, api: &ApiRef) -> Option<String> {
        match self {
            Self::Owner => None,
            Self::Administrator(pages) => Some(pages.api(api.id)),
        }
    }

    /// The page of the account `manager` is, if the viewer has one.
    fn account(self, manager: Manager<'_>) -> Option<String> {
        match (self, manager) {
            (Self::Administrator(pages), Manager::Account(owner)) => Some(pages.account(owner.id)),
            _ => None,
        }
    }
}

/// The delegation `shown`: the other API, who manages it, what an app must be
/// allowed at the first API and whether that API can then do something at the
/// second, and whose answer it waits for, if it does. The names and descriptions
/// people wrote are quoted, and the other API and the account managing it are
/// linked when the viewer has their pages.
#[component]
pub async fn delegation<'a>(
    /// The delegation.
    shown: &'a ShownDelegation<'a>,
) -> Result<impl View> {
    let ((source, from), (target, to)) = (&shown.source, &shown.target);
    let (condition, verb, reason) = shown.allowance();
    Ok(view! {
        let permissions = Child::new(view! {
            <dl class="permissions">
                <dt>"When someone lets an app do this with " <q dir="auto">(source.as_str())</q> ":"</dt>
                <dd><q dir="auto">(shown.terms.from_description.as_str())</q> " " <code>(from.as_str())</code></dd>
                <dt>
                    (condition) <q dir="auto">(source.as_str())</q> " " (verb) " allowed to do this for them with "
                    <q dir="auto">(target.as_str())</q> (reason)
                </dt>
                <dd><q dir="auto">(shown.terms.to_description.as_str())</q> " " <code>(to.as_str())</code></dd>
            </dl>
        });
        <div class="text delegation">
            <p><strong><q dir="auto">name_link(to: shown.other, href: shown.page.clone())</q></strong></p>
            <dl class="facts">
                <dt>"Managed by"</dt>
                <dd>
                    match shown.manager {
                        Manager::You => "You",
                        Manager::Operators => "Operators",
                        Manager::Account(owner) => name_link(to: owner, href: shown.account.clone()),
                    }
                </dd>
                <dt>"Identifier"</dt>
                <dd><code>(shown.identifier.as_str())</code></dd>
            </dl>
            (permissions)
            if let Some(awaited) = &shown.awaited {
                <span class="badge warning">"Waiting for " (awaited.from.as_ref())</span>
            }
        </div>
    })
}

#[cfg(test)]
mod tests;
