//! What a test would export, captured in memory through the production layers,
//! and the scratch ClickHouse an analytics test writes to.
#![expect(
    clippy::expect_used,
    reason = "test-only helpers, which panic on failure as the `# Panics` sections document"
)]

use crate::{Telemetry, analytics::Store};
use opentelemetry::KeyValue;
use opentelemetry_sdk::{
    logs::{InMemoryLogExporter, SdkLogRecord, SdkLoggerProvider},
    trace::{InMemorySpanExporter, SdkTracerProvider, SpanData},
};
use secrecy::SecretString;
use sourceorigin_common::config::Variable;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::util::SubscriberInitExt;

/// Spans and logs exported on this thread since [`Telemetry::capture`], until dropped.
pub struct Capture {
    /// Receives each span as it ends.
    spans: InMemorySpanExporter,
    /// Receives each log record as it is emitted.
    logs: InMemoryLogExporter,
    /// Keeps the tracer alive.
    _tracer: SdkTracerProvider,
    /// Keeps the logger alive.
    _logger: SdkLoggerProvider,
    /// Uninstalls the subscriber when dropped.
    _guard: DefaultGuard,
}

impl Telemetry {
    /// Captures what this thread exports until the result drops, filtered by
    /// `default_filter` as [`Self::init`] would. A test on a current-thread
    /// runtime captures every request it sends to an in-process router.
    ///
    /// # Panics
    /// Panics if `default_filter` does not parse.
    #[must_use]
    pub fn capture(default_filter: &str) -> Capture {
        let spans = InMemorySpanExporter::default();
        let logs = InMemoryLogExporter::default();
        let tracer = SdkTracerProvider::builder()
            .with_simple_exporter(spans.clone())
            .build();
        let logger = SdkLoggerProvider::builder()
            .with_simple_exporter(logs.clone())
            .build();
        let guard = Self::subscriber(&tracer, Some(&logger), default_filter, None)
            .expect("valid default filter")
            .set_default();
        Capture {
            spans,
            logs,
            _tracer: tracer,
            _logger: logger,
            _guard: guard,
        }
    }
}

impl Capture {
    /// Every finished span.
    ///
    /// # Panics
    /// Panics if the exporter's lock is poisoned.
    #[must_use]
    pub fn spans(&self) -> Vec<SpanData> {
        self.spans.get_finished_spans().expect("captured spans")
    }

    /// Every emitted log record.
    ///
    /// # Panics
    /// Panics if the exporter's lock is poisoned.
    #[must_use]
    pub fn logs(&self) -> Vec<SdkLogRecord> {
        self.logs
            .get_emitted_logs()
            .expect("captured logs")
            .into_iter()
            .map(|log| log.record)
            .collect()
    }

    /// Every exported string: span names, attributes and events, each attribute
    /// as `key=value`, then every log record as [`Self::log_lines`] writes it.
    ///
    /// # Panics
    /// Panics if an exporter's lock is poisoned.
    #[must_use]
    pub fn exported_text(&self) -> Vec<String> {
        let mut text = Vec::new();
        for span in self.spans() {
            text.push(span.name.to_string());
            text.extend(Self::pairs(&span.attributes));
            for event in span.events.iter() {
                text.push(event.name.to_string());
                text.extend(Self::pairs(&event.attributes));
            }
        }
        text.extend(self.log_lines());
        text
    }

    /// Every emitted log record as one line: its severity, such as `ERROR`, its
    /// body, then each attribute as `key=value`, separated by spaces.
    ///
    /// # Panics
    /// Panics if the exporter's lock is poisoned.
    #[must_use]
    pub fn log_lines(&self) -> Vec<String> {
        self.logs()
            .iter()
            .map(|log| {
                log.severity_text()
                    .map(str::to_owned)
                    .into_iter()
                    .chain(log.body().map(|body| format!("{body:?}")))
                    .chain(
                        log.attributes_iter()
                            .map(|(key, value)| format!("{key}={value:?}")),
                    )
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    /// A span's or event's `attributes`, each as `key=value`.
    fn pairs(attributes: &[KeyValue]) -> impl Iterator<Item = String> + '_ {
        attributes
            .iter()
            .map(|attribute| format!("{}={}", attribute.key, attribute.value))
    }
}

impl Store {
    /// The database `TEST_ANALYTICS_URL` names, as its owner, with the
    /// `TEST_ANALYTICS_PASSWORD` password; `just analytics scratch` sets both.
    /// Each request waits up to a minute for ClickHouse, which a loaded machine
    /// can take, where the service waits 10 seconds.
    ///
    /// # Panics
    /// Panics when either is unset or malformed.
    #[must_use]
    pub fn test() -> Self {
        let url = Variable::new("TEST_ANALYTICS_URL");
        let value = url
            .required()
            .expect("TEST_ANALYTICS_URL names a scratch ClickHouse");
        let password = Variable::new("TEST_ANALYTICS_PASSWORD")
            .required()
            .expect("TEST_ANALYTICS_PASSWORD is its owner's password");
        Self::new(url, &value, SecretString::from(password))
            .expect("a valid TEST_ANALYTICS_URL")
            .with_timeout(std::time::Duration::from_mins(1))
    }
}
