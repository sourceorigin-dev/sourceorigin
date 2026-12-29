//! The settings form's warning, in the console and on the dashboard.

use super::ClientRow;
use crate::{
    admin::{OperatorDraft, Registration, client_registration},
    developers::{AppSettingsState, app_settings},
};
use sourceorigin_common::{
    ClientId,
    clients::{ClientKind, ClientStatus},
};
use topcoat::{
    context::Cx,
    view::{ViewExt, view},
};

/// Both pages with a client's settings form name the scopes saving it removes,
/// those auth no longer defines and no others, and warn of nothing without one.
#[tokio::test]
async fn settings_name_the_scopes_saving_removes() {
    let id: ClientId = "notes".parse().expect("client ID");
    for (scopes, warning) in [
        (
            ["openid", "old:scope", "email", "older:scope"].as_slice(),
            Some("no longer defines: <code>old:scope older:scope</code>"),
        ),
        (["openid", "email"].as_slice(), None),
    ] {
        let scopes: Vec<_> = scopes.iter().copied().map(str::to_owned).collect();
        let client = ClientRow {
            id: &id,
            name: "Notes",
            kind: ClientKind::Public,
            status: ClientStatus::Enabled,
            redirect_uris: &[],
            post_logout_uris: &[],
            allowed_scopes: &scopes,
            grant_types: &[],
            require_pushed_authorization_requests: false,
            backchannel_logout_uri: None,
            last_used_at: None,
        };
        let state = AppSettingsState::default();
        let settings = OperatorDraft::of(&client, false);
        let registration = Registration::Edit {
            client: &client,
            name: client.name,
            open: false,
        };
        let cx = Cx::default();
        let console = Box::pin(
            view! { cx =>
                app_settings(
                    page: "/settings",
                    client: client,
                    registration_access: false,
                    state: &state,
                    confirmed: true,
                )
            }
            .single(),
        )
        .await
        .expect("the console's page")
        .render(&cx);
        let dashboard = Box::pin(view! { cx =>
            client_registration(registration: registration, settings: &settings, action: "/settings")
        }
        .single())
        .await
        .expect("the dashboard's page")
        .render(&cx);
        for page in [console, dashboard] {
            assert_eq!(page.contains("notice warning"), warning.is_some(), "{page}");
            assert!(page.contains(warning.unwrap_or_default()), "{page}");
        }
    }
}
