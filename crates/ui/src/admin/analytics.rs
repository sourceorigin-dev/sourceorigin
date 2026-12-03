//! The dashboard's Analytics page: what the analytics database counts, as
//! charts with their tables.

use crate::{
    charts::{Bar, Charted, Hue, Series, bar_chart, compact, line_chart, meter, share},
    clients::step_bar,
    layout::page_head,
};
use sourceorigin_common::admin::{AuthorizationStepKind, PasskeyTransport};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// How long one route of one service takes, as the page lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowRoute {
    /// The service that answered, such as `auth-service`.
    pub service: String,
    /// Its listener, when it has several, such as `admin`.
    pub listener: Option<String>,
    /// The request's method.
    pub method: String,
    /// The route template.
    pub route: String,
    /// Requests to it.
    pub requests: u32,
    /// The median duration, in milliseconds.
    pub median_ms: f64,
    /// The duration 95 in 100 requests finish within, in milliseconds.
    pub p95_ms: f64,
}

/// How fast one of auth's pages loads, as the page lists it: the 75th
/// percentile of each timing, none when no view measured it.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowPage {
    /// The page's route template.
    pub route: String,
    /// Views that reported.
    pub views: u32,
    /// Largest contentful paint, in milliseconds.
    pub lcp_ms: Option<f64>,
    /// The longest interaction, in milliseconds.
    pub inp_ms: Option<f64>,
    /// Cumulative layout shift.
    pub cls: Option<f64>,
}

/// How often one kind of error was thrown by one script, as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserError {
    /// The error's kind, such as `TypeError`.
    pub name: String,
    /// The script that threw it, such as `passkey`, or `other`.
    pub script: String,
    /// How often.
    pub count: u32,
}

/// What one table stores, as the page lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredTable {
    /// Its name.
    pub name: String,
    /// Its rows.
    pub rows: f64,
    /// The bytes it takes, compressed.
    pub bytes: f64,
}

/// What the page reads, in plain rows: the web layer converts the service's.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyticsReport {
    /// The last 24 hours, labelled `14:00`.
    pub hours: Vec<String>,
    /// Requests per hour.
    pub requests: Vec<f64>,
    /// Server errors per hour, among them.
    pub server_errors: Vec<f64>,
    /// The slowest routes of the last 24 hours.
    pub slowest: Vec<SlowRoute>,
    /// How fast auth's pages loaded in the last 24 hours, slowest first.
    pub pages: Vec<SlowPage>,
    /// The errors browsers hit on auth's pages in the last 24 hours, most
    /// frequent first.
    pub browser_errors: Vec<BrowserError>,
    /// The last 30 days, labelled `Nov 24`.
    pub days: Vec<String>,
    /// Sign-ins per day.
    pub signed_in: Vec<f64>,
    /// Failed sign-ins per day.
    pub failed: Vec<f64>,
    /// How often each step of signing in to an app was reached, in the order
    /// a sign-in passes them.
    pub steps: Vec<(AuthorizationStepKind, f64)>,
    /// How often each kind of passkey was used, whether synced, most used
    /// first.
    pub passkeys: Vec<(bool, PasskeyTransport, f64)>,
    /// What each table stores, largest first.
    pub tables: Vec<StoredTable>,
}

/// What the page can show.
pub type AnalyticsPage = Charted<Box<AnalyticsReport>>;

/// `bytes` as a size: `12.4 MiB`.
fn size(bytes: f64) -> String {
    let mut value = bytes;
    for unit in ["B", "KiB", "MiB"] {
        if value < 1024.0 {
            return if unit == "B" {
                format!("{value:.0} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} GiB")
}

/// A timing of `ms` milliseconds: `850 ms`, or `1.2 s`.
fn timing(ms: f64) -> String {
    if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.1} s", ms / 1000.0)
    }
}

/// One of the Core Web Vitals, whose 75th percentile the page rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Vital {
    /// Largest contentful paint, in milliseconds.
    Lcp,
    /// The longest interaction, in milliseconds.
    Inp,
    /// Cumulative layout shift.
    Cls,
}

/// How a vital's value rates, by the Core Web Vitals' thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rating {
    /// Within the good threshold.
    Good,
    /// Between the two.
    Fair,
    /// Past the poor threshold.
    Poor,
}

impl Vital {
    /// `value` as the page writes it: `850 ms`, `1.2 s`, or `0.08`.
    fn shown(self, value: f64) -> String {
        match self {
            Self::Lcp | Self::Inp => timing(value),
            Self::Cls => format!("{value:.2}"),
        }
    }

    /// How `value` rates: good up to the first threshold, poor past the second.
    fn rating(self, value: f64) -> Rating {
        let (good, fair) = match self {
            Self::Lcp => (2500.0, 4000.0),
            Self::Inp => (200.0, 500.0),
            Self::Cls => (0.1, 0.25),
        };
        if value <= good {
            Rating::Good
        } else if value <= fair {
            Rating::Fair
        } else {
            Rating::Poor
        }
    }
}

