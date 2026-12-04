//! The dashboard's Analytics page, at `/analytics`: what the analytics database
//! counts, as charts with their tables.

use super::AdminApplication as App;
use crate::{admin::Analytics, charted::Period};
use sourceorigin_ui::{AnalyticsReport, BrowserError, SlowPage, SlowRoute, StoredTable};
use topcoat::{
    Result,
    context::Cx,
    router::{StatusCode, response::Response, route},
    view::view,
};

/// `/analytics`: the charts, or why there are none. A database that doesn't
/// answer is said on the page, which the rest of the dashboard never needs.
#[route(GET "/analytics")]
pub(super) async fn analytics(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let app = App::of(cx);
    let page = app
        .charted("analytics", async |reader| {
            app.service.analytics(&admin.operator, reader).await
        })
        .await?
        .map(|analytics| Box::new(analytics.report()));
    let view = view! { cx => sourceorigin_ui::admin_analytics(page: page) };
    Box::pin(App::render(cx, StatusCode::OK, "Analytics", view)).await
}

impl Analytics {
    /// The page's rows of what the analytics database counts.
    fn report(self) -> AnalyticsReport {
        AnalyticsReport {
            hours: self
                .requests
                .iter()
                .map(|hour| hour.label("%H:00"))
                .collect(),
            requests: self
                .requests
                .iter()
                .map(|hour| f64::from(hour.requests))
                .collect(),
            server_errors: self
                .requests
                .iter()
                .map(|hour| f64::from(hour.errors))
                .collect(),
            slowest: self
                .slowest
                .into_iter()
                .map(|route| SlowRoute {
                    service: route.service,
                    listener: route.listener,
                    method: route.method,
                    route: route.route,
                    requests: route.requests,
                    median_ms: route.median_ms,
                    p95_ms: route.p95_ms,
                })
                .collect(),
            pages: self
                .pages
                .into_iter()
                .map(|page| SlowPage {
                    route: page.route,
                    views: page.views,
                    lcp_ms: page.lcp_ms,
                    inp_ms: page.inp_ms,
                    cls: page.cls,
                })
                .collect(),
            browser_errors: self
                .browser_errors
                .into_iter()
                .map(|error| BrowserError {
                    name: error.name,
                    script: error.script,
                    count: error.count,
                })
                .collect(),
            days: self
                .sign_ins
                .iter()
                .map(|day| day.label("%b %-d"))
                .collect(),
            signed_in: self
                .sign_ins
                .iter()
                .map(|day| f64::from(day.signed_in))
                .collect(),
            failed: self
                .sign_ins
                .iter()
                .map(|day| f64::from(day.failed))
                .collect(),
            steps: self
                .steps
                .iter()
                .map(|(step, count)| (*step, f64::from(*count)))
                .collect(),
            passkeys: self
                .passkeys
                .iter()
                .map(|kind| (kind.synced, kind.transport, f64::from(kind.count)))
                .collect(),
            tables: self
                .tables
                .into_iter()
                .map(|table| StoredTable {
                    name: table.table,
                    rows: table.rows,
                    bytes: table.bytes,
                })
                .collect(),
        }
    }
}
