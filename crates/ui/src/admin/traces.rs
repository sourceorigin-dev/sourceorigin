//! The dashboard's trace page: what one request, job run or delivery attempt
//! did, as its totals, its spans as a waterfall on one time axis, each opening
//! to its attributes, and its log lines, each linking the span that logged it.
//! The waterfall is a list, so it reads without its bars; hovering a span
//! shows when it started, in CSS alone.

use super::analytics::missing_analytics;
use crate::{
    charts::{Charted, Hue},
    clients::copy,
    layout::{info, page_head},
};
use std::{collections::BTreeMap, fmt};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// A time or a length in milliseconds, written as `3 µs`, `40 µs`, `4.2 ms`,
/// `248 ms` or `1.25 s`.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Millis(pub f64);

impl fmt::Display for Millis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ms if ms >= 999.5 => write!(f, "{:.2} s", ms / 1000.0),
            ms if ms >= 99.95 => write!(f, "{ms:.0} ms"),
            ms if ms >= 0.995 => write!(f, "{ms:.1} ms"),
            ms if ms >= 0.0005 => write!(f, "{} µs", (ms * 1000.0).round()),
            ms if ms > 0.0 => f.write_str("<1 µs"),
            _ => f.write_str("0 ms"),
        }
    }
}

/// One span, as the page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceSpan {
    /// Such as `POST /oauth/token` or `SELECT`.
    pub name: String,
    /// How deep it nests: 0 at the top.
    pub depth: usize,
    /// When it started, from the trace's first span or log line.
    pub start: Millis,
    /// How long it took.
    pub length: Millis,
    /// Whether it failed, which its row says, beside its color.
    pub failed: bool,
    /// Whether it waited on another system, as a query or an outbound request
    /// does, rather than working in its service.
    pub calls_out: bool,
    /// The service that ran it, such as `auth-service`.
    pub service: String,
    /// Its attributes, as text.
    pub attributes: BTreeMap<String, String>,
}

impl TraceSpan {
    /// The attributes that say what a span of a common name did, the first it
    /// has: a query's SQL, an outbound request's host.
    const TELLING: [&'static str; 2] = ["db.query.text", "server.address"];
    /// The deepest level a row is indented to; deeper spans sit at this one,
    /// so their names keep their room.
    const DEEPEST: usize = 10;
    /// The width of a row's track, in its own units.
    const TRACK: f64 = 1000.0;
    /// The narrowest a bar is drawn, so the shortest span still shows.
    const NARROWEST: f64 = 3.0;

    /// What it did, beside its name, when an attribute tells more than the
    /// name: a query's SQL follows its first word, which names its span.
    fn detail(&self) -> Option<&str> {
        Self::TELLING
            .iter()
            .find_map(|name| self.attributes.get(*name))
            .map(|told| {
                told.strip_prefix(self.name.as_str())
                    .unwrap_or(told)
                    .trim_start()
            })
            .filter(|told| !told.is_empty())
    }

    /// The class that colors its bar.
    const fn class(&self) -> &'static str {
        if self.failed {
            "failed"
        } else if self.calls_out {
            Hue::Third.class()
        } else {
            Hue::First.class()
        }
    }

    /// Its bar's left edge and width on a track that ends at `end`
    /// milliseconds, and whether it sits in the track's first half.
    fn bar(&self, end: f64) -> (f64, f64, bool) {
        let left = self.start.0 / end * Self::TRACK;
        let width = (self.length.0 / end * Self::TRACK).max(Self::NARROWEST);
        (
            left.min(Self::TRACK - width),
            width,
            left + width / 2.0 < Self::TRACK / 2.0,
        )
    }
}

/// One log line, as the page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceLog {
    /// When it was logged, from the trace's first span or log line.
    pub at: Millis,
    /// `ERROR`, `WARN`, `INFO`, `DEBUG` or `TRACE`.
    pub level: String,
    /// The module that logged it.
    pub target: String,
    /// The message.
    pub body: String,
    /// The span it was logged in, as its place among the report's, when the
    /// page shows that span.
    pub span: Option<usize>,
    /// Its fields, as text.
    pub attributes: BTreeMap<String, String>,
}

impl TraceLog {
    /// The badge its level wears.
    fn badge(&self) -> &'static str {
        match self.level.as_str() {
            "ERROR" => "badge danger",
            "WARN" => "badge warning",
            _ => "badge neutral",
        }
    }
}

/// A trace, in plain rows.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceReport {
    /// Its spans, each after its parent.
    pub spans: Vec<TraceSpan>,
    /// Its log lines, oldest first.
    pub logs: Vec<TraceLog>,
    /// How many of each the page shows at most, and what it has more of,
    /// when it has more than that.
    pub cut: Option<(usize, TraceCut)>,
}

impl TraceReport {
    /// How long it took: until its last span or log line ends.
    fn took(&self) -> Millis {
        Millis(
            self.spans
                .iter()
                .map(|span| span.start.0 + span.length.0)
                .chain(self.logs.iter().map(|line| line.at.0))
                .fold(0.0, f64::max),
        )
    }

