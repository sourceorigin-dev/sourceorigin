//! The developer console through the whole service, as a browser uses it.

use crate::{
    GracePeriod,
    account::AccountService,
    charted::DAY,
    clients::{AppInsights, ClientSettings, DayOfStep, Floored, NewClient, Noise},
    config::AuthConfig,
    resources::ResourceEdit,
    routes::page::developers::{
        self, APP, APP_INSIGHTS, APP_SECRETS, APP_SETTINGS, HOME, NEW, RESOURCES,
    },
    security::BrowserCookie,
    tests::{
        AUTH_ORIGIN, Browser, OWN_PAGE, Replicas, change, change_resources, cookie, html, policy,
        redirect,
    },
    web::tests::value_after,
};
use axum::{
    http::{StatusCode, header},
    response::Response,
};
use chrono::{Duration, Utc};
use sourceorigin_common::{
    AuthenticationMethod, ClientId, ResourceId,
    admin::AuthorizationStepKind,
    clients::ClientKind,
    protocol::oauth::{GrantType, Scope},
};
use sourceorigin_database::Database;
use sourceorigin_telemetry::analytics::Store;
use sourceorigin_ui::{
    AppChange, AppSettingsState, Checkbox, ClientDraft, Grace, Lines, NewAppChange, Query,
    ResourceChange, ResourcesChange, SecretsChange, missing,
};
use topcoat::router::content::Form;

/// The settings a developer types into the form for an app calling back to
/// `callback`.
fn draft(callback: &str) -> ClientDraft {
    ClientDraft {
        display_name: "Console test".into(),
        redirect_uris: Lines::from(callback),
        scopes: [Scope::OpenId, Scope::Profile].into_iter().collect(),
        grants: [GrantType::AuthorizationCode].into_iter().collect(),
        ..ClientDraft::default()
    }
}

/// Registering an app of `kind` calling back to `callback`, as the new-app form
/// posts it.
fn registration(kind: ClientKind, callback: &str) -> NewAppChange {
    NewAppChange::Register {
        kind: Some(kind),
        draft: draft(callback),
    }
}

/// The ID of the app whose overview is at `overview`.
fn app_id(overview: &str) -> ClientId {
    let id = overview.strip_prefix("/developers/clients/");
    id.expect("an app's overview").parse().expect("app ID")
}

