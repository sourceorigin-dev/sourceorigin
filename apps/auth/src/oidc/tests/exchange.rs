//! Delegated access through the token endpoint and live introspection.

use super::*;
use crate::{
    resources::ResourceEdit,
    tests::{api, change_resources, sign_out},
};
use sourceorigin_common::{
    ResourceId,
    events::GrantEvent,
    protocol::{oauth::ACCESS_TOKEN_TYPE, resource::ResourceIdentifier},
};

/// A registered API and its own confidential client.
struct Api {
    /// The resource's stable key.
    id: ResourceId,
    /// Its audience.
    uri: ResourceIdentifier,
    /// The client the API authenticates as.
    client: Flow,
}

impl Api {
    /// Registers an API the app can call directly, with an independent exchange client.
    async fn new(app: &Flow) -> Self {
        let client = Flow::service().await;
        let (id, uri) = api(&app.app.database, &app.client.id, "notes:read notes:write").await;
        let api = Self { id, uri, client };
        api.edit(ResourceEdit::Bind(Some(api.client.client.id.clone())))
            .await;
        api
    }

    /// Changes the API through its owner's registry.
    async fn edit(&self, edit: ResourceEdit) {
        change_resources(&self.client.app.database, async |resources| {
            resources.edit(self.id, edit).await
        })
        .await
        .expect("edit resource");
    }

    /// Adds the given mapping at this target.
    async fn allow(&self, from: &Self, source: &str, target: &str) {
        self.edit(
            ResourceEdit::delegate(from.uri.as_str(), source, target, false).expect("mapping"),
        )
        .await;
    }

