//! Telemetry for service executables: logs on stderr always, and, when
//! `ANALYTICS_URL` names a ClickHouse database, OpenTelemetry spans and logs as
//! its `spans` and `logs` rows, and analytics rows in tables of their own.
//!
//! Features use it four ways:
//!
//! - **Spans and logs:** the `tracing` macros. Every request and job run has a
//!   trace, and each log line inside it carries its trace ID, on stderr and in
//!   exported logs.
//! - **HTTP servers:** [`HttpTelemetry`] gives each request of a router one server
//!   span, an access log line and a `requests` row, but a quiet route's, such as
//!   a health probe's, which only logs.
//! - **HTTP clients:** [`SendTraced::send_traced`] sends a `reqwest` request in a
//!   client span.
//! - **Analytics:** a [`signal!`] row, recorded with
//!   [`Signal::record`](analytics::Signal::record) and kept in ClickHouse, whose
//!   fields can only be numbers, vocabularies and pseudonymous IDs. What a
//!   metric would count or measure is a row, and a chart is a query.
//!
//! Everything a span or log line holds is stored. Never record a secret, a
//! request path or query string, or a request header.
#![warn(clippy::print_stdout, clippy::print_stderr)]

extern crate self as sourceorigin_telemetry;

/// Typed rows stored in ClickHouse.
pub mod analytics;
/// Spans and log records as rows of ClickHouse's `spans` and `logs`.
mod export;
/// Server spans, access logs and `requests` rows for axum routers.
mod http;

/// In-memory capture of what tests would export.
#[cfg(any(test, feature = "test-util"))]
mod capture;

#[cfg(any(test, feature = "test-util"))]
pub use capture::Capture;
pub use export::{Export, ExportError, SpanKind, SpanStatus};
pub use http::{HttpTelemetry, RequestServed};
/// What `signal!` derives with, so its callers need no serde of their own.
#[doc(hidden)]
pub use serde as __serde;
pub use sourceorigin_common::SendTraced;

use analytics::{Store, Writer as AnalyticsWriter};
use export::{LogRows, Source, SpanRows};
use opentelemetry::{KeyValue, trace::TraceContextExt};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_sdk::{
    Resource, error::OTelSdkError, logs::SdkLoggerProvider, trace::SdkTracerProvider,
};
use sourceorigin_common::{
    ErrorChain, TraceId,
    config::{ConfigurationError, Variable},
};
use std::{io::IsTerminal, time::Duration};
use thiserror::Error;
use tracing::{Metadata, Subscriber, subscriber::Interest};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::{
    EnvFilter, Layer,
    field::{RecordFields, Visit},
    filter::{FilterFn, LevelFilter, ParseError},
    fmt::{FormatFields, format::Writer},
    layer::SubscriberExt,
    util::SubscriberInitExt,
};

/// Instrumentation scope of every tracer.
const SCOPE: &str = "sourceorigin";
/// Added to every filter: this crate's spans and access logs, the client spans of
/// [`SendTraced`], and the SDK's own warnings, such as failed exports.
const OWN_DIRECTIVES: &str =
    "sourceorigin_telemetry=info,sourceorigin_common=info,opentelemetry=warn";
/// Targets never exported as logs: the SDK, which logs its own failures, and the
/// ClickHouse client and HTTP stack export inserts run on, outside the SDK's
/// suppression of its own telemetry. Exporting either would feed the exporter its
/// own traffic. They still log to stderr.
const UNEXPORTED_TARGETS: [&str; 3] = ["opentelemetry", "clickhouse", "hyper"];
/// What is logged; an unparseable value fails `init` rather than being ignored.
const LOG_FILTER: Variable = Variable::new("RUST_LOG");
/// Resource attribute naming the service.
const SERVICE_NAME: &str = "service.name";
/// Resource attribute naming this process, so replicas and command-line runs of
/// one service tell their spans and logs apart.
const INSTANCE_ID: &str = "service.instance.id";