impl Rating {
    /// Its mark's class, which draws its shape in its status color.
    const fn class(self) -> &'static str {
        match self {
            Self::Good => "rating good",
            Self::Fair => "rating fair",
            Self::Poor => "rating poor",
        }
    }

    /// What a screen reader says of it.
    const fn name(self) -> &'static str {
        match self {
            Self::Good => "Good: ",
            Self::Fair => "Needs improvement: ",
            Self::Poor => "Poor: ",
        }
    }
}

/// What the page calls a passkey reached over `transport`, `synced` or not.
fn passkey_name(synced: bool, transport: PasskeyTransport) -> String {
    let kept = if synced { "Synced" } else { "One device" };
    let reached = match transport {
        PasskeyTransport::Internal => "built in",
        PasskeyTransport::Hybrid => "on a phone",
        PasskeyTransport::Usb => "USB",
        PasskeyTransport::Nfc => "NFC",
        PasskeyTransport::Ble => "Bluetooth",
        PasskeyTransport::Unknown => "unknown",
    };
    format!("{kept}, {reached}")
}

/// Where `route` was answered: `auth-service`, or `auth-service, admin`.
fn server(route: &SlowRoute) -> String {
    route.listener.as_ref().map_or_else(
        || route.service.clone(),
        |listener| format!("{}, {listener}", route.service),
    )
}

/// The Analytics page.
#[component]
pub async fn admin_analytics(
    /// What the page shows: its charts, or why there are none.
    page: AnalyticsPage,
) -> Result<impl View> {
    let lead = "What the analytics database counts: the last 24 hours of requests, to every server, and 30 days of sign-ins. Times are UTC.";
    Ok(view! {
        page_head(title: "Analytics", lead: lead.to_owned())
        match page {
            AnalyticsPage::Off => {
                missing_analytics(unavailable: false)
            }
            AnalyticsPage::Unavailable => {
                missing_analytics(unavailable: true)
            }
            AnalyticsPage::Shown(report) => {
                report_view(report: *report)
            }
        }
    })
}

/// What a dashboard page of analytics says when it shows none: that the
/// database didn't answer, when `unavailable`, else that analytics are off.
#[component]
pub(crate) async fn missing_analytics(
    /// Whether the database didn't answer, rather than analytics being off.
    unavailable: bool,
) -> Result<impl View> {
    Ok(view! {
        if unavailable {
            <p class="notice error">"The analytics database didn't answer. Auth logs why, as “analytics could not be read”."</p>
        } else {
            <p class="notice">
                "Analytics are off: the dashboard has no reader for the analytics database. Set ANALYTICS_READER_URL and ANALYTICS_READER_PASSWORD."
            </p>
        }
    })
}

/// One total a chart's card opens with, keyed as its series is drawn.
struct Figure<'a> {
    /// Its series' name.
    name: &'a str,
    /// Its series' color.
    hue: Hue,
    /// Whether its series is drawn as columns, rather than a line.
    column: bool,
    /// The total.
    value: String,
    /// What it is of a whole, such as `0.8% of requests`.
    detail: Option<String>,
}

/// A chart card's totals, the first largest: its legend too.
#[component]
async fn figures<'a>(
    /// The totals, the chart's lines' first.
    totals: Vec<Figure<'a>>,
) -> Result<impl View> {
    Ok(view! {
        <dl class="figures">
            for figure in &totals {
                <div>
                    <dt><span class=(format!("key {}{}", if figure.column { "col " } else { "" }, figure.hue.class()))></span>(figure.name)</dt>
                    <dd>
                        (figure.value.as_str())
                        if let Some(detail) = &figure.detail {
                            " "<small>(detail.as_str())</small>
                        }
                    </dd>
                </div>
            }
        </dl>
    })
}

