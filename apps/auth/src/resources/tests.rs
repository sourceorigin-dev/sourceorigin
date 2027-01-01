//! Resources against a real database: owners register and change only their
//! own, once confirmed, within their quota, and a grant names scopes the
//! resource defines and a client that exists.
use super::*;
use crate::{
    account::{AccountError, AccountService},
    security::SessionError,
    tests::{Browser, Replicas, api, change_resources},
};
use sourceorigin_common::{
    AccountRef, AuthenticationMethod, admin::DelegationTerms, clients::ClientKind,
};
use sourceorigin_database::EventFilter;

/// A resource an owner registers, with an identifier of its own.
fn new(name: &str) -> NewResource {
    let identifier = format!("https://{}.example/api", ResourceId::new());
    NewResource::typed(&identifier, name).expect("resource")
}

/// An owner registers a resource once confirmed with a passkey, finds it, and
/// changes it; another account finds none by its ID. A name after a reserved
/// brand, an identifier on such a brand's host, an identifier already registered
/// and an eleventh resource are refused.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn owners_register_and_find_only_their_own() {
    let database = Replicas::database().await;
    let service = AccountService::new(database.clone());
    let browser = Browser::new_account(&database).await;
    let owner = browser.owner(&database).await;
    let federation = AuthenticationMethod::Federation;
    let social = Browser::sign_in_with(&database, browser.user_id, federation).await;
    let unconfirmed = service
        .create_resource(&social.owner(&database).await, &new("Notes API"))
        .await;
    assert!(
        matches!(
            unconfirmed,
            Err(AccountError::Owner(SessionError::StepUpRequired { .. }))
        ),
        "{unconfirmed:?}"
    );

    let notes = new("Notes API");
    let id = service
        .create_resource(&owner, &notes)
        .await
        .expect("register");
    let listed = service.resources(&owner).await.expect("resources");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].identifier, notes.identifier.as_str());
    assert_eq!(listed[0].owner_id(), Some(browser.user_id));
    let registered = service
        .owned_resource(owner.clone(), &id.to_string())
        .await
        .expect("the owner's");
    let client = browser
        .register_app(&database, ClientKind::Public, "https://notes.example")
        .await;
    for edit in [
        ResourceEdit::put_scope("notes:read", "Read your notes"),
        ResourceEdit::grant(client.as_str(), "notes:read"),
        ResourceEdit::rename("Notes"),
    ] {
        let edit = edit.expect("edit");
        service
            .edit_resource(&registered, edit)
            .await
            .expect("edit");
    }
    let detail = database.resources().detail(id).await.expect("detail");
    let detail = detail.expect("resource");
    assert_eq!(detail.resource.display_name, "Notes");
    assert_eq!(detail.scopes[0].description, "Read your notes");
    assert_eq!(detail.access[0].client.id, client);

    let stranger = Browser::new_account(&database).await;
    let stranger = stranger.owner(&database).await;
    for id in [id.to_string(), "notes".to_owned()] {
        let found = service.owned_resource(stranger.clone(), &id).await;
        assert!(
            matches!(
                found,
                Err(AccountError::Resource(OwnedResourceError::NotFound))
            ),
            "{id}"
        );
    }

    let refused = |result: Result<ResourceId, AccountError>| match result {
        Err(AccountError::Resource(OwnedResourceError::Registry(error))) => error,
        result => panic!("{result:?}"),
    };
    let reserved = new("SourceOrigin API");
    let reserved = service.create_resource(&owner, &reserved).await;
    assert!(matches!(
        refused(reserved),
        ResourceRegistryError::ReservedName(_)
    ));
    let brand =
        NewResource::typed("https://api.sourceorigin.dev/notes", "Notes API").expect("resource");
    let brand = service.create_resource(&owner, &brand).await;
    assert!(matches!(
        refused(brand),
        ResourceRegistryError::ReservedIdentifier("sourceorigin")
    ));
    let again = service.create_resource(&stranger, &notes).await;
    assert!(matches!(
        refused(again),
        ResourceRegistryError::Exists { .. }
    ));
    for _ in 1..MAX_OWNED_RESOURCES {
        service
            .create_resource(&owner, &new("Notes API"))
            .await
            .expect("within the quota");
    }
    let over = service.create_resource(&owner, &new("Notes API")).await;
    assert!(matches!(
        refused(over),
        ResourceRegistryError::QuotaExceeded
    ));
}

