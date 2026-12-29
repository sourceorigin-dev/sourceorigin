//! What a delegation says of the other API and of its scopes.

use super::{DelegationViewer, ShownDelegation, delegation};
use chrono::Utc;
use sourceorigin_common::{
    ResourceId, UserId,
    admin::{
        Delegation, DelegationTerms, IncomingDelegation, Offer, OutgoingDelegation, Resource,
        ResourceDetail,
    },
    protocol::resource::ResourceScope,
};
use topcoat::{
    context::Cx,
    view::{ViewExt, view},
};

/// Reviews API, which `owner` manages, offered a delegation by Statements API
/// and giving it one, both of `terms` and waiting for an answer.
fn reviews(owner: Option<UserId>, terms: &DelegationTerms) -> ResourceDetail {
    let other = "https://statements.example/api";
    let scope = |name: &str| name.parse::<ResourceScope>().expect("scope");
    let (submit, review) = (scope("reviews:submit"), scope("statements:review"));
    ResourceDetail {
        resource: Resource {
            id: ResourceId::new(),
            client_id: None,
            identifier: "https://reviews.example/api".to_owned(),
            display_name: "Reviews API".to_owned(),
            owner_id: owner,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        },
        scopes: Vec::new(),
        access: Vec::new(),
        client_name: None,
        delegations: vec![IncomingDelegation {
            source_name: "Statements API".to_owned(),
            mapping: Delegation {
                source: other.parse().expect("identifier"),
                from_scope: review.clone(),
                to_scope: submit.clone(),
            },
            terms: terms.clone(),
            accepted: false,
        }],
        outgoing: vec![OutgoingDelegation {
            target_id: ResourceId::new(),
            target_name: "Statements API".to_owned(),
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

/// The text of `shown`, its tags removed.
async fn text(shown: &ShownDelegation<'_>) -> String {
    let cx = Cx::default();
    let html = view! { cx => delegation(shown: shown) }
        .single()
        .await
        .expect("the delegation")
        .render(&cx);
    html.split('<')
        .map(|part| part.split_once('>').map_or(part, |(_, text)| text))
        .collect()
}

/// An offer says who manages the API making it, as its viewer knows them, and
/// what accepting it lets the first API do, in the scopes' own descriptions.
#[tokio::test]
async fn an_offer_says_who_makes_it_and_what_it_allows() {
    let (me, them) = (UserId::new(), UserId::new());
    let handle = Some("alice".parse().expect("handle"));
    let owner = DelegationViewer::Owner;
    let administrator = DelegationViewer::Administrator(None);
    for (viewer, owner_id, owner_handle, manager, waiting) in [
        (&owner, Some(them), &handle, "@alice", "your"),
        (&owner, Some(me), &handle, "you", "your"),
        (&owner, None, &None, "operators", "your"),
        (&owner, Some(them), &None, "an account", "your"),
        (&administrator, Some(me), &handle, "@alice", "an"),
    ] {
        let detail = reviews(
            Some(me),
            &DelegationTerms {
                owner_id,
                owner_handle: owner_handle.clone(),
                from_description: "Submit reviews for you".to_owned(),
                to_description: "Review <b>your</b> statements".to_owned(),
                sensitive: false,
            },
        );
        let shown = ShownDelegation::offered(&detail, &detail.outgoing[0], viewer.clone());
        assert_eq!(
            text(&shown).await,
            format!(
                "Statements API managed by {manager}https://statements.example/api\
                 When someone lets an app do this with Reviews API:\
                 Submit reviews for you reviews:submit\
                 Reviews API can also do this for them with Statements API:\
                 Review &lt;b&gt;your&lt;/b&gt; statements statements:review\
                 Waiting for {waiting} answer"
            )
        );
    }
}

/// A delegation an API gives reads the other way round, waits for the other
/// API's manager, and says when exchange excludes its scope.
#[tokio::test]
async fn a_delegation_given_waits_for_the_other_apis_manager() {
    let detail = reviews(
        Some(UserId::new()),
        &DelegationTerms {
            owner_id: Some(UserId::new()),
            owner_handle: Some("alice".parse().expect("handle")),
            from_description: "Review your statements".to_owned(),
            to_description: "Submit reviews for you".to_owned(),
            sensitive: true,
        },
    );
    let shown = ShownDelegation::granted(
        &detail,
        &detail.delegations[0],
        DelegationViewer::Administrator(Some("/users/alice".to_owned())),
    );
    assert_eq!(
        text(&shown).await,
        "Statements API managed by @alicehttps://statements.example/api\
         When someone lets an app do this with Statements API:\
         Review your statements statements:review\
         Statements API can also do this for them with Reviews API:\
         Submit reviews for you reviews:submit\
         Sensitive · excluded from token exchange\
         Waiting for @alice to accept"
    );
}
