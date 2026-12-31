//! Dynamic client registration (RFC 7591) and its management (RFC 7592).

use super::*;
use crate::{
    ClientRegistryError,
    clients::PolicyBreach,
    resources::{ResourceEdit, ResourceRegistryError},
};
use sourceorigin_common::{
    ClientId,
    clients::{CreatedVia, OpenRegistrationLimit, RegistrationPolicy},
    events::ClientEvent,
};

/// An OIDC application whose registration endpoint is open, or not.
struct Registrar {
    /// The application, for its database.
    app: OidcApplication,
    /// Its routes.
    router: Router,
}

impl Registrar {
    /// The provider at [`AUTH_ORIGIN`], with open registration `open`.
    async fn new(open: bool) -> Self {
        let origin: Origin = AUTH_ORIGIN.parse().expect("issuer");
        let app = OidcApplication::new(
            Replicas::database().await,
            &OidcConfig {
                open_registration: open,
                ..AuthConfig::test(&origin).oidc
            },
            SigningKeys::new(SigningKeySet::single(
                Rs256Key::generate("registration").expect("RSA signing key"),
            )),
        )
        .expect("OIDC application");
        Self {
            router: app.clone().routes(),
            app,
        }
    }

    /// Sends `body` to `uri` with `method`, with `token` as Bearer credentials.
    async fn send(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Body>,
    ) -> Response {
        let mut request = Request::builder()
            .extension(RequestContext::TEST)
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let request = request
            .body(body.unwrap_or_default())
            .expect("registration request");
        self.router
            .clone()
            .oneshot(request)
            .await
            .expect("dispatch")
    }

    /// Registers `metadata`, answering its status and body.
    async fn register(&self, metadata: &Value) -> (StatusCode, Value) {
        let body = Body::from(metadata.to_string());
        let response = (self.send(Method::POST, routes::oidc::REGISTER, None, Some(body))).await;
        (response.status(), json(response).await)
    }

    /// Sends `method` to the configuration `registered` names, with its token and
    /// `metadata`, answering the status and body, if any.
    async fn manage(
        &self,
        method: Method,
        registered: &Value,
        metadata: Option<&Value>,
    ) -> (StatusCode, Value) {
        let uri = Url::parse(registered["registration_client_uri"].as_str().expect("URI"))
            .expect("registration client URI");
        let token = registered["registration_access_token"].as_str();
        let body = metadata.map(|metadata| Body::from(metadata.to_string()));
        let response = self.send(method, uri.path(), token, body).await;
        crate::tests::reply(response).await
    }
}

/// A public client's metadata, calling back to `https://dcr.example/callback`.
fn public() -> Value {
    json!({
        "client_name": "Notes CLI",
        "redirect_uris": ["https://dcr.example/callback"],
        "token_endpoint_auth_method": "none",
        "software_statement": "ignored",
    })
}