/// A grant names scopes the resource defines and a client that is registered,
/// a revocation an access that exists, and every edit a resource that does. A
/// resource defines at most [`MAX_RESOURCE_SCOPES`] scopes, though describing
/// one of them anew still works.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn edits_name_what_exists() {
    let database = Replicas::database().await;
    let client = crate::tests::registration(ClientKind::Public, "https://notes.example");
    crate::tests::register(&database, &client)
        .await
        .expect("client");
    let (id, _) = api(&database, &client.id, "notes:read").await;
    let edit = async |id: ResourceId, edit: Result<ResourceEdit, InvalidResourceInput>| {
        let edit = edit.expect("edit");
        change_resources(&database, async |resources| resources.edit(id, edit).await).await
    };

    let undefined = edit(id, ResourceEdit::grant(client.id.as_str(), "notes:delete")).await;
    assert!(matches!(
        undefined,
        Err(ResourceRegistryError::UnknownScope(scope)) if scope == "notes:delete"
    ));
    let nobody = edit(id, ResourceEdit::grant("unregistered", "notes:read")).await;
    assert!(matches!(
        nobody,
        Err(ResourceRegistryError::UnknownClient(_))
    ));
    let never = edit(id, ResourceEdit::revoke("unregistered")).await;
    assert!(matches!(never, Err(ResourceRegistryError::NoAccess(_))));
    let removed = edit(id, Ok(ResourceEdit::RemoveScope("notes:delete".into()))).await;
    assert!(matches!(
        removed,
        Err(ResourceRegistryError::UnknownScope(_))
    ));
    let missing = edit(ResourceId::new(), ResourceEdit::rename("Notes")).await;
    assert!(matches!(missing, Err(ResourceRegistryError::Unknown)));

    for number in 2..MAX_RESOURCE_SCOPES {
        let scope = ResourceEdit::put_scope(&format!("notes:{number}"), "Do something");
        edit(id, scope).await.expect("within the limit");
    }
    let over = edit(id, ResourceEdit::put_scope("notes:more", "Do more")).await;
    assert!(matches!(over, Err(ResourceRegistryError::TooManyScopes)));
    edit(id, ResourceEdit::put_scope("notes:read", "Read every note"))
        .await
        .expect("describe anew");
}

/// Renaming a resource and changing its scopes each record what changed, and a
/// change to what it already is records nothing.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn updates_record_what_changed() {
    let database = Replicas::database().await;
    let name = "Notes API".parse().expect("name");
    let identifier = new("Notes API").identifier;
    let id = change_resources(&database, async |resources| {
        let id = resources
            .create(ClientOwner::Operator, &identifier, &name)
            .await?;
        for edit in [
            ResourceEdit::rename("Notes API"),
            ResourceEdit::rename("Notes"),
            ResourceEdit::put_scope("notes:read", "Read your notes"),
            ResourceEdit::put_scope("notes:read", "Read your notes"),
            ResourceEdit::put_scope("notes:read", "Read every note"),
            Ok(ResourceEdit::RemoveScope("notes:read".to_owned())),
        ] {
            resources.edit(id, edit.expect("edit")).await?;
        }
        Ok(id)
    })
    .await
    .expect("changes");
    let filter = EventFilter {
        kind: Some("resource_updated".into()),
        ..EventFilter::default()
    };
    let events = database
        .events()
        .list(&filter, 1_000)
        .await
        .expect("events");
    let recorded: Vec<_> = (events.iter().rev())
        .filter_map(|stored| match stored.event.known() {
            Some(DomainEvent::Resource(ResourceEvent::Updated {
                resource_id,
                change,
            })) if *resource_id == id => Some(change.clone()),
            _ => None,
        })
        .collect();
    let scope = "notes:read".to_owned();
    assert_eq!(
        recorded,
        [
            ResourceChange::Renamed,
            ResourceChange::ScopeAdded {
                scope: scope.clone()
            },
            ResourceChange::ScopeDescribed {
                scope: scope.clone()
            },
            ResourceChange::ScopeRemoved { scope },
        ]
        .map(Some)
    );
}