/// The charts and tables of `report`: the last 24 hours, then the last 30
/// days, then storage.
#[component]
async fn report_view(
    /// What the analytics database counted.
    report: AnalyticsReport,
) -> Result<impl View> {
    let requests: f64 = report.requests.iter().sum();
    let server_errors: f64 = report.server_errors.iter().sum();
    let signed_in: f64 = report.signed_in.iter().sum();
    let failed: f64 = report.failed.iter().sum();
    let stored: f64 = report.tables.iter().map(|table| table.bytes).sum();
    Ok(view! {
        <h2 class="group">"Last 24 hours"</h2>
        <section class="card" aria-labelledby="requests-heading">
            <header><h3 id="requests-heading">"Requests per hour"</h3></header>
            <div class="body">
                figures(totals: vec![
                    Figure { name: "Requests", hue: Hue::First, column: false, value: compact(requests), detail: None },
                    Figure { name: "Server errors", hue: Hue::Second, column: true, value: compact(server_errors), detail: Some(format!("{} of requests", share(server_errors, requests))) },
                ])
                line_chart(
                    caption: "Requests per hour",
                    labels: &report.hours,
                    series: vec![Series { name: "Requests", values: report.requests.clone() }],
                    strip: Some(Series { name: "Server errors", values: report.server_errors.clone() }),
                    every: 6,
                )
            </div>
        </section>
        slowest_routes(slowest: &report.slowest)
        browser_cards(report: &report)
        <h2 class="group">"Last 30 days"</h2>
        <section class="card" aria-labelledby="sign-ins-heading">
            <header><h3 id="sign-ins-heading">"Sign-ins per day"</h3></header>
            <div class="body">
                figures(totals: vec![
                    Figure { name: "Signed in", hue: Hue::First, column: false, value: compact(signed_in), detail: None },
                    Figure { name: "Failed", hue: Hue::Second, column: true, value: compact(failed), detail: Some(format!("{} of attempts", share(failed, signed_in + failed))) },
                ])
                line_chart(
                    caption: "Sign-ins per day",
                    labels: &report.days,
                    series: vec![Series { name: "Signed in", values: report.signed_in.clone() }],
                    strip: Some(Series { name: "Failed", values: report.failed.clone() }),
                    every: 7,
                )
            </div>
        </section>
        usage_cards(report: &report)
        <h2 class="group" id="storage-heading">(format!("Storage, {}", size(stored)))</h2>
        <section class="card" aria-labelledby="storage-heading">
            if report.tables.is_empty() {
                <p class="empty">"No table holds a row yet."</p>
            } else {
                <div class="table-wrap">
                    <table class="ranked">
                        <thead>
                            <tr><th scope="col">"Table"</th><th scope="col" class="right">"Rows"</th><th scope="col" class="right">"On disk"</th></tr>
                        </thead>
                        <tbody>
                            for table in &report.tables {
                                <tr>
                                    <td><code>(table.name.as_str())</code></td>
                                    <td class="number">(compact(table.rows))</td>
                                    <td class="number">(size(table.bytes))</td>
                                </tr>
                            }
                        </tbody>
                    </table>
                </div>
            }
        </section>
    })
}

/// The slowest routes' card, slowest first, each with its 95th percentile
/// against the slowest's.
#[component]
async fn slowest_routes<'a>(
    /// The routes, slowest first.
    slowest: &'a [SlowRoute],
) -> Result<impl View> {
    let slowest_p95 = slowest.iter().map(|row| row.p95_ms).fold(0.0, f64::max);
    Ok(view! {
        <section class="card" aria-labelledby="slowest-heading">
            <header><h3 id="slowest-heading">"Slowest routes"</h3></header>
            if slowest.is_empty() {
                <p class="empty">"No request yet."</p>
            } else {
                <div class="table-wrap">
                    <table class="ranked">
                        <thead>
                            <tr><th scope="col">"Route"</th><th scope="col">"Server"</th><th scope="col" class="right">"Requests"</th><th scope="col" class="right">"Median"</th><th scope="col" class="right">"95th percentile"</th><td class="meter-cell" aria-hidden="true"></td></tr>
                        </thead>
                        <tbody>
                            for row in slowest {
                                <tr>
                                    <td><code>(format!("{} {}", row.method, row.route))</code></td>
                                    <td>(server(row))</td>
                                    <td class="number">(compact(f64::from(row.requests)))</td>
                                    <td class="number">(format!("{:.1} ms", row.median_ms))</td>
                                    <td class="number">(format!("{:.1} ms", row.p95_ms))</td>
                                    <td class="meter-cell">meter(value: row.p95_ms, max: slowest_p95)</td>
                                </tr>
                            }
                        </tbody>
                    </table>
                </div>
            }
        </section>
    })
}

