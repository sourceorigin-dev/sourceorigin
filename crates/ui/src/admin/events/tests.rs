//! Which events a feed marks as worth a look.

use super::EventRow;
use chrono::Utc;
use serde_json::json;
use sourceorigin_common::{EventId, UserId, admin::Event};

/// An event is marked for what happened, or for an operator having done it, never
/// for a word in its kind; one this release does not know is always marked.
#[test]
fn an_event_is_marked_by_what_happened_and_who_did_it() {
    let user = json!({"type": "user", "user_id": UserId::new(), "session_id": null});
    let operator = json!({"type": "cli", "os_user": "jane", "host": "ops"});
    let withdrawn = json!({"kind": "consent_revoked", "data": {"client_id": "notes"}});
    let scheduled = json!({
        "kind": "account_deletion_scheduled",
        "data": {"purge_after": Utc::now()},
    });
    for (actor, event, worrying) in [
        (&user, &withdrawn, false),
        (&operator, &withdrawn, true),
        (&user, &scheduled, true),
        (&user, &json!({"kind": "from_a_newer_release"}), true),
    ] {
        let event = Event {
            id: EventId::new(),
            occurred_at: Utc::now(),
            actor: actor.clone(),
            administrator: None,
            subject: None,
            trace_id: None,
            event: event.clone(),
            reason: None,
            ip: None,
            device: None,
            erased: false,
        };
        let row = EventRow {
            event: &event,
            page: String::new(),
            account: None,
            actor: None,
            trace: None,
        };
        assert_eq!(row.worrying(), worrying, "{event:?}");
    }
}