/// In open mode, a public client registers itself with an ID auth chooses, is
/// advertised in discovery, and then reads, replaces and deletes its
/// registration. Reads keep the registration access token. An update replaces it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn clients_register_and_manage_themselves() {
    let registrar = Registrar::new(true).await;
    let discovery = (registrar.send(Method::GET, routes::oidc::DISCOVERY, None, None)).await;
    assert_eq!(
        json(discovery).await["registration_endpoint"],
        format!("{AUTH_ORIGIN}{}", routes::oidc::REGISTER)
    );
    let (status, registered) = registrar.register(&public()).await;
    assert_eq!(status, StatusCode::CREATED, "{registered}");
    let id: ClientId = registered["client_id"]
        .as_str()
        .expect("ID")
        .parse()
        .expect("ID");
    assert_eq!(registered["token_endpoint_auth_method"], "none");
    assert_eq!(registered["grant_types"], json!(["authorization_code"]));
    assert_eq!(registered["response_types"], json!(["code"]));
    assert_eq!(registered["scope"], "openid profile email");
    assert!(registered.get("client_secret").is_none());
    let database = &registrar.app.database;
    let mut oidc = database.oidc();
    let stored = oidc
        .find_client(id.as_str())
        .await
        .expect("find")
        .expect("client");
    assert_eq!(stored.registration_policy, RegistrationPolicy::Open);
    assert_eq!(stored.owner_id, None);
    assert_eq!(stored.created_via, CreatedVia::Registration);
    assert_eq!(stored.registration_token_id, None);

    let (status, body) = registrar.manage(Method::HEAD, &registered, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Value::Null);
    let (status, read) = registrar.manage(Method::GET, &registered, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read, registered);

    let mut renamed = public();
    renamed["client_id"] = json!(id);
    renamed["client_name"] = json!("Notes");
    let (status, updated) = registrar.manage(Method::PUT, &read, Some(&renamed)).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["client_name"], "Notes");
    let (status, refused) = registrar.manage(Method::GET, &registered, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused["error"], OAuthCode::InvalidToken.as_str());
    let (status, _) = registrar.manage(Method::HEAD, &registered, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = registrar.manage(Method::DELETE, &updated, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let deleted = oidc
        .find_client(id.as_str())
        .await
        .expect("find")
        .expect("tombstone");
    assert!(deleted.deleted_at.is_some());
    let (status, _) = registrar.manage(Method::GET, &updated, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Revoking a client's registration access token refuses it with `invalid_token`
/// on every request, while the client signs users in, refreshes and keeps its
/// secret, and another client's token still works. Revoking again is refused and
/// records nothing.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_revoked_token_manages_nothing_and_its_client_keeps_working() {
    let registrar = Registrar::new(true).await;
    let database = &registrar.app.database;
    let flow = Flow::new(true, false).await;
    let id = &flow.client.id;
    let token = crate::tests::change(database, async |clients| {
        clients.issue_registration_token(id).await
    })
    .await
    .expect("token");
    let managed = json!({
        "registration_client_uri": format!("{AUTH_ORIGIN}{}", routes::oidc::registration(id)),
        "registration_access_token": token.expose(),
    });
    let (status, read) = registrar.manage(Method::GET, &managed, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    let (_, other) = registrar.register(&public()).await;
    let code = flow.code(REFRESH_SCOPES).await;
    let issued = flow
        .exchange(&code, Flow::verifier(), flow.basic.as_deref())
        .await;
    let issued = json(issued).await;
    let before = (database.oidc().find_client(id.as_str()).await)
        .expect("find")
        .expect("client");

    let revoke = async || {
        crate::tests::change(database, async |clients| {
            clients.revoke_registration_access(id).await
        })
        .await
    };
    revoke().await.expect("revoke");
    assert!(matches!(
        revoke().await,
        Err(ClientRegistryError::NoRegistrationAccess(_))
    ));
    let history = database.events().history_for_client(id, 10).await;
    let revocations = (history.expect("history").iter())
        .filter(|stored| {
            matches!(
                stored.event.known(),
                Some(DomainEvent::Client(
                    ClientEvent::RegistrationAccessRevoked { .. }
                ))
            )
        })
        .count();
    assert_eq!(revocations, 1);

    for (method, metadata) in [
        (Method::GET, None),
        (Method::PUT, Some(&read)),
        (Method::DELETE, None),
    ] {
        let (status, body) = registrar.manage(method.clone(), &managed, metadata).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method}");
        assert_eq!(body["error"], OAuthCode::InvalidToken.as_str(), "{method}");
    }
    let after = (database.oidc().find_client(id.as_str()).await)
        .expect("find")
        .expect("client");
    assert_eq!(
        after,
        StoredOidcClient {
            last_used_at: after.last_used_at,
            ..before
        }
    );
    let refreshed = issued["refresh_token"].as_str().expect("refresh token");
    assert_eq!(flow.refresh(refreshed).await.status(), StatusCode::OK);
    let code = flow.code(REFRESH_SCOPES).await;
    let signed_in = flow
        .exchange(&code, Flow::verifier(), flow.basic.as_deref())
        .await;
    assert_eq!(signed_in.status(), StatusCode::OK);
    let (status, _) = registrar.manage(Method::GET, &other, None).await;
    assert_eq!(status, StatusCode::OK);
}

/// An update and a revocation of the same client run one at a time, whichever
/// comes first: the update is refused after the revocation, and the token it
/// issued before is revoked, so no token outlives the revocation.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn no_update_hands_out_a_token_past_a_revocation() {
    let registrar = Registrar::new(true).await;
    let database = &registrar.app.database;
    for (update_first, updated) in [(true, StatusCode::OK), (false, StatusCode::UNAUTHORIZED)] {
        let (_, registered) = registrar.register(&public()).await;
        let id: ClientId = (registered["client_id"].as_str().expect("ID"))
            .parse()
            .expect("ID");
        let mut holder = database.begin().await.expect("transaction");
        holder.oidc().lock_client(&id).await.expect("lock");
        let turn = tokio::sync::Notify::new();
        let update = async {
            if !update_first {
                turn.notified().await;
            }
            registrar
                .manage(Method::PUT, &registered, Some(&registered))
                .await
        };
        let revoke = async {
            if update_first {
                turn.notified().await;
            }
            crate::tests::change(database, async |clients| {
                clients.revoke_registration_access(&id).await
            })
            .await
        };
        let ((status, body), revoked, ()) = tokio::join!(update, revoke, async {
            holder.until_blocked(1).await;
            turn.notify_one();
            holder.until_blocked(2).await;
            holder.commit().await.expect("release");
        });
        assert_eq!(status, updated, "{body}");
        revoked.expect("revoke");
        let stored = database.oidc().registration_token(id.as_str()).await;
        assert_eq!(stored.expect("digest"), None, "{update_first}");
    }
}

/// An openly registered client is public, without refresh tokens or scopes
/// beyond `openid profile email` or access to an API, at registration and on
/// every later update, its own or an operator's, until an operator lifts its
/// limits.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn open_registration_keeps_its_limits() {
    let registrar = Registrar::new(true).await;
    let mut confidential = public();
    confidential
        .as_object_mut()
        .expect("object")
        .remove("token_endpoint_auth_method");
    let mut offline = public();
    offline["scope"] = json!("openid offline_access");
    let mut refreshing = public();
    refreshing["grant_types"] = json!(["authorization_code", "refresh_token"]);
    for refused in [&confidential, &offline, &refreshing] {
        let (status, body) = registrar.register(refused).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
        assert_eq!(
            body["error"],
            OAuthCode::InvalidClientMetadata.as_str(),
            "{body}"
        );
    }

    let (_, registered) = registrar.register(&public()).await;
    let id: ClientId = registered["client_id"]
        .as_str()
        .expect("ID")
        .parse()
        .expect("ID");
    offline["client_id"] = json!(id);
    let (status, body) = registrar
        .manage(Method::PUT, &registered, Some(&offline))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        OAuthCode::InvalidClientMetadata.as_str(),
        "{body}"
    );
    confidential["client_id"] = json!(id);
    let (status, _) = registrar
        .manage(Method::PUT, &registered, Some(&confidential))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let database = &registrar.app.database;
    let mut deployment = crate::tests::registration(ClientKind::Public, "https://dcr.example");
    deployment.id = id.clone();
    assert!(matches!(
        crate::tests::change(database, async |clients| {
            clients
                .apply(deployment, None, crate::GracePeriod::default())
                .await
        })
        .await,
        Err(ClientRegistryError::Policy(PolicyBreach {
            limit: OpenRegistrationLimit::Grant(GrantType::RefreshToken),
            ..
        }))
    ));
    let widen = |policy| {
        let id = id.clone();
        async move {
            crate::tests::change(database, async |clients| {
                clients
                    .update(&id, |stored| {
                        let mut widened = crate::clients::ClientSettings {
                            allowed_scopes: vec![Scope::OpenId, Scope::OfflineAccess],
                            ..crate::clients::ClientSettings::test("https://dcr.example")
                        };
                        widened.grant_types =
                            vec![GrantType::AuthorizationCode, GrantType::RefreshToken];
                        Ok::<_, ClientRegistryError>(
                            widened
                                .registration(stored.id.clone(), stored.kind, policy)
                                .expect("settings"),
                        )
                    })
                    .await
            })
            .await
        }
    };
    assert!(matches!(
        widen(RegistrationPolicy::Open).await,
        Err(ClientRegistryError::Policy(PolicyBreach {
            limit: OpenRegistrationLimit::Grant(GrantType::RefreshToken),
            ..
        }))
    ));
    let other = crate::tests::registration(ClientKind::Public, "https://notes.example");
    crate::tests::register(database, &other)
        .await
        .expect("client");
    let (api, _) = crate::tests::api(database, &other.id, "notes:read").await;
    let grant = async || {
        crate::tests::change_resources(database, async |resources| {
            let grant = ResourceEdit::grant(id.as_str(), "notes:read").expect("grant");
            resources.edit(api, grant).await
        })
        .await
    };
    assert!(matches!(
        grant().await,
        Err(ResourceRegistryError::Policy(PolicyBreach {
            limit: OpenRegistrationLimit::Resources,
            ..
        }))
    ));
    widen(RegistrationPolicy::Standard).await.expect("lifted");
    grant().await.expect("granted once lifted");
}