/// Failures installing or flushing telemetry.
#[derive(Debug, Error)]
pub enum TelemetryError {
    /// The service's default log filter does not parse.
    #[error("invalid default log filter")]
    Filter(#[from] ParseError),
    /// `RUST_LOG` could not be read.
    #[error(transparent)]
    LogFilter(#[from] ConfigurationError),
    /// `RUST_LOG` is not a valid filter.
    #[error("RUST_LOG is invalid")]
    InvalidLogFilter(#[source] ParseError),
    /// Export could not start, and [`Export::Required`] was asked.
    #[error(transparent)]
    Export(#[from] ExportError),
    /// Another subscriber is already installed.
    #[error("a tracing subscriber is already installed")]
    Installed(#[from] tracing_subscriber::util::TryInitError),
    /// Pending telemetry could not be flushed at shutdown.
    #[error("could not flush telemetry")]
    Flush(#[from] OTelSdkError),
    /// The flush panicked.
    #[error("telemetry flush panicked")]
    Panicked(#[from] tokio::sync::oneshot::error::RecvError),
    /// The flush did not finish in time, so what was still pending is lost.
    #[error("telemetry flush did not finish within {0:?}")]
    TimedOut(Duration, #[source] tokio::time::error::Elapsed),
    /// `ANALYTICS_URL` or `ANALYTICS_PASSWORD` is invalid, and
    /// [`Export::Required`] was asked.
    #[error("invalid analytics configuration")]
    Analytics(#[source] ConfigurationError),
}

/// A service's installed telemetry. Spans always get trace IDs; exporters exist
/// only while `ANALYTICS_URL` is set (see [`Export`]). The SDK reads the other
/// variables: `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, and
/// `OTEL_TRACES_SAMPLER` and its `_ARG`.
///
/// Incoming `traceparent` headers are ignored: a public caller must not choose the
/// trace IDs that recorded events keep.
#[must_use = "call `shutdown` to flush pending telemetry"]
pub struct Telemetry {
    /// Assigns trace IDs, and exports spans when exporting.
    tracer: SdkTracerProvider,
    /// Exports logs, when exporting.
    logger: Option<SdkLoggerProvider>,
    /// Sends analytics rows, when `ANALYTICS_URL` is set.
    analytics: Option<AnalyticsWriter>,
}

impl Telemetry {
    /// Installs telemetry for `service`, the default `service.name`. Logs are
    /// filtered by `RUST_LOG`, or else `default_filter`; spans always by
    /// `default_filter`, so quieter logs never lose traces. When export cannot
    /// start, `export` says whether that fails or only logs to stderr, with a
    /// warning. Call it first, inside the tokio runtime: rows recorded before
    /// are discarded.
    ///
    /// # Errors
    /// Fails on an invalid filter, when a subscriber is already installed, and when
    /// [`Export::Required`] export or analytics cannot start.
    pub fn init(
        service: &'static str,
        default_filter: &str,
        export: Export,
    ) -> Result<Self, TelemetryError> {
        let logs = LOG_FILTER
            .optional()?
            .map(|value| value.parse::<EnvFilter>())
            .transpose()
            .map_err(TelemetryError::InvalidLogFilter)?;
        http::SERVICE.set(service).ok();
        let resource = Self::resource(service);
        let attribute = |key: &'static str| {
            resource
                .get(&key.into())
                .map_or_else(String::new, |value| value.as_str().into_owned())
        };
        let source = Store::from_environment()
            .map_err(ExportError::from)
            .and_then(|store| {
                store
                    .map(|store| {
                        Source::new(store, &attribute(SERVICE_NAME), &attribute(INSTANCE_ID))
                    })
                    .transpose()
            });
        let (source, unavailable) = match source {
            Ok(source) => (source, None),
            Err(error) if export == Export::Optional => (None, Some(error)),
            Err(error) => return Err(error.into()),
        };
        let mut tracer = SdkTracerProvider::builder().with_resource(resource.clone());
        let (mut logger, mut analytics) = (None, None);
        if let Some(source) = source {
            analytics = AnalyticsWriter::start(source.store());
            tracer = tracer.with_batch_exporter(SpanRows(source.clone()));
            logger = Some(
                SdkLoggerProvider::builder()
                    .with_resource(resource)
                    .with_batch_exporter(LogRows(source))
                    .build(),
            );
        }
        let telemetry = Self {
            tracer: tracer.build(),
            logger,
            analytics,
        };
        Self::subscriber(
            &telemetry.tracer,
            telemetry.logger.as_ref(),
            default_filter,
            logs,
        )?
        .try_init()?;
        if let Some(error) = unavailable {
            tracing::warn!(
                error = %ErrorChain(&error),
                "telemetry export could not start; logging to stderr only"
            );
        }
        Ok(telemetry)
    }

    /// Sends queued analytics rows while it flushes and stops every exporter;
    /// call it once the service stopped serving. It gives up after `within`, so a
    /// slow or unreachable ClickHouse cannot hold up an exit, such as a
    /// container's stop.
    ///
    /// # Errors
    /// Returns the first provider that failed to flush, or that the flush took
    /// longer than `within`.
    pub async fn shutdown(self, within: Duration) -> Result<(), TelemetryError> {
        let Self {
            tracer,
            logger,
            analytics,
        } = self;
        let (flushed, result) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let tracer = tracer.shutdown();
            let logger = logger.map_or(Ok(()), |logger| logger.shutdown());
            flushed.send(tracer.and(logger)).ok();
        });
        let analytics = async {
            if let Some(analytics) = &analytics {
                analytics.flush().await;
            }
        };
        let ((), flushed) = tokio::time::timeout(within, async { tokio::join!(analytics, result) })
            .await
            .map_err(|source| TelemetryError::TimedOut(within, source))?;
        Ok(flushed??)
    }

    /// The trace ID of the current span, e.g. to keep with what a request records.
    #[must_use]
    pub fn current_trace_id() -> Option<TraceId> {
        Self::trace_id(&tracing::Span::current())
    }

    /// The trace ID of `span`, unless telemetry is not installed or filters it out.
    fn trace_id(span: &tracing::Span) -> Option<TraceId> {
        let context = span.context();
        let span = context.span();
        let span = span.span_context();
        span.is_valid()
            .then(|| TraceId::from_bytes(span.trace_id().to_bytes()))
            .flatten()
    }

    /// The SDK's resource from `OTEL_SERVICE_NAME` and `OTEL_RESOURCE_ATTRIBUTES`,
    /// named `service` when neither names it, and with a new UUID as this
    /// process's `service.instance.id` unless they give one.
    #[cfg_attr(
        dylint_lib = "standard_lints",
        expect(
            string_literal_logic,
            reason = "the SDK says it found no name only by `unknown_service`, the text it names the service in its place"
        )
    )]
    fn resource(service: &'static str) -> Resource {
        let detected = Resource::builder().build();
        let named = detected
            .get(&SERVICE_NAME.into())
            .is_some_and(|name| !name.as_str().starts_with("unknown_service"));
        let mut defaults = Vec::new();
        if !named {
            defaults.push(KeyValue::new(SERVICE_NAME, service));
        }
        if detected.get(&INSTANCE_ID.into()).is_none() {
            defaults.push(KeyValue::new(
                INSTANCE_ID,
                analytics::Instance::current().as_str().to_owned(),
            ));
        }
        Resource::builder().with_attributes(defaults).build()
    }

    /// The layers `init` installs: spans to `tracer`, filtered by `default_filter`;
    /// compact stderr lines and, with a `logger`, exported logs, filtered by
    /// `logs` or else `default_filter`. Tests capture through the same layers.
    fn subscriber(
        tracer: &SdkTracerProvider,
        logger: Option<&SdkLoggerProvider>,
        default_filter: &str,
        logs: Option<EnvFilter>,
    ) -> Result<impl Subscriber + Send + Sync + 'static, TelemetryError> {
        let directives = format!("{default_filter},{OWN_DIRECTIVES}");
        let logs = match logs {
            Some(logs) => logs,
            None => EnvFilter::try_new(&directives)?,
        };
        let spans = tracing_opentelemetry::layer()
            .with_tracer(opentelemetry::trace::TracerProvider::tracer(tracer, SCOPE))
            .with_filter(EnvFilter::try_new(&directives)?);
        let exported = logger.map(|logger| {
            OpenTelemetryTracingBridge::new(logger).with_filter(FilterFn::new(|metadata| {
                !UNEXPORTED_TARGETS
                    .iter()
                    .any(|target| metadata.target().starts_with(target))
            }))
        });
        let stderr = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_ansi(std::io::stderr().is_terminal())
            .with_target(false)
            .compact()
            .fmt_fields(StderrFields);
        Ok(tracing_subscriber::registry()
            .with(spans)
            .with(stderr.and_then(exported).with_filter(logs))
            .with(Recheck))
    }
}

/// Makes every callsite ask the filters each time. Per-layer filters keep their
/// decisions in a thread-local that only such a check overwrites, and a callsite
/// cached as always enabled skips it. It would read what a check no event followed
/// left, e.g. `LogTracer`'s for a dependency's `log::log_enabled!`, and reach no
/// layer: a span lost that way splits its trace.
struct Recheck;

impl<S: Subscriber> Layer<S> for Recheck {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::sometimes()
    }

    /// No opinion: the filters below decide the most verbose level.
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::OFF)
    }
}