/// Each change to what a client may request of a resource waits for a token
/// being issued to that client, which holds the client's row share-locked
/// through issuance, so no token is signed for access already gone.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn access_changes_wait_for_a_token_being_issued() {
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let client = browser
        .register_app(&database, ClientKind::Confidential, "https://notes.example")
        .await;
    let (notes, _) = api(&database, &client, "notes:read notes:write").await;
    let (deleted, _) = api(&database, &client, "notes:read").await;
    let edits = [
        (
            notes,
            ResourceEdit::grant(client.as_str(), "notes:read").expect("grant"),
        ),
        (notes, ResourceEdit::RemoveScope("notes:read".to_owned())),
        (
            notes,
            ResourceEdit::revoke(client.as_str()).expect("revoke"),
        ),
        (deleted, ResourceEdit::Delete),
    ];
    for (id, edit) in edits {
        let mut issuing = database.begin().await.expect("transaction");
        issuing.oidc().share_client(&client).await.expect("share");
        let changing = database.clone();
        let change = tokio::spawn(async move {
            change_resources(&changing, async |resources| resources.edit(id, edit).await).await
        });
        issuing.until_blocked(1).await;
        issuing.commit().await.expect("commit");
        change.await.expect("change").expect("changed");
    }
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn only_the_owners_confidential_client_can_represent_an_api() {
    let database = Replicas::database().await;
    let service = AccountService::new(database.clone());
    let browser = Browser::new_account(&database).await;
    let owner = browser.owner(&database).await;
    let id = service
        .create_resource(&owner, &new("Notes API"))
        .await
        .expect("register");
    let api = service
        .owned_resource(owner, &id.to_string())
        .await
        .expect("API");
    let other = Browser::new_account(&database).await;
    for (account, kind) in [
        (&browser, ClientKind::Public),
        (&other, ClientKind::Confidential),
    ] {
        let client = account
            .register_app(&database, kind, "https://notes.example")
            .await;
        let result = service
            .edit_resource(&api, ResourceEdit::Bind(Some(client)))
            .await;
        assert!(matches!(
            result,
            Err(AccountError::Resource(OwnedResourceError::Registry(
                ResourceRegistryError::InvalidBinding
            )))
        ));
    }
    let own = browser
        .register_app(&database, ClientKind::Confidential, "https://notes.example")
        .await;
    for binding in [Some(own), None] {
        service
            .edit_resource(&api, ResourceEdit::Bind(binding.clone()))
            .await
            .expect("update binding");
        let detail = database
            .resources()
            .detail(id)
            .await
            .expect("detail")
            .expect("resource");
        assert_eq!(detail.resource.client_id(), binding.as_ref());
    }
}

/// A delegation another owner's API offers waits for the source API's owner:
/// exchange ignores it until they accept it, accepting it again changes nothing,
/// and declining removes it, after which no answer finds it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_offer_from_another_owner_counts_once_accepted() {
    use sourceorigin_common::protocol::oauth::Scopes;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let client = browser
        .register_app(&database, ClientKind::Public, "https://notes.example")
        .await;
    let (source, source_uri) = api(&database, &client, "notes:read").await;
    let files = format!("https://{}.example/api", browser.user_id);
    let target = browser
        .offer_files(&database, &files, source_uri.as_str())
        .await;
    let permitted = async || {
        let mut tx = database.begin().await.expect("transaction");
        let policy = tx
            .resources()
            .delegation_policy(source, target)
            .await
            .expect("policy");
        policy.permitted(&"notes:read".parse::<Scopes>().expect("scopes"))
    };
    let accepted = async || {
        let detail = database.resources().detail(source).await.expect("detail");
        let outgoing = detail.expect("source").outgoing;
        outgoing
            .iter()
            .map(|offer| offer.accepted)
            .collect::<Vec<_>>()
    };
    assert_eq!(accepted().await, [false]);
    assert!(permitted().await.is_empty());

    let answer = async |accept: bool| {
        let edit = ResourceEdit::answer(target, "notes:read", "files:read", accept);
        change_resources(&database, async |resources| {
            resources.edit(source, edit.expect("answer")).await
        })
        .await
    };
    for (accept, after) in [(true, vec![true]), (true, vec![true]), (false, vec![])] {
        answer(accept).await.expect("answer");
        assert_eq!(accepted().await, after);
        assert_eq!(
            permitted().await.to_string(),
            if accept { "files:read" } else { "" }
        );
    }
    for accept in [true, false] {
        let gone = answer(accept).await;
        assert!(matches!(
            gone,
            Err(ResourceRegistryError::UnknownDelegation)
        ));
    }
}

/// Both APIs of a delegation read who manages the other one, by the handle they
/// have now, or that operators do, and what the two scopes mean.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_delegation_reads_who_manages_the_other_api() {
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let client = browser
        .register_app(&database, ClientKind::Public, "https://notes.example")
        .await;
    let (source, source_uri) = api(&database, &client, "notes:read").await;
    let files = format!("https://{}.example/api", browser.user_id);
    let target = browser
        .offer_files(&database, &files, source_uri.as_str())
        .await;
    let id = browser.user_id.to_string();
    let suffix = id.rsplit('-').next().expect("suffix");
    let handle = AccountService::new(database.clone())
        .rename_handle(&browser.owner(&database).await, &format!("new-{suffix}"))
        .await
        .expect("rename");

    let terms = |owner| DelegationTerms {
        owner,
        from_description: "Read your notes".to_owned(),
        to_description: "Read your files".to_owned(),
        sensitive: false,
    };
    let detail = async |id| {
        let detail = database.resources().detail(id).await.expect("detail");
        detail.expect("API")
    };
    let offered = detail(source).await.outgoing.remove(0).terms;
    assert_eq!(
        offered,
        terms(Some(AccountRef {
            id: browser.user_id,
            name: Some(handle),
        }))
    );
    let granted = detail(target).await.delegations.remove(0).terms;
    assert_eq!(granted, terms(None));
}