/// The cards of the last 30 days beside each other: sign-ins to apps, by step,
/// and passkeys used, by kind, each with its share.
#[component]
async fn usage_cards<'a>(
    /// What the analytics database counted.
    report: &'a AnalyticsReport,
) -> Result<impl View> {
    let requested = report
        .steps
        .iter()
        .find(|(step, _)| *step == AuthorizationStepKind::Requested)
        .map_or(0.0, |(_, count)| *count);
    let steps: Vec<Bar> = report
        .steps
        .iter()
        .map(|(step, count)| Bar {
            share: Some(share(*count, requested)),
            ..step_bar(*step, *count)
        })
        .collect();
    let used: f64 = report.passkeys.iter().map(|(_, _, count)| count).sum();
    let passkeys: Vec<Bar> = report
        .passkeys
        .iter()
        .map(|(synced, transport, count)| Bar {
            share: Some(share(*count, used)),
            hue: if *synced { Hue::First } else { Hue::Third },
            ..Bar::of(passkey_name(*synced, *transport), *count)
        })
        .collect();
    Ok(view! {
        <div class="two">
            <section class="card" aria-labelledby="steps-heading">
                <header><h3 id="steps-heading">"Signing in to apps"</h3></header>
                <div class="body">
                    if steps.iter().all(|step| step.value == 0.0) {
                        <p class="empty">"No app sign-in counted yet."</p>
                    } else {
                        bar_chart(caption: "Signing in to apps, by step, with each step's share of requests", points: &steps)
                    }
                </div>
            </section>
            <section class="card" aria-labelledby="passkeys-heading">
                <header><h3 id="passkeys-heading">"Passkeys used"</h3></header>
                <div class="body">
                    if passkeys.is_empty() {
                        <p class="empty">"No passkey use counted yet."</p>
                    } else {
                        bar_chart(caption: "Passkeys used, by kind, with each kind's share", points: &passkeys)
                    }
                </div>
            </section>
        </div>
    })
}

/// A page's rated timing: its rating's mark and name, then its value, or a
/// dash when no view measured it.
#[component]
async fn vital_cell(
    /// Which vital.
    vital: Vital,
    /// Its 75th percentile, if any view measured it.
    value: Option<f64>,
) -> Result<impl View> {
    Ok(view! {
        <td class="number">
            if let Some(value) = value {
                let rating = vital.rating(value);
                <span class=(rating.class())></span><span class="visually-hidden">(rating.name())</span>(vital.shown(value))
            } else {
                "—"
            }
        </td>
    })
}

/// The cards of what browsers report of auth's pages, beside each other: how
/// fast each loads, slowest first and rated, and the errors their scripts
/// didn't catch, most frequent first.
#[component]
async fn browser_cards<'a>(
    /// What the analytics database counted.
    report: &'a AnalyticsReport,
) -> Result<impl View> {
    let most = report
        .browser_errors
        .iter()
        .map(|error| error.count)
        .max()
        .unwrap_or(0);
    Ok(view! {
        <div class="two lead-first">
            <section class="card" aria-labelledby="page-speed-heading">
                <header><h3 id="page-speed-heading">"Page speed"</h3></header>
                if report.pages.is_empty() {
                    <p class="empty">"No page view reported yet."</p>
                } else {
                    <div class="table-wrap">
                        <table class="ranked">
                            <thead>
                                <tr>
                                    <th scope="col">"Page"</th>
                                    <th scope="col" class="right">"Views"</th>
                                    <th scope="col" class="right"><abbr title="Largest contentful paint, which 3 in 4 views beat">"LCP"</abbr></th>
                                    <th scope="col" class="right"><abbr title="The longest interaction, which 3 in 4 views beat">"INP"</abbr></th>
                                    <th scope="col" class="right"><abbr title="Cumulative layout shift, which 3 in 4 views beat">"CLS"</abbr></th>
                                </tr>
                            </thead>
                            <tbody>
                                for page in &report.pages {
                                    <tr>
                                        <td><code>(page.route.as_str())</code></td>
                                        <td class="number">(compact(f64::from(page.views)))</td>
                                        vital_cell(vital: Vital::Lcp, value: page.lcp_ms)
                                        vital_cell(vital: Vital::Inp, value: page.inp_ms)
                                        vital_cell(vital: Vital::Cls, value: page.cls)
                                    </tr>
                                }
                            </tbody>
                        </table>
                    </div>
                    <p class="rating-key">
                        "Rated by the Core Web Vitals' thresholds: "
                        <span class="rated"><span class="rating good"></span>"good"</span>" "
                        <span class="rated"><span class="rating fair"></span>"needs improvement"</span>" "
                        <span class="rated"><span class="rating poor"></span>"poor"</span>
                    </p>
                }
            </section>
            <section class="card" aria-labelledby="browser-errors-heading">
                <header><h3 id="browser-errors-heading">"Browser errors"</h3></header>
                if report.browser_errors.is_empty() {
                    <p class="empty">"No script error reported."</p>
                } else {
                    <div class="table-wrap">
                        <table class="ranked">
                            <thead>
                                <tr><th scope="col">"Error"</th><th scope="col">"Script"</th><th scope="col" class="right">"Count"</th><td class="meter-cell" aria-hidden="true"></td></tr>
                            </thead>
                            <tbody>
                                for error in &report.browser_errors {
                                    <tr>
                                        <td><code>(error.name.as_str())</code></td>
                                        <td><code>(error.script.as_str())</code></td>
                                        <td class="number">(compact(f64::from(error.count)))</td>
                                        <td class="meter-cell">meter(value: f64::from(error.count), max: f64::from(most), hue: Hue::Second)</td>
                                    </tr>
                                }
                            </tbody>
                        </table>
                    </div>
                }
            </section>
        </div>
    })
}
