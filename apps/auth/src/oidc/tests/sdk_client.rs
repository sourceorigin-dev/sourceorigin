//! The Rust SDK's login client against the real provider.

use super::*;

/// A scenario with a confidential client, whose provider answers over HTTPS on a
/// port of its own, and the SDK's issuer discovered from it, whose requests wait
/// [`Database::TEST_WAIT`] for the provider.
pub(super) async fn discovered() -> (Flow, sourceorigin_auth::Issuer) {
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind provider");
    let port = tcp.local_addr().expect("provider address").port();
    let origin = format!("https://localhost:{port}");
    let flow = Flow::at(&origin, true, false).await;
    let certificate = TlsListener::serve(tcp, flow.app.clone().routes());
    let http = reqwest::Client::builder().add_root_certificate(certificate);
    let issuer = sourceorigin_auth::Issuer::builder()
        .http_client(http)
        .request_deadline(Database::TEST_WAIT)
        .discover(&origin)
        .await
        .expect("discover the provider");
    (flow, issuer)
}

impl Flow {
    /// Configures the SDK with this confidential registration.
    pub(super) fn sdk_client(
        &self,
        issuer: &sourceorigin_auth::Issuer,
    ) -> sourceorigin_auth::Client {
        use sourceorigin_auth::{ClientConfig, Credentials};
        issuer.client(ClientConfig {
            client_id: self.client.id.clone(),
            credentials: Credentials::Secret(self.secret.clone().expect("confidential").into()),
            redirect_uri: self.client.redirect_uris[0]
                .as_str()
                .parse()
                .expect("callback"),
        })
    }
}

/// The Rust SDK signs in, validates, refreshes, revokes and logs out against the real
/// provider over HTTPS, and rejects a mixed-up callback before any code exchange.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn sdk_login_client_runs_against_the_provider() {
    use sourceorigin_auth::{
        AuthorizeRequest, CallbackParams, LoginError, OAuthError, Resource, Scopes, Subject,
    };
    let (flow, issuer) = discovered().await;
    let client = flow.sdk_client(&issuer);
    let (url, pending) = client
        .authorize(&AuthorizeRequest {
            scopes: "profile email offline_access".parse().expect("scopes"),
            ..AuthorizeRequest::default()
        })
        .await
        .expect("authorization URL");

    let mixed_up = CallbackParams {
        code: Some("pac_v1_unused".into()),
        state: Some(pending.state().into()),
        iss: Some("https://evil.example".into()),
        ..CallbackParams::default()
    };
    assert!(matches!(
        client.complete(pending.clone(), &mixed_up).await,
        Err(LoginError::IssuerMismatch { .. })
    ));

    let browser = flow
        .request(
            Method::GET,
            &format!("{}?{}", url.path(), url.query().expect("query")),
            &[],
            None,
        )
        .await;
    let callback = flow.consent(browser).await;
    let parameters: CallbackParams = serde_json::from_value(Value::Object(
        callback
            .query_pairs()
            .map(|(name, value)| (name.into_owned(), Value::String(value.into_owned())))
            .collect(),
    ))
    .expect("callback parameters");
    let tokens = client
        .complete(pending, &parameters)
        .await
        .expect("complete the login");
    let id_token = tokens.id_token.as_ref().expect("ID token");
    assert_eq!(id_token.user_id().expect("account"), flow.user_id);

    let access = issuer
        .resource(Resource::new(flow.client.id.as_str()).expect("resource"))
        .validate::<Scopes>(tokens.access_token.expose())
        .await
        .expect("valid access token");
    assert_eq!(access.subject(), &Subject::User(flow.user_id));
    assert!(access.scopes().contains(Scope::OfflineAccess.as_str()));

    let user = client
        .userinfo(&tokens.access_token, id_token.claims())
        .await
        .expect("UserInfo");
    assert_eq!(user.sub, flow.user_id.to_string());
    assert!(user.profile.email.is_some());

    let first = tokens.refresh_token.expect("refresh token");
    let refreshed = client
        .refresh(&first, id_token.claims())
        .await
        .expect("refresh");
    assert!(refreshed.id_token.is_some());
    assert!(refreshed.refresh_token.is_none());
    client.revoke(&first).await.expect("revoke");
    assert!(matches!(
        client.refresh(&first, id_token.claims()).await,
        Err(OAuthError::Rejected { response, .. })
            if response.error == OAuthCode::InvalidGrant
    ));

    let post_logout: Url = flow.client.post_logout_uris[0]
        .as_str()
        .parse()
        .expect("post-logout URI");
    let logout = client.logout(Some(id_token), Some(&post_logout));
    assert_eq!(logout.action().path(), routes::oidc::LOGOUT);
    let fields: Vec<_> = logout.fields().collect();
    let confirmed = flow.log_out(&fields).await;
    assert_eq!(location(&confirmed), post_logout);
}

impl Flow {
    /// Enables client credentials and requests a token for the client alone.
    pub(super) async fn service_token(&self, resource: &str) -> Value {
        let mut service = self.client.clone();
        service.grant_types =
            sourceorigin_common::clients::GrantTypes::new(GrantType::ALL).expect("every grant");
        crate::tests::replace(&self.app.database, &service)
            .await
            .expect("client credentials grant");
        let grant = [
            ("grant_type", GrantType::ClientCredentials.as_str()),
            ("resource", resource),
        ];
        let own = self
            .request(Method::POST, "/oauth/token", &grant, self.basic.as_deref())
            .await;
        json(own).await
    }
}

/// The Rust SDK reads a client's own token, from the client credentials grant,
/// as the client's and not a user's, for the resource it was issued for.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn sdk_reads_a_clients_own_token_as_the_clients() {
    use sourceorigin_auth::{Resource, Scopes, Subject};
    let (flow, issuer) = discovered().await;
    let (_, api) = crate::tests::api(&flow.app.database, &flow.client.id, "notes:read").await;
    let own = flow.service_token(api.as_str()).await;
    let own = issuer
        .resource(Resource::new(api.as_str()).expect("resource"))
        .validate::<Scopes>(own["access_token"].as_str().expect("access token"))
        .await
        .expect("valid client token");
    assert_eq!(own.subject(), &Subject::Client(flow.client.id.clone()));
    assert!(own.scopes().contains("notes:read"));
}
