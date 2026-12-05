//! How signals declare their tables, and what `migrate` runs for them.

use super::Signal;
use sourceorigin_common::{ClientId, EventId, TraceId};

crate::signal! {
    /// A request refused by a rate limit, with a column of every type.
    struct Throttled in "throttled", kept 30 days, ordered by (category) {
        /// Its rate category.
        category: &'static str,
        /// How many requests it refused.
        refused: u64,
        /// Whether it was the first.
        first: bool,
        /// A byte.
        tiny: u8,
        /// A short.
        short: u16,
        /// A word.
        word: u32,
        /// A signed number.
        signed: i64,
        /// A fraction.
        fraction: f64,
        /// A vocabulary value, if any.
        maybe: Option<&'static str>,
        /// A client.
        client: ClientId,
        /// A client, if any.
        maybe_client: Option<ClientId>,
        /// An event.
        event: EventId,
        /// A trace, if any.
        trace: Option<TraceId>,
    }
}

impl Throttled {
    /// A row with every column set.
    fn new(category: &'static str, refused: u64) -> Self {
        Self {
            category,
            refused,
            first: true,
            tiny: 1,
            short: 2,
            word: 3,
            signed: -4,
            fraction: 0.5,
            maybe: Some("value"),
            client: ClientId::generated(&[1; 32]),
            maybe_client: Some(ClientId::generated(&[2; 32])),
            event: EventId::new(),
            trace: TraceId::from_bytes([7; 16]),
        }
    }
}

/// A table's statements create it with every column, sorted by its keys then its
/// time, and then bring an existing table to the declaration.
#[test]
fn a_signal_declares_its_table() {
    insta::assert_snapshot!(Throttled::TABLE.statements().join(";\n\n"));
}

/// A capture sees a recorded row's columns, without its time.
#[test]
fn a_capture_sees_recorded_rows() {
    let capture = super::AnalyticsCapture::start();
    let row = Throttled::new("login", 2);
    row.record();
    let rows = capture.rows("throttled");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["category"], "login");
    assert_eq!(rows[0]["client"], row.client.as_str());
    assert_eq!(rows[0]["trace"], "07".repeat(16));
}

/// A product row keeps only its day.
#[test]
fn a_product_row_keeps_only_its_day() {
    use super::writer::Stamp;
    assert!(Stamp::Day.now().ends_with(" 00:00:00.000"));
    assert_eq!(
        Stamp::Millisecond.now().len(),
        "2026-01-01 00:00:00.000".len()
    );
}

/// A product table's rows wait for the hour, and then go first.
#[test]
fn product_rows_wait_for_the_hour_then_go_first() {
    use super::writer::{Batches, Stamp, Writer};
    let row = || vec!["{}".to_owned()];
    let mut batches: Batches = [
        ("requests", (Stamp::Millisecond, row())),
        ("passkeys_used", (Stamp::Day, row())),
    ]
    .into();
    let tables = |due: Vec<(&'static str, Vec<String>)>| {
        due.into_iter().map(|(table, _)| table).collect::<Vec<_>>()
    };
    assert_eq!(tables(Writer::due(&mut batches, false)), ["requests"]);
    batches.get_mut("requests").expect("requests").1 = row();
    assert_eq!(
        tables(Writer::due(&mut batches, true)),
        ["passkeys_used", "requests"]
    );
}

/// Product rows go an hour after they last went, so a writer paused for hours
/// sends them once, not on every tick after.
#[test]
fn product_rows_go_once_after_a_pause() {
    use super::writer::{PRODUCT_INTERVAL, ProductsDue};
    let start = tokio::time::Instant::now();
    let mut due = ProductsDue::after(start);
    assert!(!due.reached(start));
    let late = start + PRODUCT_INTERVAL * 3;
    assert!(due.reached(late));
    assert!(!due.reached(late + std::time::Duration::from_secs(1)));
    assert!(due.reached(late + PRODUCT_INTERVAL));
}

/// A store of a ClickHouse nothing listens on.
fn unreachable() -> super::Store {
    super::Store::new(
        sourceorigin_common::config::Variable::new("TEST"),
        "http://writer@127.0.0.1:9/analytics",
        "password".into(),
    )
    .expect("a valid URL")
}

/// An insert, a read, an operator's query and a statement to a ClickHouse
/// nothing listens on each say it is unreachable.
#[tokio::test]
async fn an_unreachable_clickhouse_is_unreachable_to_every_request() {
    let store = unreachable();
    let inserted = store
        .insert("throttled", bytes::Bytes::from_static(b"{}"))
        .await;
    let read = store
        .query("SELECT ?fields FROM throttled")
        .rows::<Refused>()
        .await
        .map(drop);
    let rows = store.rows("SELECT 1").await.map(drop);
    let migrated = store.migrate(&[], None, None).await;
    let answered: Vec<_> = [
        ("insert", inserted),
        ("read", read),
        ("rows", rows),
        ("migrate", migrated),
    ]
    .into_iter()
    .filter(|(_, result)| !matches!(result, Err(super::StoreError::Unreachable(_))))
    .collect();
    assert!(answered.is_empty(), "{answered:?}");
}

