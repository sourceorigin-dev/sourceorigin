//! The OIDC clients operators and administrators register.

use super::*;
use sourceorigin_common::clients::{ClientKind, CreatedVia};

/// A client records where it was registered: on the dashboard by an
/// administrator, at the terminal by an operator.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn clients_record_where_they_were_registered() {
    let harness = Harness::new().await;
    let admin = harness.admin().await;
    for (operator, via) in [
        (operator(admin, Utc::now()), CreatedVia::Dashboard),
        (cli(), CreatedVia::Cli),
    ] {
        let client = crate::tests::registration(ClientKind::Public, "https://app.example");
        harness
            .service()
            .create_client(&operator, &client, reason("New app"))
            .await
            .expect("create");
        let stored = harness
            .database
            .oidc()
            .find_client(client.id.as_str())
            .await
            .expect("find")
            .expect("client");
        assert_eq!(stored.created_via, via, "{operator:?}");
    }
}
