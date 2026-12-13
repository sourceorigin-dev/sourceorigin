//! The SourceOrigin platform router against Origin Auth over HTTPS.

use super::*;
use crate::{
    resources::ResourceEdit,
    tests::{api, change_resources},
};
use sourceorigin_database::platform;
use sourceorigin_web::Site;

/// Requests to the site, including the API on the same router.
struct Platform(Router);

impl Platform {
    /// Checks the public description of `path`, site routes and API fallback.
    async fn check_public_routes(&self, path: &str) {
        let document = json(self.get("/api/v1/openapi.json", None).await).await;
        assert_eq!(
            document["paths"][path]["get"]["security"][0]["originAuth"][0],
            "platform:read"
        );
        for path in ["/api", "/api/", "/api/v1/missing"] {
            let missing = self.get(path, None).await;
            assert_eq!(missing.status(), StatusCode::NOT_FOUND, "{path}");
            assert_eq!(json(missing).await["code"], "not_found", "{path}");
        }
        for path in ["/", "/privacy", "/terms"] {
            assert_eq!(self.get(path, None).await.status(), StatusCode::OK);
        }
        assert_eq!(
            self.get("/settings", None).await.status(),
            StatusCode::TEMPORARY_REDIRECT
        );
    }

    /// Sends `token` to `path` and returns the site's response.
    async fn get(&self, path: &str, token: Option<&Value>) -> Response {
        let mut request = Request::get(path);
        if let Some(tokens) = token {
            let bearer = tokens["access_token"].as_str().expect("access token");
            request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        self.0
            .clone()
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("response")
    }
}

/// A real access token must hold the platform scope for the right resource.
/// The platform reads its own database through the provisioned runtime login.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn platform_accepts_only_its_own_scoped_account_tokens() {
    let (flow, issuer) = sdk_client::discovered().await;
    let database = &flow.app.database;
    let (id, resource) = api(database, &flow.client.id, "").await;
    let (other, origin) = api(database, &flow.client.id, "").await;
    for resource_id in [id, other] {
        change_resources(database, async |resources| {
            let scope =
                ResourceEdit::put_scope("platform:read", "Read your limits").expect("scope");
            resources.edit(resource_id, scope).await?;
            let grant =
                ResourceEdit::grant(flow.client.id.as_str(), "platform:read").expect("grant");
            resources.edit(resource_id, grant).await
        })
        .await
        .expect("grant");
    }
    let public = resource
        .as_str()
        .strip_suffix("/api")
        .expect("resource origin");
    let site = Site::new(issuer.issuer().parse().expect("issuer"));
    let platform = Platform(
        site.with_platform(
            public.parse().expect("origin"),
            &issuer,
            platform::Database::isolated()
                .await
                .expect("platform database"),
        )
        .expect("router"),
    );

    let path = "/api/v1/me";
    let token = flow
        .tokens_for(resource.as_str(), "openid platform:read")
        .await;
    let response = platform.get(path, Some(&token)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "no-store, no-transform"
    );
    assert_eq!(
        json(response).await,
        json!({
            "id": flow.user_id, "url": format!("{public}{path}"), "repository_limit": 3
        })
    );

    let wrong = flow
        .tokens_for(origin.as_str(), "openid platform:read")
        .await;
    let unscoped = flow.tokens_for(resource.as_str(), "openid").await;
    for (tokens, status, code, challenge) in [
        (
            None,
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "platform:read",
        ),
        (
            Some(&wrong),
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "invalid_token",
        ),
        (
            Some(&unscoped),
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "platform:read",
        ),
    ] {
        let response = platform.get(path, tokens).await;
        assert_eq!(response.status(), status);
        assert!(
            response.headers()[header::WWW_AUTHENTICATE]
                .to_str()
                .expect("challenge")
                .contains(challenge)
        );
        assert_eq!(json(response).await["code"], code);
    }

    let client = flow.service_token(resource.as_str()).await;
    let refused = platform.get(path, Some(&client)).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(json(refused).await["code"], "account_required");
    platform.check_public_routes(path).await;
}