    /// Where its time axis ends: when it took, a microsecond at least, the
    /// finest time a span or log line keeps.
    fn end(&self) -> f64 {
        self.took().0.max(0.001)
    }

    /// How many of its log lines are at `level`, as `2 warnings`, when any are.
    fn logged(&self, level: &str, name: &str) -> Option<String> {
        let count = self.logs.iter().filter(|line| line.level == level).count();
        (count > 0).then(|| format!("{count} {name}{}", if count == 1 { "" } else { "s" }))
    }
}

/// What a trace has more of than its page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceCut {
    /// More spans.
    Spans,
    /// More log lines.
    Logs,
    /// More of both.
    Both,
}

impl TraceCut {
    /// What the trace has more of, for a sentence.
    const fn what(self) -> &'static str {
        match self {
            Self::Spans => "spans",
            Self::Logs => "log lines",
            Self::Both => "spans and log lines",
        }
    }
}

/// What the trace page can show.
pub type TracePage = Charted<TraceReport>;

/// The trace `id`'s page.
#[component]
pub async fn admin_trace<'a>(
    /// The trace ID, as 32 hex digits.
    id: &'a str,
    /// What the page shows: the trace, or why there is none.
    page: TracePage,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Trace",
            mark: view! {
                <code id="trace-id">(id)</code>
                copy(target: "trace-id", label: "trace ID", icon_only: true)
                info(text: "Spans are kept 14 days, log lines 30.")
            },
        )
        match page {
            Charted::Off => {
                missing_analytics(unavailable: false)
            }
            Charted::Unavailable => {
                missing_analytics(unavailable: true)
            }
            Charted::Shown(report) => {
                trace_view(report: &report)
            }
        }
    })
}