/// A refresh holding its account, which consented to the client, can still read the
/// client while a registration deletion waits for that account.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn registration_deletion_waits_for_refresh_before_locking_the_client() {
    let registrar = Registrar::new(true).await;
    let (_, registered) = registrar.register(&public()).await;
    let database = &registrar.app.database;
    let mut client = crate::tests::registration(ClientKind::Public, "https://dcr.example");
    client.id = serde_json::from_value(registered["client_id"].clone()).expect("client ID");
    database
        .oidc()
        .update_client(&client)
        .await
        .expect("lift limits");
    let user = Browser::new_account(database).await;
    (database.oidc())
        .save_consent(user.user_id, &client.id, client.id.as_str(), &[])
        .await
        .expect("consent");
    let mut refresh = database.begin().await.expect("transaction");
    (refresh.users().find_by_id_for_update(user.user_id).await)
        .expect("lock")
        .expect("account");
    let ((status, body), ()) =
        tokio::join!(registrar.manage(Method::DELETE, &registered, None), async {
            refresh.until_blocked(1).await;
            refresh
                .oidc()
                .share_client(&client.id)
                .await
                .expect("read")
                .expect("client");
            refresh.commit().await.expect("commit");
        });
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

/// A deletion whose token is revoked while it waits for the client is refused, and
/// the client keeps working.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_token_revoked_meanwhile_deletes_nothing() {
    let registrar = Registrar::new(true).await;
    let (_, registered) = registrar.register(&public()).await;
    let id: ClientId = serde_json::from_value(registered["client_id"].clone()).expect("client ID");
    let database = &registrar.app.database;
    let mut revocation = database.begin().await.expect("transaction");
    let cleared = revocation.oidc().clear_registration_token(&id).await;
    assert!(cleared.expect("clear"));
    let ((status, body), ()) =
        tokio::join!(registrar.manage(Method::DELETE, &registered, None), async {
            revocation.until_blocked(1).await;
            revocation.commit().await.expect("commit");
        });
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"], OAuthCode::InvalidToken.as_str());
    let client = database.oidc().find_client(id.as_str()).await;
    let client = client.expect("find").expect("client");
    assert!(client.enabled && client.deleted_at.is_none());
}