/// A table at its limit drops its own rows, while another table's still queue.
#[tokio::test]
async fn a_full_table_drops_only_its_own_rows() {
    use super::writer::{DROPPED, QUEUE, QUEUED};
    use std::sync::atomic::Ordering;
    let _writer = super::Writer::start(unreachable()).expect("the first writer");
    for _ in 0..=QUEUE {
        Throttled::new("login", 1).record();
    }
    let other = EventId::new();
    Other { event: other }.record();
    let queued = QUEUED.lock().expect("unpoisoned").clone();
    assert_eq!(queued["throttled"], QUEUE);
    assert_eq!(queued["other"], 1);
    assert_eq!(DROPPED.load(Ordering::Relaxed), 1);
}

crate::signal! {
    /// Another table's row.
    struct Other in "other", kept 1 days, ordered by () {
        /// An event.
        event: EventId,
    }
}

/// A row the reader reads back.
#[derive(clickhouse::Row, serde::Deserialize)]
struct Refused {
    /// Requests refused.
    refused: u64,
}

/// `migrate` creates a signal's table, again without error, a writer that may
/// insert rows but read none, and a reader that may read them, bound to its
/// parameters, spans included, or by a query of an operator's own, but insert
/// none; a recorded row reaches the table once flushed.
#[tokio::test]
#[ignore = "needs TEST_ANALYTICS_URL, a scratch ClickHouse: run `just analytics test`"]
async fn migrate_provisions_a_writer_that_only_inserts_and_a_reader_that_only_reads() {
    let owner = super::Store::test();
    let writer = owner.as_user("test_writer", "writer-password");
    let reader = owner.as_user("test_reader", "reader-password");
    for _ in 0..2 {
        owner
            .migrate(&[Throttled::TABLE], Some(&writer), Some(&reader))
            .await
            .expect("migrated");
    }
    let started = super::Writer::start(writer.clone()).expect("the first writer");
    let row = Throttled::new("login", 3);
    row.record();
    started.flush().await;
    let stored = owner
        .select(&format!(
            "SELECT category, refused FROM throttled WHERE event = '{}'",
            row.event
        ))
        .await
        .expect("selected");
    assert_eq!(stored, "login\t3");
    let unknown = writer
        .insert(
            "throttled",
            bytes::Bytes::from_static(br#"{"category": "login", "unknown": 1}"#),
        )
        .await;
    assert!(
        matches!(unknown, Err(super::StoreError::Insert { .. })),
        "a row naming a column the table lacks is refused"
    );
    assert!(
        writer
            .select("SELECT count() FROM throttled")
            .await
            .is_err(),
        "the writer may not read"
    );
    let read: Vec<Refused> = reader
        .query("SELECT ?fields FROM throttled WHERE event = {event:UUID}")
        .param("event", row.event.to_string())
        .rows()
        .await
        .expect("read");
    let mismatched = reader
        .query("SELECT toString(refused) AS refused FROM throttled")
        .rows::<Refused>()
        .await;
    assert!(
        matches!(
            mismatched,
            Err(super::StoreError::Query {
                source: clickhouse::error::Error::SchemaMismatch(_),
                ..
            })
        ),
        "a column of another type is refused"
    );
    assert_eq!(read.iter().map(|row| row.refused).collect::<Vec<_>>(), [3]);
    let inserted = reader
        .insert("throttled", bytes::Bytes::from_static(b"{}"))
        .await;
    assert!(inserted.is_err(), "the reader may not insert");
    assert!(
        reader.select("SELECT count() FROM spans").await.is_ok(),
        "the reader reads what one request did, for the trace page"
    );
    let rows = reader
        .rows(&format!(
            "SELECT category, refused FROM throttled WHERE event = '{}';",
            row.event
        ))
        .await
        .expect("rows");
    assert_eq!(
        serde_json::Value::from(rows),
        serde_json::json!([{"category": "login", "refused": 3}])
    );
    for refused in [
        "SELECT 1 AS x FORMAT TSV",
        "SELECT 1 AS x FORMAT JSONStringsEachRow",
        "INSERT INTO throttled (category, refused) VALUES ('login', 1)",
    ] {
        let rows = reader.rows(refused).await;
        assert!(rows.is_err(), "only reads: {refused}");
    }
    let waits = reader
        .rows("SELECT getSetting('http_wait_end_of_query') AS waits;\r\n")
        .await
        .expect("the reader's settings");
    assert_eq!(
        serde_json::Value::from(waits),
        serde_json::json!([{"waits": true}]),
        "the reader waits for a query's end, so a limit is an error, not part of the rows"
    );
}
