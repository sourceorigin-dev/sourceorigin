//! What a database error shows when logged.
use super::*;

/// A stored value that does not decode is never quoted.
#[test]
fn decode_failures_leave_out_the_value() {
    let decoded = serde_json::from_str::<u8>(r#""alice@example.com""#);
    let error = DatabaseError::InvalidStoredData {
        column: "payload".into(),
        source: decoded.expect_err("not a number").into(),
    };
    assert_eq!(
        format!("{error:?}"),
        "stored column payload is invalid: JSON that does not match its type at line 1 \
         column 19"
    );
    let decoded = serde_json::from_value::<u8>("alice@example.com".into());
    let error = DatabaseError::InvalidStoredData {
        column: "payload".into(),
        source: decoded.expect_err("not a number").into(),
    };
    assert_eq!(
        format!("{error:?}"),
        "stored column payload is invalid: JSON that does not match its type"
    );
}

/// A driver error whose `Debug`, like `PostgreSQL`'s, quotes the values.
#[derive(Debug, Error)]
#[error("{message}")]
struct Duplicate {
    /// Like `PgDatabaseError`'s `message`, which names the constraint.
    message: &'static str,
    /// Like `PgDatabaseError`'s `detail`, which quotes the values.
    detail: &'static str,
}

impl sqlx::error::DatabaseError for Duplicate {
    fn message(&self) -> &str {
        self.message
    }

    fn as_error(&self) -> &(dyn StdError + Send + Sync + 'static) {
        self
    }

    fn as_error_mut(&mut self) -> &mut (dyn StdError + Send + Sync + 'static) {
        self
    }

    fn into_error(self: Box<Self>) -> Box<dyn StdError + Send + Sync + 'static> {
        self
    }

    fn kind(&self) -> sqlx::error::ErrorKind {
        sqlx::error::ErrorKind::UniqueViolation
    }
}

/// `Debug` is the error chain: its messages, never the driver's details.
#[test]
fn debug_leaves_out_driver_details() {
    let detail = "Key (address)=(alice@example.com) already exists.";
    let error = DatabaseError::Conflict(Box::new(sqlx::Error::Database(Box::new(Duplicate {
        message: "duplicate key value violates unique constraint \"emails_address_key\"",
        detail,
    }))));
    let debug = format!("{error:?}");
    assert!(!debug.contains(detail), "{debug}");
    assert_eq!(
        debug,
        "the operation conflicts with existing data: error returned from database: duplicate \
         key value violates unique constraint \"emails_address_key\": duplicate key value \
         violates unique constraint \"emails_address_key\""
    );
}