/// Closed registration challenges missing and unknown credentials.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn closed_registration_is_challenged() {
    let registrar = Registrar::new(false).await;
    for token in [None, Some("pqit_unknown")] {
        let body = Body::from(public().to_string());
        let response =
            (registrar.send(Method::POST, routes::oidc::REGISTER, token, Some(body))).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token:?}");
        assert!(response.headers().contains_key(header::WWW_AUTHENTICATE));
        assert_eq!(
            json(response).await["error"],
            OAuthCode::InvalidToken.as_str()
        );
    }
}

/// Invalid metadata is refused with RFC 7591's codes: a bad redirect URI with
/// `invalid_redirect_uri`, anything else, unreadable JSON included, with
/// `invalid_client_metadata`.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn invalid_metadata_names_its_rfc_7591_code() {
    let registrar = Registrar::new(true).await;
    let with = |field: &str, value: Value| {
        let mut metadata = public();
        metadata[field] = value;
        metadata
    };
    for (metadata, code) in [
        (
            with("redirect_uris", json!(["http://dcr.example/callback"])),
            OAuthCode::InvalidRedirectUri,
        ),
        (
            with(
                "post_logout_redirect_uris",
                json!(["https://dcr.example/#out"]),
            ),
            OAuthCode::InvalidRedirectUri,
        ),
        (
            with("redirect_uris", json!([])),
            OAuthCode::InvalidRedirectUri,
        ),
        (
            with("scope", json!("openid notes:read")),
            OAuthCode::InvalidClientMetadata,
        ),
        (
            with("client_name", json!("Google Notes")),
            OAuthCode::InvalidClientMetadata,
        ),
        (
            with("response_types", json!(["token"])),
            OAuthCode::InvalidClientMetadata,
        ),
        (
            with("response_types", json!([])),
            OAuthCode::InvalidClientMetadata,
        ),
        (
            with("grant_types", json!(["implicit"])),
            OAuthCode::InvalidClientMetadata,
        ),
        (
            json!(["not", "an", "object"]),
            OAuthCode::InvalidClientMetadata,
        ),
    ] {
        let (status, body) = registrar.register(&metadata).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{metadata}");
        assert_eq!(body["error"], code.as_str(), "{metadata}: {body}");
    }
}

