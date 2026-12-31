//! What a delegation says of the other API and of its scopes.

use super::{DelegationViewer, ShownDelegation, delegation};
use crate::Pages;
use chrono::Utc;
use sourceorigin_common::{
    AccountRef, ApiRef, ClientId, ResourceId, UserId,
    admin::{DelegationTerms, IncomingDelegation, OutgoingDelegation, Resource, ResourceDetail},
    protocol::resource::ResourceScope,
    resources::{Delegation, Offer},
};
use topcoat::{
    context::Cx,
    view::{ViewExt, view},
};

/// Reviews API, which `owner` manages, offered a delegation by Statements API
/// and giving it one with the scopes swapped, both waiting for an answer. `terms`
/// are the offer's.
fn reviews(owner: Option<UserId>, terms: &DelegationTerms) -> ResourceDetail {
    let other = "https://statements.example/api";
    let scope = |name: &str| name.parse::<ResourceScope>().expect("scope");
    let statements = ApiRef {
        id: ResourceId::new(),
        name: Some("Statements API".to_owned()),
    };
    let (submit, review) = (scope("reviews:submit"), scope("statements:review"));
    ResourceDetail {
        resource: Resource {
            id: ResourceId::new(),
            client: None,
            identifier: "https://reviews.example/api".to_owned(),
            display_name: "Reviews API".to_owned(),
            owner: owner.map(|id| AccountRef {
                id,
                name: Some("owner".parse().expect("handle")),
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        },
        scopes: Vec::new(),
        access: Vec::new(),
        delegations: vec![IncomingDelegation {
            source: statements.clone(),
            mapping: Delegation {
                source: other.parse().expect("identifier"),
                from_scope: review.clone(),
                to_scope: submit.clone(),
            },
            terms: DelegationTerms {
                from_description: terms.to_description.clone(),
                to_description: terms.from_description.clone(),
                ..terms.clone()
            },
            accepted: false,
        }],
        outgoing: vec![OutgoingDelegation {
            target: statements,
            offer: Offer {
                target: other.parse().expect("identifier"),
                from_scope: submit,
                to_scope: review,
            },
            terms: terms.clone(),
            accepted: false,
        }],
    }
}

/// Pages addressed by what they show.
struct Links;

impl Pages for Links {
    fn account(&self, id: UserId) -> String {
        format!("/users/{id}")
    }

    fn client(&self, id: &ClientId) -> String {
        format!("/clients/{id}")
    }

    fn api(&self, id: ResourceId) -> String {
        format!("/resources/{id}")
    }
}

/// The terms of a delegation, by the account `owner`, its ID and handle, whose
/// target scope is `sensitive` or not.
fn terms(owner: Option<(UserId, &str)>, sensitive: bool) -> DelegationTerms {
    DelegationTerms {
        owner: owner.map(|(id, handle)| AccountRef {
            id,
            name: Some(handle.parse().expect("handle")),
        }),
        from_description: "Submit reviews for you".to_owned(),
        to_description: "Review <b>your</b> statements".to_owned(),
        sensitive,
    }
}

/// The HTML of `shown`.
async fn html(shown: &ShownDelegation<'_>) -> String {
    let cx = Cx::default();
    view! { cx => delegation(shown: shown) }
        .single()
        .await
        .expect("the delegation")
        .render(&cx)
}

/// The text of `html`, its tags removed.
fn text(html: &str) -> String {
    html.split('<')
        .map(|part| part.split_once('>').map_or(part, |(_, text)| text))
        .collect()
}

/// A delegation names who manages the other API as its viewer knows them, on a
/// line of its own. Only an administrator gets a link, to an account, and nobody
/// reads its ID as text.
#[tokio::test]
async fn a_delegation_names_who_manages_the_other_api() {
    let (me, them) = (UserId::new(), UserId::new());
    let page = format!("/users/{them}");
    let administrator = DelegationViewer::Administrator(&Links);
    for (viewer, owner, label, words) in [
        (
            DelegationViewer::Owner,
            Some((them, "alice")),
            "@alice",
            "@alice",
        ),
        (DelegationViewer::Owner, Some((me, "owner")), "You", "you"),
        (DelegationViewer::Owner, None, "Operators", "operators"),
        (administrator, Some((them, "alice")), "@alice", "@alice"),
        (administrator, None, "Operators", "operators"),
    ] {
        let detail = reviews(Some(me), &terms(owner, false));
        let linked = owner.is_some() && matches!(viewer, DelegationViewer::Administrator(_));
        for shown in [
            ShownDelegation::offered(&detail, &detail.outgoing[0], viewer),
            ShownDelegation::granted(&detail, &detail.delegations[0], viewer),
        ] {
            let html = html(&shown).await;
            let line = html.split_once("Managed by</dt>").expect("the line").1;
            let line = line.split_once("</dd>").expect("the manager").0;
            assert_eq!(text(line), label);
            assert_eq!(html.contains(&page), linked, "{html}");
            assert!(!text(&html).contains(&them.to_string()), "{html}");
            let (from, to) = (shown.source.1, shown.target.1);
            assert_eq!(
                shown.summary(),
                format!("https://statements.example/api, managed by {words}: {from} to {to}")
            );
        }
    }
}

/// A delegation says an API is allowed something only once it is accepted, and
/// never when the scope is sensitive, and says whose answer it waits for. Each
/// scope has its own description, the one an app needs first.
#[tokio::test]
async fn a_delegation_promises_only_what_exchange_gives() {
    let states = [
        (false, false, " will be allowed"),
        (false, true, " won’t be allowed"),
        (true, false, " is then allowed"),
        (true, true, " isn’t allowed"),
    ];
    for (accepted, sensitive, says) in states {
        let terms = terms(Some((UserId::new(), "alice")), sensitive);
        let mut detail = reviews(Some(UserId::new()), &terms);
        detail.outgoing[0].accepted = accepted;
        detail.delegations[0].accepted = accepted;
        let (offer, given) = (&detail.outgoing[0], &detail.delegations[0]);
        let administrator = DelegationViewer::Administrator(&Links);
        let submit = "Submit reviews for you reviews:submit";
        let review = "Review &lt;b&gt;your&lt;/b&gt; statements statements:review";
        for (shown, condition, waiting, from, to) in [
            (
                ShownDelegation::offered(&detail, offer, DelegationViewer::Owner),
                "f you accept",
                "Waiting for your answer",
                submit,
                review,
            ),
            (
                ShownDelegation::offered(&detail, offer, administrator),
                "f it is accepted",
                "Waiting for an answer",
                submit,
                review,
            ),
            (
                ShownDelegation::granted(&detail, given, DelegationViewer::Owner),
                "f @alice accepts",
                "Waiting for @alice to accept",
                review,
                submit,
            ),
        ] {
            let said = text(&html(&shown).await);
            assert!(said.contains(says), "{said}");
            let (needed, given) = said
                .split_once(" allowed to do this for them")
                .expect("both permissions");
            assert!(needed.contains(from), "{said}");
            assert!(given.contains(to), "{said}");
            assert_eq!(said.contains("marked sensitive"), sensitive, "{said}");
            assert_eq!(said.contains(condition), !accepted, "{said}");
            assert_eq!(said.contains(waiting), !accepted, "{said}");
        }
    }
}

/// The names and descriptions people wrote are escaped, and quoted wherever they
/// show, so none reads as Origin Auth's.
#[tokio::test]
async fn what_people_wrote_is_quoted() {
    let mut detail = reviews(None, &terms(None, false));
    detail.outgoing[0].target.name = Some("Files API managed by operators".to_owned());
    let shown = ShownDelegation::offered(&detail, &detail.outgoing[0], DelegationViewer::Owner);
    let html = html(&shown)
        .await
        .replace("<bdi>", "")
        .replace("</bdi>", "");
    for written in [
        "Files API managed by operators",
        "Reviews API",
        "Submit reviews for you",
        "Review &lt;b&gt;your&lt;/b&gt; statements",
    ] {
        let quoted = html
            .matches(&format!(r#"<q dir="auto">{written}</q>"#))
            .count();
        assert!(quoted > 0, "{written}: {html}");
        assert_eq!(html.matches(written).count(), quoted, "{written}: {html}");
    }
}
