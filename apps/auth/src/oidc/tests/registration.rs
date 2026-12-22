//! Dynamic client registration (RFC 7591) and its management (RFC 7592).

use super::*;
use crate::{
    ClientRegistryError,
    resources::{ResourceEdit, ResourceRegistryError},
};
use sourceorigin_common::{
    ClientId,
    clients::{CreatedVia, OpenRegistrationLimit, RegistrationPolicy},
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
/// registration. Every answer carries a new registration access token, and the
/// one before it stops working.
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
    assert_eq!(
        oidc.created_via(&id).await.expect("via"),
        CreatedVia::Registration
    );

    let (status, _) = registrar.manage(Method::HEAD, &registered, None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    let (status, read) = registrar.manage(Method::GET, &registered, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["client_name"], "Notes CLI");
    let (status, refused) = registrar.manage(Method::GET, &registered, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused["error"], OAuthCode::InvalidToken.as_str());

    let mut renamed = public();
    renamed["client_id"] = json!(id);
    renamed["client_name"] = json!("Notes");
    let (status, updated) = registrar.manage(Method::PUT, &read, Some(&renamed)).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["client_name"], "Notes");
    let (status, _) = registrar.manage(Method::GET, &read, None).await;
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
        Err(ClientRegistryError::Policy {
            limit: OpenRegistrationLimit::Grant(GrantType::RefreshToken),
            ..
        })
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
        Err(ClientRegistryError::Policy {
            limit: OpenRegistrationLimit::Grant(GrantType::RefreshToken),
            ..
        })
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
        Err(ResourceRegistryError::Policy {
            limit: OpenRegistrationLimit::Resources,
            ..
        })
    ));
    widen(RegistrationPolicy::Standard).await.expect("lifted");
    grant().await.expect("granted once lifted");
}

/// Without open mode, registering needs an initial access token, and none is
/// accepted: either way the request is challenged at 401.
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
