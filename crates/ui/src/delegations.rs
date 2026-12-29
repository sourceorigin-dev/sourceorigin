//! A delegation between two APIs, as either API's page and the dashboard's pages
//! changing it show it: who manages the other API, and what it lets that API or
//! this one do.

use sourceorigin_common::{
    Handle,
    admin::{DelegationTerms, IncomingDelegation, OutgoingDelegation, ResourceDetail},
    protocol::resource::{ResourceIdentifier, ResourceScope},
};
use std::{borrow::Cow, fmt};
use topcoat::{
    Result,
    view::{Child, View, component, view},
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

/// Who manages the other API of a delegation.
#[derive(Clone, Copy, Debug)]
enum Manager<'a> {
    /// The viewer.
    You,
    /// Operators, as no account owns the API.
    Operators,
    /// The account with this handle, if it has one.
    Account(Option<&'a Handle>),
}

impl Manager<'_> {
    /// It on a line of its own: `You`, `Operators`, `@alice` or `An account`.
    fn label(self) -> Cow<'static, str> {
        match self {
            Self::You => "You".into(),
            Self::Operators => "Operators".into(),
            Self::Account(Some(handle)) => format!("@{handle}").into(),
            Self::Account(None) => "An account".into(),
        }
    }
}

impl fmt::Display for Manager<'_> {
    /// It within a sentence: `you`, `operators`, `@alice` or `an account`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::You => f.write_str("you"),
            Self::Operators => f.write_str("operators"),
            Self::Account(Some(handle)) => write!(f, "@{handle}"),
            Self::Account(None) => f.write_str("an account"),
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
    /// The other API's name.
    name: &'a str,
    /// The other API's identifier.
    identifier: &'a ResourceIdentifier,
    /// Who manages the other API.
    manager: Manager<'a>,
    /// The page of the account managing the other API, if the viewer has one.
    account: Option<String>,
    /// The name of the API whose tokens are exchanged, with its scope.
    source: (&'a str, &'a ResourceScope),
    /// The name of the API the new tokens are for, with its scope.
    target: (&'a str, &'a ResourceScope),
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
        viewer: DelegationViewer,
    ) -> Self {
        let mapping = &incoming.mapping;
        let manager = viewer.manager(detail, &incoming.terms);
        let (from, accepted) = match manager {
            Manager::You => ("your answer".into(), "you accept".into()),
            Manager::Operators => ("operators to accept".into(), "operators accept".into()),
            Manager::Account(Some(handle)) => (
                format!("@{handle} to accept").into(),
                format!("@{handle} accepts").into(),
            ),
            Manager::Account(None) => ("its owner to accept".into(), "its owner accepts".into()),
        };
        Self {
            name: &incoming.source_name,
            identifier: &mapping.source,
            manager,
            account: viewer.account(),
            source: (&incoming.source_name, &mapping.from_scope),
            target: (&detail.resource.display_name, &mapping.to_scope),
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
        viewer: DelegationViewer,
    ) -> Self {
        let offer = &outgoing.offer;
        let (from, accepted) = match viewer {
            DelegationViewer::Owner => ("your answer".into(), "you accept".into()),
            DelegationViewer::Administrator(_) => ("an answer".into(), "it is accepted".into()),
        };
        Self {
            name: &outgoing.target_name,
            identifier: &offer.target,
            manager: viewer.manager(detail, &outgoing.terms),
            account: viewer.account(),
            source: (&detail.resource.display_name, &offer.from_scope),
            target: (&outgoing.target_name, &offer.to_scope),
            terms: &outgoing.terms,
            awaited: (!outgoing.accepted).then_some(Awaited { from, accepted }),
        }
    }

    /// The delegation as one line, which names its buttons, unlike any other on
    /// its page: the other API's identifier and manager, then its name and the
    /// scopes.
    pub(crate) fn summary(&self) -> String {
        let Self {
            name,
            identifier,
            manager,
            source: (_, from),
            target: (_, to),
            ..
        } = self;
        format!("{identifier}, managed by {manager}, named “{name}”: {from} to {to}")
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

impl DelegationViewer {
    /// Who manages the other API of a delegation of the API of `detail`, by its
    /// `terms`.
    fn manager<'a>(&self, detail: &ResourceDetail, terms: &'a DelegationTerms) -> Manager<'a> {
        match terms.owner_id {
            None => Manager::Operators,
            owner if *self == Self::Owner && owner == detail.resource.owner_id => Manager::You,
            Some(_) => Manager::Account(terms.owner_handle.as_ref()),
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
/// allowed at the first API and whether that API can then do something at the
/// second, and whose answer it waits for, if it does. The names and descriptions
/// people wrote are quoted, and the account managing the other API is linked when
/// it has a handle and the viewer has its page.
#[component]
pub async fn delegation<'a>(
    /// The delegation.
    shown: &'a ShownDelegation<'a>,
) -> Result<impl View> {
    let ((source, from), (target, to)) = (shown.source, shown.target);
    let (condition, verb, reason) = shown.allowance();
    Ok(view! {
        let permissions = Child::new(view! {
            <dl class="permissions">
                <dt>"When someone lets an app do this with " <q dir="auto">(source)</q> ":"</dt>
                <dd><q dir="auto">(shown.terms.from_description.as_str())</q> " " <code>(from.as_str())</code></dd>
                <dt>
                    (condition) <q dir="auto">(source)</q> " " (verb) " allowed to do this for them with "
                    <q dir="auto">(target)</q> (reason)
                </dt>
                <dd><q dir="auto">(shown.terms.to_description.as_str())</q> " " <code>(to.as_str())</code></dd>
            </dl>
        });
        <div class="text delegation">
            <p><strong><q dir="auto">(shown.name)</q></strong></p>
            <dl class="facts">
                <dt>"Managed by"</dt>
                <dd>
                    match (shown.manager, &shown.account) {
                        (Manager::Account(Some(_)), Some(account)) =>
                            <a href=(account.as_str())>(shown.manager.label())</a>,
                        (manager, _) => (manager.label()),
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