/// The client secret `page` shows, and that it shows it once.
fn secret(page: &str) -> &str {
    let secret = value_after(page, r#"<code id="client-secret">"#);
    assert!(secret.starts_with("socs_"), "{page}");
    assert_eq!(page.matches(secret).count(), 1, "{page}");
    secret
}

/// That `response` is the console's refusal of the page of an app or an API, as
/// `what` names it, below the account's bar, whose navigation marks the console's
/// page of those.
async fn assert_missing(response: Response, what: &str) {
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let page = html(response).await;
    assert!(page.contains(&missing(what)), "{page}");
    let section = format!(r#"title="Your {what}s" aria-current="page">"#);
    assert!(page.contains(&section), "{page}");
}

/// That `response`, which shows a secret, is the page itself, stored nowhere: no
/// redirect, no cookie, and no copy in any cache.
fn assert_unstored(response: &Response) {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "no-store, no-transform"
    );
    assert!(response.headers().get(header::LOCATION).is_none());
    assert!(response.headers().get(header::SET_COOKIE).is_none());
}

/// A browser's form bodies decode as the console's changes: a textarea's lines,
/// one field per checkbox, absent when unchecked, a text input's value, the kind's
/// radio and the grace's select.
#[test]
fn browser_forms_decode() {
    let Form(save) = Form::<AppChange>::from_bytes(
        b"action=save&display_name=Notes&redirect_uris=https%3A%2F%2Fa.example%2Fcb%0D%0A%0D%0A+https%3A%2F%2Fb.example%2Fcb+&post_logout_uris=&openid=on&refresh_token=on&backchannel_logout_uri=https%3A%2F%2Fa.example%2Flogout",
    )
    .expect("save");
    let AppChange::Save { draft } = save else {
        panic!("{save:?}");
    };
    assert_eq!(
        draft,
        ClientDraft {
            display_name: "Notes".into(),
            redirect_uris: ["https://a.example/cb", "https://b.example/cb"]
                .map(str::to_owned)
                .into_iter()
                .collect(),
            scopes: [Scope::OpenId].into_iter().collect(),
            grants: [GrantType::RefreshToken].into_iter().collect(),
            backchannel_logout_uri: "https://a.example/logout".into(),
            ..ClientDraft::default()
        }
    );
    let Form(NewAppChange::Register { kind, .. }) = Form::<NewAppChange>::from_bytes(
        b"action=register&display_name=Notes&kind=public&redirect_uris=https%3A%2F%2Fa.example%2Fcb&post_logout_uris=",
    )
    .expect("registration");
    assert_eq!(kind, Some(ClientKind::Public));
    let Form(SecretsChange::Rotate { grace }) =
        Form::<SecretsChange>::from_bytes(b"action=rotate&grace=7d").expect("rotation");
    assert_eq!(grace, Some(Grace::Week));
}

/// Each choice of the rotation form is the grace period it is written as.
#[test]
fn rotation_choices_are_the_periods_they_name() {
    for grace in Grace::ALL {
        assert_eq!(
            Ok(GracePeriod::from(grace)),
            grace
                .as_str()
                .parse::<GracePeriod>()
                .map_err(|error| error.to_string()),
            "{grace}"
        );
    }
}

/// A confidential app's secret shows once, in the answer registering it, which
/// nothing stores and which asks the passkey script to put back the form's address;
/// neither its overview nor the apps show it again. A rotation shows the new one the
/// same way, and lists when the earlier one stops working: once the grace chosen
/// ends.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn secrets_show_once_in_the_answer_that_makes_them() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let register = registration(ClientKind::Confidential, "https://console.example/callback");
    let registered = browser.post(&replicas, NEW, &register).await;
    assert_unstored(&registered);
    assert!(
        policy(&registered).ends_with("; form-action 'self'"),
        "{}",
        policy(&registered)
    );
    let page = html(registered).await;
    let first = secret(&page).to_owned();
    assert!(
        page.contains(r#"data-replace-url="/developers/new""#),
        "{page}"
    );
    let id: ClientId = value_after(&page, r#"<a class="button" href="/developers/clients/"#)
        .parse()
        .expect("app ID");
    let overview = developers::of(APP, &id);
    let saved = format!(r#"<a class="button" href="{overview}">I saved it</a>"#);
    assert!(page.contains(&saved), "{page}");

    let secrets = developers::of(APP_SECRETS, &id);
    for path in [overview.as_str(), HOME, &secrets] {
        let page = html(browser.visit(&replicas.a, path).await).await;
        assert!(page.contains("Console test"), "{page}");
        assert!(!page.contains(&first), "{page}");
    }

    let rotate = SecretsChange::Rotate {
        grace: Some(Grace::Hour),
    };
    let rotated = browser.post(&replicas, &secrets, &rotate).await;
    assert_unstored(&rotated);
    let page = html(rotated).await;
    let second = secret(&page);
    assert_ne!(second, first);
    assert!(
        page.contains(&format!(r#"data-replace-url="{secrets}""#)),
        "{page}"
    );
    assert!(page.contains("stops working "), "{page}");
    assert!(page.contains("works until you rotate it"), "{page}");
    let secrets = database.oidc().client_secrets(&id).await.expect("secrets");
    let [earlier, newest] = secrets.as_slice() else {
        panic!("{secrets:?}");
    };
    assert!(newest.expires_at.is_none(), "{secrets:?}");
    let expires_at = earlier.expires_at.expect("the earlier secret expires");
    let late = (expires_at - (Utc::now() + Duration::hours(1))).abs();
    assert!(late < Duration::minutes(1), "{expires_at}");
}

/// A public app goes on to its overview, which says it was registered, and has no
/// secrets. Deleting it, once its confirmation is open, goes back to the apps,
/// which say so, and its pages are missing from then on.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn public_apps_are_registered_then_deleted() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let register = registration(ClientKind::Public, "https://console.example/callback");
    let registered = browser.post(&replicas, NEW, &register).await;
    assert_eq!(registered.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        cookie(&registered, BrowserCookie::Notice).0,
        "client_registered"
    );
    let overview = redirect(&registered).to_owned();
    let id = app_id(&overview);
    let page = html(
        browser
            .following(&registered)
            .visit(&replicas.a, &overview)
            .await,
    )
    .await;
    assert!(page.contains("The app was registered."), "{page}");
    assert!(
        page.contains("<code id=\"client-auth\">none</code>"),
        "{page}"
    );
    assert!(!page.contains(">Secrets</a>"), "{page}");
    let secrets = developers::of(APP_SECRETS, &id);
    assert_missing(browser.visit(&replicas.a, &secrets).await, "app").await;

    let settings = developers::of(APP_SETTINGS, &id);
    let deleting = AppSettingsState {
        deleting: Checkbox(true),
        draft: None,
    };
    let page = html(
        browser
            .visit(&replicas.a, &deleting.on(&settings).expect("link"))
            .await,
    )
    .await;
    assert!(page.contains("Delete “Console test”?"), "{page}");
    let deleted = browser
        .post(&replicas, &settings, &AppChange::Delete {})
        .await;
    assert_eq!(deleted.status(), StatusCode::SEE_OTHER);
    assert_eq!(redirect(&deleted), HOME);
    assert_eq!(cookie(&deleted, BrowserCookie::Notice).0, "client_deleted");
    let page = html(browser.following(&deleted).visit(&replicas.a, HOME).await).await;
    assert!(page.contains("The app was deleted."), "{page}");
    assert!(page.contains("You have no apps yet."), "{page}");
    assert_missing(browser.visit(&replicas.a, &overview).await, "app").await;
}

/// An app's settings say whether it has a registration access token, and revoke
/// it. Revoking one the app no longer has, as from a page opened before, says so.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_owner_revokes_an_apps_registration_access_token() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let id = browser
        .register_app(&database, ClientKind::Public, "https://self.example")
        .await;
    let settings = developers::of(APP_SETTINGS, &id);
    let button = r#"aria-label="Revoke the registration access token""#;
    let page = html(browser.visit(&replicas.a, &settings).await).await;
    assert!(
        page.contains("None: this app can't change its own settings."),
        "{page}"
    );
    assert!(!page.contains(button), "{page}");

    change(&database, async |clients| {
        clients.issue_registration_token(&id).await
    })
    .await
    .expect("registration access token");
    let page = html(browser.visit(&replicas.a, &settings).await).await;
    assert!(page.contains(button), "{page}");
    let revoke = AppChange::RevokeRegistrationAccess {};
    let revoked = browser.post(&replicas, &settings, &revoke).await;
    assert_eq!(redirect(&revoked), settings);
    let page = html(
        browser
            .following(&revoked)
            .visit(&replicas.a, &settings)
            .await,
    )
    .await;
    assert!(
        page.contains("The app's registration access token was revoked."),
        "{page}"
    );
    assert!(!page.contains(button), "{page}");

    let again = browser.post(&replicas, &settings, &revoke).await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    let page = html(again).await;
    assert!(
        page.contains("This app has no registration access token."),
        "{page}"
    );
}

/// Every page of another account's app, or of an app no account has, is missing,
/// read or posted to, and nothing changes the app.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn other_accounts_apps_are_missing() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let owner = Browser::new_account(&database).await;
    let theirs = owner
        .register_app(
            &database,
            ClientKind::Confidential,
            "https://theirs.example",
        )
        .await;
    change(&database, async |clients| {
        clients.issue_registration_token(&theirs).await
    })
    .await
    .expect("registration access token");
    let browser = Browser::new_account(&database).await;
    let unknown = "c_unknown".parse().expect("client ID");
    for id in [&theirs, &unknown] {
        for route in [APP, APP_INSIGHTS, APP_SETTINGS, APP_SECRETS] {
            let path = developers::of(route, id);
            assert_missing(browser.visit(&replicas.a, &path).await, "app").await;
        }
        for route in [APP, APP_SETTINGS] {
            let path = developers::of(route, id);
            assert_missing(
                browser.post(&replicas, &path, &AppChange::Delete {}).await,
                "app",
            )
            .await;
        }
        let revoke = AppChange::RevokeRegistrationAccess {};
        let path = developers::of(APP_SETTINGS, id);
        assert_missing(browser.post(&replicas, &path, &revoke).await, "app").await;
        let rotate = SecretsChange::Rotate { grace: None };
        let path = developers::of(APP_SECRETS, id);
        assert_missing(browser.post(&replicas, &path, &rotate).await, "app").await;
    }
    let client = database
        .oidc()
        .find_client(theirs.as_str())
        .await
        .expect("lookup")
        .expect("their app");
    assert!(client.deleted_at.is_none());
    let token = database.oidc().registration_token(theirs.as_str()).await;
    assert!(token.expect("digest").is_some());
    let secrets = database
        .oidc()
        .client_secrets(&theirs)
        .await
        .expect("secrets");
    assert_eq!(secrets.len(), 1);
}

/// Every change to an app needs a passkey: a session without a recent
/// confirmation sees every form ask for one. Its save is refused with what was
/// typed shown again, and so are disabling and deleting it, whose refusal opens its
/// confirmation again, and the app stays as it was. A confirmed session saves.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn every_change_needs_a_passkey() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let confirmed = Browser::new_account(&database).await;
    let id = confirmed
        .register_app(&database, ClientKind::Confidential, "https://saved.example")
        .await;
    let social = Browser::sign_in_with(
        &database,
        confirmed.user_id,
        AuthenticationMethod::Federation,
    )
    .await;
    let settings = developers::of(APP_SETTINGS, &id);
    let page = html(social.visit(&replicas.a, &settings).await).await;
    assert_eq!(page.matches("data-passkey-confirm").count(), 2, "{page}");
    let app = async || {
        database
            .oidc()
            .find_client(id.as_str())
            .await
            .expect("lookup")
            .expect("the app")
    };
    let before = app().await;

    let renamed = ClientDraft {
        display_name: "Renamed".into(),
        redirect_uris: Lines::from("https://saved.example/callback"),
        scopes: [Scope::OpenId, Scope::OfflineAccess].into_iter().collect(),
        grants: [GrantType::AuthorizationCode, GrantType::RefreshToken]
            .into_iter()
            .collect(),
        ..ClientDraft::default()
    };
    let save = AppChange::Save { draft: renamed };
    let refused = social.post(&replicas, &settings, &save).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let page = html(refused).await;
    assert!(
        page.contains("Confirm with your passkey to continue."),
        "{page}"
    );
    assert!(page.contains(r#"value="Renamed""#), "{page}");
    assert!(page.contains("data-passkey-confirm"), "{page}");

    let refused = social
        .post(&replicas, &settings, &AppChange::Disable {})
        .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = social
        .post(&replicas, &settings, &AppChange::Delete {})
        .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let page = html(refused).await;
    let confirmation = page
        .find(&format!("Delete “{}”?", before.display_name))
        .expect("confirmation");
    assert!(
        page[confirmation..].contains("data-passkey-confirm"),
        "{page}"
    );
    let after = app().await;
    assert_eq!(after.display_name, before.display_name);
    assert!(after.enabled && after.deleted_at.is_none());

    let page = html(confirmed.visit(&replicas.a, &settings).await).await;
    assert!(!page.contains("data-passkey-confirm"), "{page}");
    let saved = confirmed.post(&replicas, &settings, &save).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(redirect(&saved), settings);
    assert_eq!(cookie(&saved, BrowserCookie::Notice).0, "client_saved");
    assert_eq!(app().await.display_name, "Renamed");
}

/// A setting the service refuses is said beside its input, which shows what was
/// typed, and nothing is registered.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn refused_settings_are_said_beside_their_input() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let register = registration(ClientKind::Confidential, "http://console.example/callback");
    let refused = browser.post(&replicas, NEW, &register).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let page = html(refused).await;
    assert!(
        page.contains(
            r#"aria-invalid="true" aria-describedby="redirect_uris-help redirect_uris-error""#
        ),
        "{page}"
    );
    let error = value_after(&page, r#"<p class="field-error" id="redirect_uris-error">"#);
    assert!(error.contains("must use https"), "{error}");
    assert!(
        page.contains(">http://console.example/callback</textarea>"),
        "{page}"
    );
    let page = html(browser.visit(&replicas.a, HOME).await).await;
    assert!(page.contains("You have no apps yet."), "{page}");
}

/// A back-channel logout URI is set when an app is registered, which its overview
/// and settings show, then changed and removed from its settings. One the service
/// refuses is said beside its input, which shows what was typed, and the stored
/// one stays.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn backchannel_logout_uris_are_set_changed_and_removed() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let callback = "https://console.example/callback";
    let with = |uri: &str| ClientDraft {
        backchannel_logout_uri: uri.into(),
        ..draft(callback)
    };
    let told = "https://console.example/auth/backchannel-logout";
    let register = NewAppChange::Register {
        kind: Some(ClientKind::Public),
        draft: with(told),
    };
    let registered = browser.post(&replicas, NEW, &register).await;
    assert_eq!(registered.status(), StatusCode::SEE_OTHER);
    let overview = redirect(&registered).to_owned();
    let page = html(browser.visit(&replicas.a, &overview).await).await;
    let fact = format!(r#"<code id="backchannel-logout">{told}</code>"#);
    assert!(page.contains(&fact), "{page}");
    let id = app_id(&overview);
    let settings = developers::of(APP_SETTINGS, &id);
    let page = html(browser.visit(&replicas.a, &settings).await).await;
    assert!(page.contains(&format!(r#"value="{told}""#)), "{page}");
    let stored = async || {
        database
            .oidc()
            .find_client(id.as_str())
            .await
            .expect("lookup")
            .expect("the app")
            .backchannel_logout_uri
    };

    let insecure = "http://console.example/logout";
    let save = AppChange::Save {
        draft: with(insecure),
    };
    let refused = browser.post(&replicas, &settings, &save).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let page = html(refused).await;
    let error = value_after(
        &page,
        r#"<p class="field-error" id="backchannel_logout_uri-error">"#,
    );
    assert!(error.contains("must use https"), "{error}");
    assert!(page.contains(&format!(r#"value="{insecure}""#)), "{page}");
    assert_eq!(stored().await.as_deref(), Some(told));

    let moved = "https://console.example/logout";
    let save = AppChange::Save { draft: with(moved) };
    let saved = browser.post(&replicas, &settings, &save).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(stored().await.as_deref(), Some(moved));
    let save = AppChange::Save { draft: with(" ") };
    let saved = browser.post(&replicas, &settings, &save).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(stored().await, None);
}

/// The crumb leads through the console to an app, named as its owner named it,
/// and on to its settings, named in lowercase like the console: an app's page
/// reads "developers / Console test", its settings "developers / Console test /
/// settings", the app linking its page.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn the_crumb_leads_through_the_app() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let registered = browser
        .post(
            &replicas,
            NEW,
            &registration(ClientKind::Public, "https://console.example/callback"),
        )
        .await;
    let overview = redirect(&registered).to_owned();
    let page = html(browser.visit(&replicas.a, &overview).await).await;
    assert!(
        page.contains(r#"<a href="/developers">developers</a>"#),
        "{page}"
    );
    assert!(page.contains("<b>Console test</b>"), "{page}");
    let id = app_id(&overview);
    let settings = developers::of(APP_SETTINGS, &id);
    let page = html(browser.visit(&replicas.a, &settings).await).await;
    assert!(
        page.contains(&format!(r#"<a href="{overview}">Console test</a>"#)),
        "{page}"
    );
    assert!(page.contains("<b>settings</b>"), "{page}");
}

/// An owner registers an API, which goes on to its page, where they define a
/// scope, let one of their apps request it and rename it; what a form cannot
/// take is said on the page. Another account finds the page missing, read or
/// posted to. Deleting the API goes back to the APIs, and its page is missing
/// from then on.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn resources_are_registered_changed_and_deleted() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let identifier = format!("https://{}.example/api", browser.user_id);
    let register = |identifier: &str| ResourcesChange::Register {
        identifier: identifier.to_owned(),
        display_name: "Notes API".into(),
    };
    let page = html(browser.visit(&replicas.a, RESOURCES).await).await;
    assert!(page.contains("You have no API yet."), "{page}");
    let refused = browser.post(&replicas, RESOURCES, &register("notes")).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let page = html(refused).await;
    assert!(
        page.contains(r#"API identifier: resource "notes" is not an absolute URL"#),
        "{page}"
    );

    let registered = browser
        .post(&replicas, RESOURCES, &register(&identifier))
        .await;
    assert_eq!(registered.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        cookie(&registered, BrowserCookie::Notice).0,
        "resource_registered"
    );
    let here = redirect(&registered).to_owned();
    let app = browser
        .register_app(&database, ClientKind::Public, "https://console.example")
        .await;
    for change in [
        ResourceChange::DefineScope {
            name: "notes:read".into(),
            description: "Read your notes".into(),
        },
        ResourceChange::Grant {
            client: app.to_string(),
            scopes: "notes:read".into(),
        },
        ResourceChange::Rename {
            display_name: "Notes".into(),
        },
    ] {
        let saved = browser.post(&replicas, &here, &change).await;
        assert_eq!(saved.status(), StatusCode::SEE_OTHER, "{change:?}");
        assert_eq!(redirect(&saved), here);
    }
    let page = html(browser.visit(&replicas.a, &here).await).await;
    for shown in ["Read your notes", app.as_str(), identifier.as_str()] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    let nobody = ResourceChange::Grant {
        client: "nobody".into(),
        scopes: String::new(),
    };
    let refused = browser.post(&replicas, &here, &nobody).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let page = html(refused).await;
    assert!(page.contains("No app has the client ID nobody."), "{page}");

    let stranger = Browser::new_account(&database).await;
    assert_missing(stranger.visit(&replicas.a, &here).await, "API").await;
    let delete = ResourceChange::Delete {};
    assert_missing(stranger.post(&replicas, &here, &delete).await, "API").await;

    let deleted = browser.post(&replicas, &here, &delete).await;
    assert_eq!(redirect(&deleted), RESOURCES);
    assert_eq!(
        cookie(&deleted, BrowserCookie::Notice).0,
        "resource_deleted"
    );
    assert_missing(browser.visit(&replicas.a, &here).await, "API").await;
}

/// An answer posted from a page read earlier applies only to the API that page
/// listed: once that API is deleted, another account's registered at the same
/// identifier, offering the same scopes, waits for an answer of its own.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn answers_apply_to_the_api_the_page_listed() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let source = format!("https://{}.example/api", browser.user_id);
    let register = ResourcesChange::Register {
        identifier: source.clone(),
        display_name: "Notes API".into(),
    };
    let registered = browser.post(&replicas, RESOURCES, &register).await;
    let here = redirect(&registered).to_owned();
    let define = ResourceChange::DefineScope {
        name: "notes:read".into(),
        description: "Read your notes".into(),
    };
    browser.post(&replicas, &here, &define).await;
    let id = here.rsplit('/').next().expect("ID").parse().expect("ID");
    let accepted = async || {
        let detail = database.resources().detail(id).await.expect("detail");
        let outgoing = detail.expect("source").outgoing;
        let accepted = outgoing.iter().map(|offer| offer.accepted);
        accepted.collect::<Vec<_>>()
    };
    let listed = async || {
        let page = html(browser.visit(&replicas.a, &here).await).await;
        value_after(&page, r#"name="target" value=""#).to_owned()
    };
    let answer = async |target: &str, accept: bool| {
        let mut fields = vec![
            ("action", "answer"),
            ("target", target),
            ("from_scope", "notes:read"),
            ("to_scope", "files:read"),
        ];
        fields.extend(accept.then_some(("accept", "on")));
        browser
            .submit(&replicas.b, &here, &fields, OWN_PAGE)
            .await
            .status()
    };

    let first = Browser::new_account(&database).await;
    let files = format!("https://{}.example/api", first.user_id);
    let deleted = first.offer_files(&database, &files, &source).await;
    let earlier = listed().await;
    change_resources(&database, async |resources| {
        resources.edit(deleted, ResourceEdit::Delete).await
    })
    .await
    .expect("delete");
    let second = Browser::new_account(&database).await;
    second.offer_files(&database, &files, &source).await;

    for accept in [true, false] {
        let status = answer(&earlier, accept).await;
        assert_eq!(accepted().await, [false], "accept: {accept}, {status}");
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let now = listed().await;
    for (accept, after) in [(true, vec![true]), (false, vec![])] {
        assert_eq!(answer(&now, accept).await, StatusCode::SEE_OTHER);
        assert_eq!(accepted().await, after);
    }
}

/// Without a reader for the analytics database, an app's Insights tab says
/// they aren't available.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn insights_say_when_they_are_off() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let id = browser
        .register_app(&database, ClientKind::Public, "https://insights.example")
        .await;
    let page = html(
        browser
            .visit(&replicas.a, &developers::of(APP_INSIGHTS, &id))
            .await,
    )
    .await;
    assert!(page.contains("Insights aren't available"), "{page}");
    assert!(
        page.contains(r#"aria-current="page">Insights</a>"#),
        "{page}"
    );
}

/// Inserts `count` copies of `row` into `table`, recorded `at`, as `owner`.
async fn seed(
    owner: &Store,
    at: chrono::DateTime<Utc>,
    table: &'static str,
    count: usize,
    mut row: serde_json::Value,
) {
    row["time"] = at.format("%Y-%m-%d %H:%M:%S%.3f").to_string().into();
    let rows = vec![row.to_string(); count].join("\n");
    owner.insert_rows(table, rows).await.expect("seeded");
}

/// What an app's Insights show of `step`, reached as often as `counts` say
/// on the days starting then, under `noise`.
fn shown(
    noise: &Noise,
    id: &ClientId,
    step: AuthorizationStepKind,
    counts: &[(i64, u32)],
) -> String {
    let days: Vec<DayOfStep> = counts
        .iter()
        .map(|&(day, count)| DayOfStep { day, step, count })
        .collect();
    match noise
        .floored(id, &days)
        .into_iter()
        .find(|(seen, _)| *seen == step)
    {
        Some((_, Floored::About(count))) => format!("About {count}"),
        _ => "Too few to show".to_owned(),
    }
}

/// An app's Insights count its own sign-ins and tokens alone, over whole days
/// whose rows are all in: each day's steps moved by their noise, then
/// rounded; the current day's steps wait.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL and TEST_ANALYTICS_URL: run `just db test`"]
async fn insights_chart_an_apps_own_analytics_floored() {
    let owner = Store::test();
    let reader = owner.as_user("insights_reader", "reader-password");
    owner
        .migrate(crate::cli::ANALYTICS_TABLES, None, Some(&reader))
        .await
        .expect("migrated");
    let mut config = AuthConfig::test(&AUTH_ORIGIN.parse().expect("auth origin"));
    let noise = config.oidc.digest_keys.insights_noise();
    config.analytics = Some(reader);
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let id = browser
        .register_app(&database, ClientKind::Public, "https://insights.example")
        .await;
    let now = Utc::now();
    let until = AppInsights::until(now);
    let (newest, older) = (until - DAY, until - 2 * DAY);
    let noon = |day: i64| chrono::DateTime::from_timestamp(day + DAY / 2, 0).expect("a day");
    let step = |client: &str, step: &str| serde_json::json!({"client": client, "step": step});
    let token = serde_json::json!({"grant_type": "authorization_code", "client": id.as_str(),
        "id_token": true, "refresh_token": false});
    for (at, table, count, row) in [
        (
            noon(newest),
            "authorization_steps",
            6,
            step(id.as_str(), "requested"),
        ),
        (
            noon(older),
            "authorization_steps",
            4,
            step(id.as_str(), "requested"),
        ),
        (
            noon(newest),
            "authorization_steps",
            5,
            step(id.as_str(), "authorized"),
        ),
        (
            noon(newest),
            "authorization_steps",
            2,
            step(id.as_str(), "denied"),
        ),
        (now, "authorization_steps", 10, step(id.as_str(), "consent")),
        (
            noon(newest),
            "authorization_steps",
            50,
            step("c_another_app", "requested"),
        ),
        (noon(newest), "tokens_issued", 3, token),
    ] {
        seed(&owner, at, table, count, row).await;
    }
    let replicas = Replicas::of(&config).await;
    let page = html(
        browser
            .visit(&replicas.a, &developers::of(APP_INSIGHTS, &id))
            .await,
    )
    .await;
    if AppInsights::until(Utc::now()) != until {
        return;
    }
    let day = noon(newest).format("%b %-d");
    for (step, name, counts) in [
        (
            AuthorizationStepKind::Requested,
            "Requested",
            &[(newest, 6), (older, 4)][..],
        ),
        (
            AuthorizationStepKind::Authorized,
            "Authorized",
            &[(newest, 5)],
        ),
        (AuthorizationStepKind::Denied, "Denied", &[(newest, 2)]),
        (AuthorizationStepKind::Consent, "Consent page", &[]),
    ] {
        let row = format!(
            r#"<th scope="row">{name}</th><td>{}</td>"#,
            shown(&noise, &id, step, counts)
        );
        assert!(page.contains(&row), "{row} in {page}");
    }
    let tokens = format!(r#"<th scope="row">{day}</th><td>3</td><td>0</td>"#);
    assert!(page.contains(&tokens), "{tokens} in {page}");
    assert!(!page.contains("For your app itself"), "{page}");
    assert!(
        !page.contains("About 50") && !page.contains("About 55"),
        "{page}"
    );
}

/// An app's Insights count a device's tokens as sign-ins, and chart the tokens
/// an app registered to get them got for itself apart, from its first day, and
/// as long as the 30 days hold some once it no longer is.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL and TEST_ANALYTICS_URL: run `just db test`"]
async fn insights_count_device_tokens_as_sign_ins_and_own_tokens_apart() {
    let owner = Store::test();
    let reader = owner.as_user("insights_tokens_reader", "reader-password");
    owner
        .migrate(crate::cli::ANALYTICS_TABLES, None, Some(&reader))
        .await
        .expect("migrated");
    let mut config = AuthConfig::test(&AUTH_ORIGIN.parse().expect("auth origin"));
    config.analytics = Some(reader);
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let app = own_tokens_app(&browser, &database).await;
    let fresh = own_tokens_app(&browser, &database).await;
    let former = browser
        .register_app(&database, ClientKind::Public, "https://former.example")
        .await;
    let until = AppInsights::until(Utc::now());
    let noon = chrono::DateTime::from_timestamp(until - DAY / 2, 0).expect("a day");
    for (client, grant, count) in [
        (&app, GrantType::AuthorizationCode, 3),
        (&app, GrantType::DeviceCode, 2),
        (&app, GrantType::ClientCredentials, 4),
        (&former, GrantType::ClientCredentials, 1),
    ] {
        let row = serde_json::json!({"grant_type": grant.as_str(), "client": client.as_str(),
            "id_token": false, "refresh_token": false});
        seed(&owner, noon, "tokens_issued", count, row).await;
    }
    let replicas = Replicas::of(&config).await;
    let insights = developers::of(APP_INSIGHTS, &app);
    let page = html(browser.visit(&replicas.a, &insights).await).await;
    if AppInsights::until(Utc::now()) != until {
        return;
    }
    let day = noon.format("%b %-d");
    let row = format!(r#"<th scope="row">{day}</th><td>5</td><td>0</td><td>4</td></tr>"#);
    assert!(page.contains(&row), "{row} in {page}");
    for (app, count) in [(former, 1), (fresh, 0)] {
        let insights = developers::of(APP_INSIGHTS, &app);
        let page = html(browser.visit(&replicas.a, &insights).await).await;
        let own = format!(r#"<th scope="row">{day}</th><td>0</td><td>0</td><td>{count}</td></tr>"#);
        assert!(page.contains(&own), "{own} in {page}");
    }
}

/// Registers a confidential app for `browser`'s account that also gets tokens
/// for itself, and returns its ID.
async fn own_tokens_app(browser: &Browser, database: &Database) -> ClientId {
    let mut settings = ClientSettings::test("https://insights.example");
    settings.grant_types.push(GrantType::ClientCredentials);
    let new = NewClient {
        kind: ClientKind::Confidential,
        settings,
    };
    let (app, _) = AccountService::new(database.clone())
        .create_client(&browser.owner(database).await, new)
        .await
        .expect("app registered");
    app.id
}

/// When ClickHouse refuses auth's reader, an app's Insights say they couldn't
/// be read, and its other pages work.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL and TEST_ANALYTICS_URL: run `just db test`"]
async fn insights_say_when_analytics_refuse() {
    let mut config = AuthConfig::test(&AUTH_ORIGIN.parse().expect("auth origin"));
    config.analytics = Some(Store::test().as_user("nobody_provisioned", "no-password"));
    let replicas = Replicas::of(&config).await;
    let database = Replicas::database().await;
    let browser = Browser::new_account(&database).await;
    let id = browser
        .register_app(&database, ClientKind::Public, "https://insights.example")
        .await;
    let page = html(
        browser
            .visit(&replicas.a, &developers::of(APP_INSIGHTS, &id))
            .await,
    )
    .await;
    assert!(page.contains("Insights couldn't be read"), "{page}");
    let overview = browser.visit(&replicas.a, &developers::of(APP, &id)).await;
    assert_eq!(overview.status(), StatusCode::OK);
}

/// The developer console shows a new token once to its confirmed owner.
/// Another account cannot list or revoke it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn registration_tokens_belong_to_the_confirmed_owner() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let owner = Browser::new_account(&database).await;
    let other = Browser::new_account(&database).await;
    let social =
        Browser::sign_in_with(&database, owner.user_id, AuthenticationMethod::Federation).await;
    let page = developers::TOKENS;
    let create = async |browser: &Browser| {
        browser
            .submit(
                &replicas.a,
                page,
                &[
                    ("action", "create"),
                    ("label", "Calendar provisioning"),
                    ("expires", "90d"),
                    ("uses", "2"),
                ],
                OWN_PAGE,
            )
            .await
    };
    assert_eq!(create(&social).await.status(), StatusCode::FORBIDDEN);
    let response = create(&owner).await;
    assert_unstored(&response);
    let revealed = html(response).await;
    let token = value_after(&revealed, r#"<code id="registration-token">"#);
    assert!(token.starts_with("pqit_"));
    let listed = html(owner.visit(&replicas.b, page).await).await;
    assert!(!listed.contains("data-passkey-confirm"));
    assert!(
        html(social.visit(&replicas.b, page).await)
            .await
            .contains("data-passkey-confirm")
    );
    assert!(listed.contains("<strong>Calendar provisioning</strong>") && !listed.contains(token));
    assert!(
        !html(other.visit(&replicas.a, page).await)
            .await
            .contains("<strong>Calendar provisioning</strong>")
    );
    let digest = sourceorigin_crypto::Digest::sha256(token.as_bytes());
    let lookup = async || {
        database
            .oidc()
            .initial_token(digest.as_bytes())
            .await
            .expect("lookup")
    };
    let (id, account) = lookup().await.expect("issued");
    assert_eq!(account, Some(owner.user_id));
    let revoke = sourceorigin_ui::TokenChange::Revoke { id };
    assert_eq!(
        other.post(&replicas, page, &revoke).await.status(),
        StatusCode::NOT_FOUND
    );
    assert!(lookup().await.is_some());
    assert_eq!(
        owner.post(&replicas, page, &revoke).await.status(),
        StatusCode::SEE_OTHER
    );
    assert!(lookup().await.is_none());
}

/// Each owner's page names the other API's owner by their handle, and holds
/// neither their account's ID nor a link to it, in an attribute either.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_delegation_shows_the_other_owner_only_by_handle() {
    let replicas = Replicas::new().await;
    let database = Replicas::database().await;
    let [notes, files] = [(); 2].map(|()| format!("https://{}.example/api", ResourceId::new()));
    let source = Browser::new_account(&database).await;
    let register = ResourcesChange::Register {
        identifier: notes.clone(),
        display_name: "Notes API".into(),
    };
    let registered = source.post(&replicas, RESOURCES, &register).await;
    let source_page = redirect(&registered).to_owned();
    let define = ResourceChange::DefineScope {
        name: "notes:read".into(),
        description: "Read your notes".into(),
    };
    source.post(&replicas, &source_page, &define).await;
    let target = Browser::new_account(&database).await;
    let id = target.offer_files(&database, &files, &notes).await;
    let target_page = format!("{RESOURCES}/{id}");
    for (viewer, page, other) in [
        (&source, source_page, &target),
        (&target, target_page, &source),
    ] {
        let user = database.users().find_by_id(other.user_id).await;
        let handle = user.expect("user").expect("the other owner").handle;
        let shown = html(viewer.visit(&replicas.a, &page).await).await;
        let manager = format!("<dd><bdi>@{handle}</bdi></dd>");
        assert!(shown.contains(&manager), "{shown}");
        assert!(shown.contains(&format!("managed by @{handle}")), "{shown}");
        assert!(!shown.contains(&other.user_id.to_string()), "{shown}");
        assert!(!shown.contains("/users/"), "{shown}");
    }
}