/// The totals, spans and log lines of `report`, or that it has none.
#[component]
async fn trace_view<'a>(
    /// The trace's spans and log lines.
    report: &'a TraceReport,
) -> Result<impl View> {
    let failed = report.spans.iter().filter(|span| span.failed).count();
    let logged = [
        report.logged("ERROR", "error"),
        report.logged("WARN", "warning"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    Ok(view! {
        if report.spans.is_empty() && report.logs.is_empty() {
            <p class="notice">"Nothing has this trace ID: its spans are kept 14 days, and its log lines 30."</p>
        } else {
            if let Some((shown, cut)) = report.cut {
                <p class="notice warning">
                    (format!("This trace has more {} than the page shows: it shows the first {shown} of each.", cut.what()))
                </p>
            }
            <section class="card" aria-labelledby="spans-heading">
                <header><h2 id="spans-heading">"Spans"</h2></header>
                <div class="body">
                    <dl class="figures">
                        <div>
                            <dt>(report.spans.first().map_or("Took", |root| root.name.as_str()))</dt>
                            <dd>(report.took().to_string())</dd>
                        </div>
                        <div><dt>"Spans"</dt><dd>(report.spans.len().to_string())</dd></div>
                        <div><dt>"Failed"</dt><dd>(failed.to_string())</dd></div>
                        <div>
                            <dt>"Log lines"</dt>
                            <dd>
                                (report.logs.len().to_string())
                                if !logged.is_empty() {
                                    " "<small>(logged.as_str())</small>
                                }
                            </dd>
                        </div>
                    </dl>
                    if report.spans.is_empty() {
                        <p class="empty">"No span is kept for this trace: spans arrive a few seconds after their request ends, are kept 14 days, and a health probe keeps none."</p>
                    } else {
                        waterfall(report: report)
                    }
                </div>
            </section>
            <section class="card" aria-labelledby="logs-heading">
                <header><h2 id="logs-heading">"Log lines"</h2></header>
                if report.logs.is_empty() {
                    <p class="empty">"No log line is kept for this trace."</p>
                } else {
                    <ol class="log">
                        for line in &report.logs {
                            <li>
                                <span class="at">(line.at.to_string())</span>
                                <span class=(line.badge())>(line.level.as_str())</span>
                                <div class="said">
                                    <p>(line.body.as_str())</p>
                                    <p class="where">
                                        <code>(line.target.as_str())</code>
                                        if let Some((at, span)) = line.span.and_then(|at| Some((at, report.spans.get(at)?))) {
                                            " in "<a href=(format!("#span-{at}"))>(span.name.as_str())</a>
                                        }
                                    </p>
                                    if !line.attributes.is_empty() {
                                        attributes(fields: &line.attributes)
                                    }
                                </div>
                            </li>
                        }
                    </ol>
                }
            </section>
        }
    })
}

/// The spans of `report` as a waterfall: a row each, in order, indented by its
/// depth, with its bar on the trace's time axis and how long it took. A row
/// opens to its span's service, times and attributes.
#[component]
async fn waterfall<'a>(
    /// The trace whose spans to draw.
    report: &'a TraceReport,
) -> Result<impl View> {
    let end = report.end();
    Ok(view! {
        <div class="waterfall">
            <ul class="legend">
                <li><span class="key col s1"></span>"Work in the service"</li>
                if report.spans.iter().any(|span| span.calls_out) {
                    <li><span class="key col s3"></span>"Queries and outbound requests"</li>
                }
                if report.spans.iter().any(|span| span.failed) {
                    <li><span class="key col failed"></span>"Failed"</li>
                }
            </ul>
            <div class="axis" aria-hidden="true">
                for quarter in [0.0, 0.25, 0.5, 0.75] {
                    <span>(Millis(end * quarter).to_string())</span>
                }
            </div>
            <ol aria-label="Spans, by when they started">
                for (at, span) in report.spans.iter().enumerate() {
                    let (left, width, early) = span.bar(end);
                    <li id=(format!("span-{at}"))>
                        <details>
                            <summary>
                                <span class="name">
                                    for _ in 0..span.depth.min(TraceSpan::DEEPEST) {
                                        <span class="rail"></span>
                                    }
                                    <b>(span.name.as_str())</b>
                                    if span.failed {
                                        " "<span class="badge danger">"Failed"</span>
                                    }
                                    if let Some(detail) = span.detail() {
                                        " "<span class="detail">(detail)</span>
                                    }
                                </span>
                                <span class="track">
                                    <svg class=(span.class()) viewBox=(format!("0 0 {} 10", TraceSpan::TRACK)) preserveAspectRatio="none" aria-hidden="true">
                                        <rect x=(format!("{left:.1}")) width=(format!("{width:.1}")) height="10"></rect>
                                    </svg>
                                    <span class=(if early { "tip right" } else { "tip" })>(format!("from {}", span.start))</span>
                                </span>
                                <span class="took">(span.length.to_string())</span>
                            </summary>
                            <div class="about">
                                <p>(format!("Ran in {}, from {} to {}.", span.service, span.start, Millis(span.start.0 + span.length.0)))</p>
                                attributes(fields: &span.attributes)
                            </div>
                        </details>
                    </li>
                }
            </ol>
        </div>
    })
}

/// `fields`, as a list of names and values, or nothing when there are none.
#[component]
async fn attributes<'a>(
    /// The names and values to list.
    fields: &'a BTreeMap<String, String>,
) -> Result<impl View> {
    Ok(view! {
        if !fields.is_empty() {
            <dl class="attributes">
                for (name, value) in fields {
                    <div>
                        <dt><code>(name.as_str())</code></dt>
                        <dd>(value.as_str())</dd>
                    </div>
                }
            </dl>
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A time keeps about three digits, whatever its size.
    #[test]
    fn times_are_written_in_three_digits() {
        for (ms, written) in [
            (0.0, "0 ms"),
            (0.0002, "<1 µs"),
            (0.0005, "1 µs"),
            (0.003, "3 µs"),
            (0.0095, "10 µs"),
            (0.014, "14 µs"),
            (0.04, "40 µs"),
            (0.9944, "994 µs"),
            (0.996, "1.0 ms"),
            (4.24, "4.2 ms"),
            (99.96, "100 ms"),
            (248.4, "248 ms"),
            (999.6, "1.00 s"),
            (1250.0, "1.25 s"),
        ] {
            assert_eq!(Millis(ms).to_string(), written);
        }
    }

    /// A query's row says its SQL after its first word, its span's name; a
    /// query of one word, and a span no attribute tells of, say nothing more.
    #[test]
    fn a_span_says_what_its_name_leaves_out() {
        let span = |name: &str, attribute: Option<(&str, &str)>| TraceSpan {
            name: name.to_owned(),
            depth: 0,
            start: Millis(0.0),
            length: Millis(1.0),
            failed: false,
            calls_out: true,
            service: "auth-service".to_owned(),
            attributes: attribute
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        };
        let query = |sql| span("SELECT", Some(("db.query.text", sql)));
        assert_eq!(
            query("SELECT id FROM users").detail(),
            Some("id FROM users")
        );
        assert_eq!(
            span("COMMIT", Some(("db.query.text", "COMMIT"))).detail(),
            None
        );
        assert_eq!(
            span("GET", Some(("server.address", "example.com"))).detail(),
            Some("example.com")
        );
        assert_eq!(span("job", Some(("job", "purge"))).detail(), None);
    }

    /// A trace takes until its last span ends, however short, and its axis
    /// ends there.
    #[test]
    fn a_short_trace_says_how_short() {
        let report = TraceReport {
            spans: vec![TraceSpan {
                name: "SELECT".to_owned(),
                depth: 0,
                start: Millis(0.0),
                length: Millis(0.04),
                failed: false,
                calls_out: true,
                service: "auth-service".to_owned(),
                attributes: BTreeMap::new(),
            }],
            logs: Vec::new(),
            cut: None,
        };
        assert_eq!(report.took().to_string(), "40 µs");
        assert!((report.end() - 0.04).abs() < f64::EPSILON);
    }
}