/// Formats the fields of stderr lines as `key=value`, leaving out `otel.*`: those
/// only name and type exported spans.
struct StderrFields;

impl<'writer> FormatFields<'writer> for StderrFields {
    fn format_fields<R: RecordFields>(
        &self,
        writer: Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        let mut visitor = StderrVisitor {
            writer,
            separator: "",
            result: Ok(()),
        };
        fields.record(&mut visitor);
        visitor.result
    }
}

/// Writes one line's fields, separated by spaces.
struct StderrVisitor<'writer> {
    /// The line.
    writer: Writer<'writer>,
    /// Written before the next field: nothing before the first.
    separator: &'static str,
    /// The first write failure.
    result: std::fmt::Result,
}

impl Visit for StderrVisitor<'_> {
    #[cfg_attr(
        dylint_lib = "standard_lints",
        expect(
            string_literal_logic,
            reason = "a field's name is free text any event chooses: `message` and `otel.*` are tracing's and OpenTelemetry's conventions"
        )
    )]
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let separator = self.separator;
        let written = match field.name() {
            name if name.starts_with("otel.") => return,
            "message" => write!(self.writer, "{separator}{value:?}"),
            name => write!(self.writer, "{separator}{name}={value:?}"),
        };
        self.separator = " ";
        self.result = self.result.and(written);
    }
}

#[cfg(test)]
mod tests {
    //! How the installed layers filter.
    use super::*;
    use tracing::{Callsite, Level, metadata::Kind};

    /// A span right after a check that no event followed is still exported, as
    /// after `log::log_enabled!` in a dependency, which `LogTracer` forwards.
    #[test]
    fn a_span_after_a_refused_check_is_exported() {
        let capture = Telemetry::capture("sourceorigin_telemetry=info");
        let refused = tracing::callsite!(
            name: "refused",
            kind: Kind::EVENT,
            target: "elsewhere",
            level: Level::INFO,
            fields: []
        );
        tracing::dispatcher::get_default(|dispatch| dispatch.enabled(refused.metadata()));
        drop(tracing::info_span!("exported"));
        let spans = capture.spans();
        assert_eq!(
            spans
                .iter()
                .map(|span| span.name.as_ref())
                .collect::<Vec<_>>(),
            ["exported"]
        );
    }
}
