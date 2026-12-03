//! What the HTTP layer records of a request.
use super::*;
use crate::analytics::AnalyticsCapture;
use axum::{body::Body, http::StatusCode, routing::get};
use tower::ServiceExt;

/// Sends `uri` to a router with one route that fails.
async fn send(uri: &str) -> Response {
    let router = HttpTelemetry::default().wrap(Router::new().route(
        "/items/{id}",
        get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
    ));
    router
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response")
}

/// A matched request is named by its route template and never records its
/// query; a failure is marked and returns its trace ID. Its row names the
/// template too.
#[tokio::test]
async fn spans_name_the_route_and_mark_failures() {
    let capture = Telemetry::capture("info");
    let analytics = AnalyticsCapture::start();
    let response = send("/items/secret-id?token=secret-token").await;
    let rows = analytics.rows("requests");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["route"], "/items/{id}");
    assert_eq!(rows[0]["status"], 500);
    let span = capture.spans().pop().expect("server span");
    assert_eq!(span.name, "GET /items/{id}");
    assert_eq!(
        response.headers()[HttpTelemetry::TRACE_ID_HEADER],
        span.span_context.trace_id().to_string()
    );
    assert!(matches!(
        span.status,
        opentelemetry::trace::Status::Error { .. }
    ));
    let exported = capture.exported_text();
    assert!(exported.contains(&"http.route=/items/{id}".to_owned()));
    assert!(exported.iter().all(|text| !text.contains("secret")));
}

/// An unmatched request records neither its path nor its query: its access log
/// line names it `unmatched`, and its row no route.
#[tokio::test]
async fn unmatched_requests_record_no_path() {
    let capture = Telemetry::capture("info");
    let analytics = AnalyticsCapture::start();
    let response = send("/alice@example.com?token=secret-token").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let rows = analytics.rows("requests");
    assert_eq!(rows.len(), 1);
    assert!(rows[0]["route"].is_null());
    assert!(!rows[0].to_string().contains("alice"));
    assert!(
        !response
            .headers()
            .contains_key(HttpTelemetry::TRACE_ID_HEADER)
    );
    let span = capture.spans().pop().expect("server span");
    assert_eq!(span.name, "GET");
    let exported = capture.exported_text();
    assert!(exported.iter().any(|text| text.contains("GET unmatched")));
    assert!(
        exported
            .iter()
            .all(|text| !text.contains("alice") && !text.contains("secret"))
    );
}

/// A quiet route, such as a health probe, exports no span, neither its own nor
/// those of what it runs, and no row, and its failure names no trace.
#[tokio::test]
async fn quiet_routes_export_no_span() {
    let capture = Telemetry::capture("info");
    let analytics = AnalyticsCapture::start();
    let router = HttpTelemetry::default()
        .quiet(&["/health"])
        .wrap(Router::new().route(
            "/health",
            get(|| async {
                tracing::info_span!("probe query").in_scope(|| StatusCode::SERVICE_UNAVAILABLE)
            }),
        ));
    let response = router
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        !response
            .headers()
            .contains_key(HttpTelemetry::TRACE_ID_HEADER)
    );
    assert!(capture.spans().is_empty(), "{:?}", capture.spans());
    assert_eq!(analytics.rows("requests"), [] as [serde_json::Value; 0]);
}