    /// The introspection response to this API for a token.
    async fn inspect(&self, app: &Flow, tokens: &Value) -> Value {
        let fields = [("token", tokens["access_token"].as_str().expect("token"))];
        let response = app
            .request(
                Method::POST,
                routes::oidc::INTROSPECT,
                &fields,
                self.client.basic.as_deref(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        json(response).await
    }
}

impl Flow {
    /// Requests an exchange as `client` for `target` at the original issuer, with the
    /// `extra` fields. `subject_token_type` defaults to the access token type.
    async fn delegate(
        &self,
        client: &Self,
        token: &Value,
        target: &Api,
        extra: &[(&str, &str)],
    ) -> Value {
        let mut fields = vec![
            ("grant_type", GrantType::TokenExchange.as_str()),
            ("client_id", client.client.id.as_str()),
            (
                "subject_token",
                token["access_token"].as_str().expect("token"),
            ),
            ("resource", target.uri.as_str()),
        ];
        if extra.iter().all(|(name, _)| *name != "subject_token_type") {
            fields.push(("subject_token_type", ACCESS_TOKEN_TYPE));
        }
        fields.extend_from_slice(extra);
        json(
            self.request(
                Method::POST,
                routes::oidc::TOKEN,
                &fields,
                client.basic.as_deref(),
            )
            .await,
        )
        .await
    }
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn delegated_tokens_follow_the_user_and_original_grant() {
    let app = Flow::new(false, false).await;
    let first = Api::new(&app).await;
    let second = Api::new(&app).await;
    let third = Api::new(&app).await;
    first.allow(&second, "notes:read", "notes:read").await;
    third.allow(&second, "notes:read", "notes:read").await;
    second.allow(&first, "notes:read", "notes:read").await;
    second.allow(&first, "notes:read", "notes:write").await;
    let original = app
        .tokens_for(
            first.uri.as_str(),
            "openid profile offline_access notes:read",
        )
        .await;
    let reach = async || {
        let apps = app.app.database.oidc().list_apps(app.user_id).await;
        let mut reach: Vec<_> = apps.expect("connected apps")[0].resources[0]
            .delegations
            .iter()
            .map(|scope| (scope.target.clone(), scope.to_scope.clone()))
            .collect();
        reach.sort();
        reach
    };
    let mut expected = vec![
        (second.uri.as_str().to_owned(), "notes:read".to_owned()),
        (second.uri.as_str().to_owned(), "notes:write".to_owned()),
        (first.uri.as_str().to_owned(), "notes:read".to_owned()),
        (third.uri.as_str().to_owned(), "notes:read".to_owned()),
    ];
    expected.sort();
    assert_eq!(reach().await, expected);
    let grant = |scopes| ResourceEdit::grant(app.client.id.as_str(), scopes).expect("grant");
    for (cut, restore) in [
        (
            ResourceEdit::Bind(None),
            ResourceEdit::Bind(Some(first.client.client.id.clone())),
        ),
        (grant("notes:write"), grant("notes:read notes:write")),
    ] {
        first.edit(cut).await;
        assert_eq!(reach().await, Vec::<(String, String)>::new());
        first.edit(restore).await;
    }
    let subject = first.inspect(&app, &original).await;
    assert_eq!(subject["active"], true);
    assert_eq!(
        second.inspect(&app, &original).await,
        json!({"active": false})
    );
    let one = app
        .delegate(
            &first.client,
            &original,
            &second,
            &[("scope", "notes:read")],
        )
        .await;
    assert_eq!(one["issued_token_type"], ACCESS_TOKEN_TYPE, "{one}");
    assert_eq!(one["scope"], "notes:read");
    assert!(one.get("id_token").is_none() && one.get("refresh_token").is_none());
    let claims = second.inspect(&app, &one).await;
    assert_eq!(claims["sub"], app.user_id.to_string());
    assert_eq!(claims["aud"], second.uri.as_str());
    assert_eq!(claims["client_id"], first.client.client.id.as_str());
    assert_eq!(claims["grant_client_id"], app.client.id.as_str());
    assert_eq!(claims["grant_aud"], first.uri.as_str());
    assert_ne!(claims["jti"], subject["jti"]);
    assert!(claims.get("name").is_none());
    for name in [
        "sid",
        "auth_time",
        "amr",
        "acr",
        "grant_gen",
        "grant_family",
        "exp",
    ] {
        assert_eq!(claims[name], subject[name], "{name}");
        assert!(!claims[name].is_null(), "{name}");
    }
    let two = app.delegate(&second.client, &one, &first, &[]).await;
    let actor = json!({"sub": second.client.client.id, "act": {"sub": first.client.client.id}});
    assert_eq!(first.inspect(&app, &two).await["act"], actor);
    assert!(
        matches!(&app.events().await[0], DomainEvent::Grant(GrantEvent::Exchanged { source, target, .. })
        if source == second.uri.as_str() && target == first.uri.as_str())
    );
    let three = app.delegate(&first.client, &two, &second, &[]).await;
    assert_eq!(three["scope"], "notes:read notes:write");
    let four = app.delegate(&second.client, &three, &first, &[]).await;
    assert_eq!(four["error"], "invalid_request");
    let onward = app.delegate(&second.client, &one, &third, &[]).await;
    assert_eq!(third.inspect(&app, &onward).await["active"], true);
    for enabled in [false, true] {
        app.app
            .database
            .oidc()
            .set_client_enabled(&first.client.client.id, enabled)
            .await
            .expect("toggle the first actor");
        assert_eq!(third.inspect(&app, &onward).await["active"], enabled);
    }

    crate::account::AccountService::new(app.app.database.clone())
        .remove_app(
            &crate::account::Subject::from(app.owner().await),
            &app.client.id,
        )
        .await
        .expect("remove app");
    let renewed = app
        .tokens_for(first.uri.as_str(), "openid notes:read")
        .await;
    assert_ne!(
        first.inspect(&app, &renewed).await["grant_gen"],
        subject["grant_gen"]
    );
    assert_eq!(second.inspect(&app, &three).await, json!({"active": false}));
    assert_eq!(
        app.delegate(&first.client, &original, &second, &[]).await["error"],
        "invalid_grant"
    );
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn exchange_rejects_wrong_clients_scopes_and_ended_sessions() {
    let app = Flow::new(false, true).await;
    let source = Api::new(&app).await;
    let target = Api::new(&app).await;
    let original = app
        .tokens_for(source.uri.as_str(), "openid notes:read")
        .await;
    let exchange = async |client: &Flow, fields: &[(&str, &str)]| {
        app.delegate(client, &original, &target, fields).await
    };
    let actor = &source.client;
    assert_eq!(exchange(&app, &[]).await["error"], "unauthorized_client");
    assert_eq!(
        exchange(&Flow::new(true, false).await, &[]).await["error"],
        "unauthorized_client"
    );
    assert_eq!(
        exchange(&target.client, &[]).await["error"],
        "invalid_grant"
    );
    assert_eq!(exchange(actor, &[]).await["error"], "invalid_scope");
    target.allow(&source, "notes:write", "notes:write").await;
    assert_eq!(exchange(actor, &[]).await["error"], "invalid_scope");
    target.allow(&source, "notes:read", "notes:read").await;
    app.app
        .database
        .oidc()
        .save_consent(
            app.user_id,
            &app.client.id,
            source.uri.as_str(),
            &["openid".into()],
        )
        .await
        .expect("separate explicit approval");
    assert_eq!(source.inspect(&app, &original).await["active"], true);
    let connected = async || {
        let apps = app
            .app
            .database
            .oidc()
            .list_apps(app.user_id)
            .await
            .expect("connected apps");
        apps[0].resources[0].delegations.clone()
    };
    let visible = connected().await;
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].target, target.uri.as_str());
    assert_eq!(visible[0].to_scope, "notes:read");
    let id_token = "urn:ietf:params:oauth:token-type:id_token";
    let faults = [
        ("subject_token_type", id_token),
        ("requested_token_type", id_token),
        ("audience", target.uri.as_str()),
        ("actor_token", "x"),
        ("actor_token_type", ACCESS_TOKEN_TYPE),
    ];
    for sent in faults.chunks(1).chain([&faults[..]]) {
        let refused = exchange(actor, sent).await;
        assert_eq!(refused["error"], "invalid_request");
        let description = refused["error_description"].as_str().expect("description");
        assert!(
            description.starts_with(&format!("{} ", sent[0].0)),
            "{sent:?}: {description}"
        );
    }
    assert_eq!(
        exchange(actor, &[("resource", target.uri.as_str())]).await["error"],
        "invalid_request"
    );
    for scope in ["", "notes:write", "notes:read notes:write", "openid"] {
        assert_eq!(
            exchange(actor, &[("scope", scope)]).await["error"],
            "invalid_scope"
        );
    }
    target
        .edit(ResourceEdit::Sensitivity(
            "notes:read".parse().expect("scope"),
            true,
        ))
        .await;
    assert_eq!(exchange(actor, &[]).await["error"], "invalid_scope");
    assert_eq!(connected().await, []);
    target
        .edit(ResourceEdit::Sensitivity(
            "notes:read".parse().expect("scope"),
            false,
        ))
        .await;
    assert_eq!(exchange(actor, &[]).await["scope"], "notes:read");
    target
        .edit(
            ResourceEdit::delegate(source.uri.as_str(), "notes:read", "notes:read", true)
                .expect("mapping"),
        )
        .await;
    assert_eq!(exchange(actor, &[]).await["error"], "invalid_scope");
    target.allow(&source, "notes:read", "notes:read").await;
    let mut tx = app.app.database.begin().await.expect("transaction");
    sign_out(&mut tx, app.user_id, app.owner().await.session_id())
        .await
        .expect("revoke session");
    tx.commit().await.expect("commit");
    assert_eq!(exchange(actor, &[]).await["error"], "invalid_grant");
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn sdk_exchanges_for_another_audience_until_family_revocation() {
    use sourceorigin_auth::{BearerToken, RefreshToken, Resource, Scopes, Subject};
    let (app, issuer) = sdk_client::discovered().await;
    let source = Api::new(&app).await;
    let target = Api::new(&app).await;
    target.allow(&source, "notes:read", "notes:write").await;
    let original = app
        .tokens_for(source.uri.as_str(), "openid offline_access notes:read")
        .await;
    let token = BearerToken::new(original["access_token"].as_str().expect("access").into());
    let refresh = RefreshToken::new(original["refresh_token"].as_str().expect("refresh").into());
    let api_client = |api: &Api| {
        issuer.api_client(
            api.client.client.id.clone(),
            api.client.secret.clone().expect("confidential").into(),
        )
    };
    let actor = api_client(&source);
    let recipient = api_client(&target);
    let audience = Resource::new(target.uri.as_str()).expect("target");
    let delegated = actor
        .exchange_token(&token, &audience, None)
        .await
        .expect("exchange")
        .access_token;
    let validator = issuer.resource(audience);
    validator
        .validate::<Scopes>(token.expose())
        .await
        .expect_err("the incoming token belongs to the source API");
    let access = validator
        .validate::<Scopes>(delegated.expose())
        .await
        .expect("validate");
    assert_eq!(access.subject(), &Subject::User(app.user_id));
    assert_eq!(
        access.actor().expect("actor").sub,
        source.client.client.id.as_str()
    );
    assert!(access.scopes().contains("notes:write"));
    assert!(recipient.is_active(&delegated).await.expect("inspect"));
    app.sdk_client(&issuer)
        .revoke(&refresh)
        .await
        .expect("revoke");
    assert!(!recipient.is_active(&delegated).await.expect("inspect"));
    assert_eq!(
        app.delegate(&source.client, &original, &target, &[]).await["error"],
        "invalid_grant"
    );
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn exchange_requires_a_current_user_access_token() {
    use sourceorigin_common::protocol::claims::AccessTokenClaims;
    let app = Flow::service().await;
    let source = Api::new(&app).await;
    let target = Api::new(&app).await;
    target.allow(&source, "notes:read", "notes:write").await;
    let tokens = app
        .tokens_for(source.uri.as_str(), "openid notes:read")
        .await;
    let keys = app.app.keys.current().expect("issuer keys");
    let mut claims: AccessTokenClaims<Value> = keys
        .verify(
            tokens["access_token"].as_str().expect("token"),
            &app.app.issuer,
            Utc::now(),
        )
        .expect("signed user token");
    claims.exp = Utc::now() - chrono::Duration::minutes(1);
    let expired = keys
        .sign(TokenType::Access, &claims)
        .expect("expired token");
    let service = json(
        app.request(
            Method::POST,
            routes::oidc::TOKEN,
            &[
                ("grant_type", GrantType::ClientCredentials.as_str()),
                ("resource", source.uri.as_str()),
            ],
            app.basic.as_deref(),
        )
        .await,
    )
    .await;
    assert_eq!(source.inspect(&app, &service).await["active"], true);
    for token in [
        json!({"access_token": expired}),
        json!({"access_token": tokens["id_token"]}),
        service,
    ] {
        assert_eq!(
            app.delegate(&source.client, &token, &target, &[]).await["error"],
            "invalid_grant"
        );
    }

    let delegated = app.delegate(&source.client, &tokens, &target, &[]).await;
    assert_eq!(target.inspect(&app, &delegated).await["active"], true);
    app.app
        .database
        .sessions()
        .expire(app.owner().await.session_id())
        .await
        .expect("expire grant session");
    assert_eq!(
        target.inspect(&app, &delegated).await,
        json!({"active": false})
    );
    assert_eq!(
        app.delegate(&source.client, &tokens, &target, &[]).await["error"],
        "invalid_grant"
    );
}

#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn untrusting_an_app_ends_only_its_implicit_grants() {
    let app = Flow::new(false, true).await;
    let source = Api::new(&app).await;
    let scopes = "openid offline_access notes:read";
    let trust = async |trusted| {
        let registration = ClientRegistration {
            trusted,
            ..app.client.clone()
        };
        let mut oidc = app.app.database.oidc();
        oidc.update_client(&registration).await.expect("trust");
    };
    let offline = async || {
        let apps = app.app.database.oidc().list_apps(app.user_id).await;
        let apps = apps.expect("connected apps");
        apps.iter().map(|listed| listed.offline).collect::<Vec<_>>()
    };
    let approve = async |scopes: &[&str]| {
        let scopes: Vec<String> = scopes.iter().map(|&scope| scope.to_owned()).collect();
        let mut oidc = app.app.database.oidc();
        oidc.save_consent(app.user_id, &app.client.id, source.uri.as_str(), &scopes)
            .await
            .expect("explicit approval");
    };
    let implicit = app.tokens_for(source.uri.as_str(), scopes).await;
    assert_eq!(offline().await, [true]);
    trust(false).await;
    assert_eq!(source.inspect(&app, &implicit).await["active"], false);
    assert_eq!(offline().await, Vec::<bool>::new());

    approve(&["openid", "notes:read"]).await;
    assert_eq!(offline().await, [false]);
    approve(&["offline_access"]).await;
    trust(true).await;
    assert_eq!(source.inspect(&app, &implicit).await["active"], false);
    let explicit = app.tokens_for(source.uri.as_str(), scopes).await;
    trust(false).await;
    assert_eq!(source.inspect(&app, &explicit).await["active"], true);
    assert_eq!(offline().await, [true]);
}
