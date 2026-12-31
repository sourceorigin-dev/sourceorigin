//! What a feed says of an event, and which it marks as worth a look.

use super::{EventRow, event_rows};
use chrono::Utc;
use serde_json::json;
use sourceorigin_common::{ClientRef, EventId, UserId, admin::Event};
use topcoat::{
    context::Cx,
    view::{ViewExt, view},
};

/// An event is marked for what happened, or for an operator having done it, never
/// for a word in its kind. One of a kind or payload version this release does not
/// know is named by its kind, and always marked. Names people chose are
/// isolated from the words around them, in what happened and in who did it.
#[tokio::test]
async fn an_event_is_marked_by_what_happened_and_who_did_it() {
    let user = json!({"type": "user", "user_id": UserId::new(), "session_id": null});
    let operator = json!({"type": "cli", "os_user": "jane", "host": "ops"});
    let app = json!({"type": "client", "client_id": "c_notes"});
    let withdrawn = json!({"kind": "consent_revoked", "data": {"client_id": "c_notes"}});
    let scheduled = json!({
        "kind": "account_deletion_scheduled",
        "data": {"purge_after": Utc::now()},
    });
    let mut newer = withdrawn.clone();
    newer["version"] = json!(2);
    let unknown = json!({"kind": "from_a_newer_release", "version": 1, "data": {}});
    let from = "Access withdrawn from “<bdi>Notes</bdi>”";
    for (actor, event, title, by, mark) in [
        (&user, &withdrawn, from, "the account", "Routine"),
        (
            &app,
            &withdrawn,
            from,
            "the app “<bdi>Notes</bdi>”",
            "Routine",
        ),
        (
            &operator,
            &withdrawn,
            from,
            "<bdi>jane</bdi>@<bdi>ops</bdi>",
            "Worth a look",
        ),
        (
            &user,
            &scheduled,
            "Account deletion scheduled",
            "the account",
            "Worth a look",
        ),
        (
            &user,
            &newer,
            "consent revoked",
            "the account",
            "Worth a look",
        ),
        (
            &user,
            &unknown,
            "from a newer release",
            "the account",
            "Worth a look",
        ),
    ] {
        let event = Event {
            id: EventId::new(),
            occurred_at: Utc::now(),
            actor: actor.clone(),
            administrator: None,
            user: None,
            subject: None,
            client: Some(ClientRef {
                id: "c_notes".parse().expect("client ID"),
                name: Some("Notes".to_owned()),
            }),
            api: None,
            trace_id: None,
            event: event.clone(),
            reason: None,
            ip: None,
            device: None,
            erased: false,
        };
        let rows = &[EventRow {
            event: &event,
            page: String::new(),
            account: None,
            client: None,
            api: None,
            actor: None,
            trace: None,
        }];
        let cx = Cx::default();
        let feed = view! { cx => event_rows(rows: rows) }
            .single()
            .await
            .expect("the feed")
            .render(&cx);
        assert!(feed.contains(&format!(">{title}</a>")), "{title}: {feed}");
        assert!(feed.contains(&format!("{by}</span></li>")), "{by}: {feed}");
        assert!(
            feed.contains(&format!(r#"title="{mark}""#)),
            "{mark}: {feed}"
        );
    }
}