/// Only one concurrent registration spends the last use. Invalid metadata
/// leaves it available and an invalid token cannot fall back to open mode.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn initial_access_registration_is_atomic() {
    let registrar = Registrar::new(true).await;
    let database = &registrar.app.database;
    let owner = Browser::new_account(database).await.user_id;
    let id = TokenId::new();
    let token = sourceorigin_crypto::InitialAccessToken::generate(id).expect("token");
    let digest = token.digest();
    database
        .oidc()
        .create_initial_token(id, Some(owner), digest.as_bytes(), "Notes", 3600, Some(1))
        .await
        .expect("issue");
    let send = async |metadata: Value| {
        registrar
            .send(
                Method::POST,
                routes::oidc::REGISTER,
                Some(token.expose()),
                Some(Body::from(metadata.to_string())),
            )
            .await
    };
    let mut confidential = public();
    confidential["token_endpoint_auth_method"] = json!("client_secret_basic");
    let mut unsupported = confidential.clone();
    unsupported["grant_types"] = json!(["authorization_code", "client_credentials"]);
    let refused = send(unsupported).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json(refused).await["error"],
        OAuthCode::InvalidClientMetadata.as_str()
    );
    let (a, b) = tokio::join!(send(confidential.clone()), send(confidential));
    let (created, failed) = if a.status() == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(failed.status(), StatusCode::UNAUTHORIZED);
    let body = json(created).await;
    assert!(body["client_secret"].is_string());
    let tokens = database
        .oidc()
        .initial_tokens(Some(owner))
        .await
        .expect("tokens");
    assert_eq!(tokens[0].remaining_uses, Some(0));
    assert_eq!(json!(tokens[0])["clients"], json!([body["client_id"]]));
    assert_eq!(tokens[0].clients[0].to_string(), "Notes CLI");
    let clients = database
        .oidc()
        .list_owned_clients(owner)
        .await
        .expect("clients");
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].id, tokens[0].clients[0].id);
    assert_eq!(clients[0].registration_policy, RegistrationPolicy::Standard);
    assert_eq!(clients[0].registration_token_id, Some(id));
    assert_eq!(send(public()).await.status(), StatusCode::UNAUTHORIZED);

    let mut wider = body.clone();
    wider["grant_types"] = json!(["authorization_code", "client_credentials"]);
    let (status, _) = registrar.manage(Method::PUT, &body, Some(&wider)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let mut settings = crate::clients::ClientSettings::test("https://dcr.example");
    settings.grant_types.push(GrantType::ClientCredentials);
    let registration = settings
        .registration(
            clients[0].id.clone(),
            ClientKind::Confidential,
            RegistrationPolicy::Standard,
        )
        .expect("console settings");
    database
        .oidc()
        .update_client(&registration)
        .await
        .expect("console update");
    let (_, read) = registrar.manage(Method::GET, &body, None).await;
    let (status, updated) = registrar.manage(Method::PUT, &read, Some(&read)).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["grant_types"], read["grant_types"]);
}
