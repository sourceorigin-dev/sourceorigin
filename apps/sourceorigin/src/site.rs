//! The public site, optional platform API and redirects to Origin Auth.

use crate::{
    api,
    pages::{HomeLinks, Page, page_body},
};
use axum::{
    Router,
    http::{HeaderName, HeaderValue, StatusCode, Uri, header, uri::PathAndQuery},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use sourceorigin_auth::{Issuer, ResourceError};
use sourceorigin_common::{
    ErrorChain,
    config::Origin,
    protocol::headers::{self, ReferrerPolicy},
};
use sourceorigin_database::platform::Database;
use sourceorigin_telemetry::HttpTelemetry;
use sourceorigin_ui::{Asset, FONTS, Policies, STYLESHEET};
use std::time::Duration;
use topcoat::{
    context::Cx,
    view::{ViewExt, view},
};

/// The health probe piqueld polls. It is free, and quiet in telemetry.
pub(crate) const HEALTH: &str = "/health";

/// Every answer's Content-Security-Policy: the stylesheet and its typefaces, on
/// SourceOrigin itself, and nothing else. No page has a script or a form.
const POLICY: &str = "default-src 'none'; style-src 'self'; font-src 'self'; \
                      frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

/// The files every page links, embedded with the executable.
const ASSETS: [Asset; 4] = [STYLESHEET, FONTS[0], FONTS[1], FONTS[2]];

/// How long browsers and shared caches may keep a page: they change only with a
/// release.
const PAGE_MAX_AGE: Duration = Duration::from_mins(5);

/// The public site and its links to Origin Auth.
#[derive(Clone)]
pub struct Site {
    /// Origin Auth's origin for homepage links and redirects.
    auth: Origin,
}

impl Site {
    /// The site of the auth service at `auth`.
    #[must_use]
    pub fn new(auth: Origin) -> Self {
        Self { auth }
    }

    /// Serves the public site, redirecting other paths to Origin Auth.
    pub fn router(self) -> Router {
        self.routes(Router::new())
    }

    /// Serves the site and the platform API at `origin` with tokens from `issuer`.
    ///
    /// # Errors
    /// Returns an error if the API address cannot identify an OAuth resource.
    pub fn with_platform(
        self,
        origin: Origin,
        issuer: &Issuer,
        database: Database,
    ) -> Result<Router, ResourceError> {
        let api = api::router(origin, issuer, database)?;
        Ok(self.routes(Router::new().nest(api::PREFIX, api)))
    }

    /// Adds pages, assets and the health probe. Other paths keep their query
    /// and method across the temporary redirect to Origin Auth.
    fn routes(self, router: Router) -> Router {
        let auth = self.auth.serialized();
        let router = Page::ALL.into_iter().fold(router, |router, page| {
            let site = self.clone();
            router.route(
                page.path(),
                get(move || async move { site.render(page).await }),
            )
        });
        let router = ASSETS.into_iter().fold(router, |router, asset| {
            router.route(
                &asset.path(),
                get(move || std::future::ready(Self::asset(asset))),
            )
        });
        let router = router
            .route(HEALTH, get(|| std::future::ready(StatusCode::NO_CONTENT)))
            .fallback(move |uri: Uri| {
                let path = uri.path_and_query().map_or("/", PathAndQuery::as_str);
                std::future::ready(Redirect::temporary(&format!("{auth}{path}")))
            })
            .layer(middleware::map_response(|response| {
                std::future::ready(Self::secure(response))
            }));
        HttpTelemetry::default().quiet(&[HEALTH]).wrap(router)
    }

    /// A shared file, at the path naming its content or version, so caches keep
    /// it forever.
    fn asset(asset: Asset) -> Response {
        (
            [
                (header::CONTENT_TYPE, asset.content_type()),
                (header::CACHE_CONTROL, headers::CACHE_IMMUTABLE),
            ],
            asset.bytes(),
        )
            .into_response()
    }

    /// Answers with `page` in SourceOrigin's document and the site's frame, whose
    /// status bar links the policies here.
    async fn render(&self, page: Page) -> Response {
        let cx = Cx::default();
        let stylesheet = STYLESHEET.path();
        let (sign_in, register, settings, developers) = (
            self.auth.join("/login"),
            self.auth.join("/register"),
            self.auth.join("/settings"),
            self.auth.join("/developers"),
        );
        let links = HomeLinks {
            sign_in: &sign_in,
            register: &register,
            settings: &settings,
            developers: &developers,
        };
        let header = [
            ("Sign in", sign_in.as_str()),
            ("Create an account", register.as_str()),
        ];
        let html = view! { cx =>
            sourceorigin_ui::document(
                title: page.title(),
                stylesheet: &stylesheet,
                canonical: Some(page.path()),
                sourceorigin_ui::site_shell(
                    home: Page::Home.path(),
                    links: &header,
                    policies: Policies::PATHS,
                    page_body(page: page, links: links)
                )
            )
        }
        .single()
        .await;
        match html {
            Ok(html) => (
                [
                    (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
                    (header::CACHE_CONTROL, headers::cache_public(PAGE_MAX_AGE)),
                ],
                html.render(&cx),
            )
                .into_response(),
            Err(error) => {
                tracing::error!(error = %ErrorChain(&*error), page = page.path(), "page could not be rendered");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }

    /// Adds the security headers every answer carries and its
    /// Content-Security-Policy, and forbids caching any that did not choose:
    /// redirects and errors.
    fn secure(mut response: Response) -> Response {
        let headers = response.headers_mut();
        for (name, value) in headers::security(false, ReferrerPolicy::Origin) {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(POLICY),
        );
        headers
            .entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static(headers::CACHE_NO_STORE));
        response
    }
}

#[cfg(test)]
mod tests;
