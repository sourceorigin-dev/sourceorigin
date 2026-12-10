//! Name validation, typed ceremony payloads, the account states a passkey
//! is accepted for, and a relying party that cannot be built.

use super::*;
use crate::security::ApiError;

/// Names count Unicode characters and reject blank/control input. A name from a
/// request is trimmed; one read back from stored ceremony state keeps its text.
#[test]
fn display_and_passkey_names_share_unicode_validation() {
    let (longest, too_long) = ("é".repeat(80), "é".repeat(81));
    for (given, valid) in [(" Alice ", "Alice"), (longest.as_str(), longest.as_str())] {
        assert_eq!(
            DisplayName::parse(given).expect("display name").as_str(),
            valid
        );
        assert_eq!(
            PasskeyName::parse(given).expect("passkey name").as_str(),
            valid
        );
    }
    let stored = PasskeyName::try_from(" Alice ".to_owned()).expect("stored name");
    assert_eq!(stored.as_str(), " Alice ");
    for invalid in ["", " \t ", "a\0b", too_long.as_str()] {
        assert!(matches!(
            DisplayName::parse(invalid),
            Err(PasskeyError::InvalidDisplayName)
        ));
        assert!(matches!(
            PasskeyName::parse(invalid),
            Err(PasskeyError::InvalidPasskeyName)
        ));
    }
}

/// Typed payloads retain the stored ceremony representation and reject wrong consumers.
#[test]
fn typed_ceremonies_preserve_persistence_and_check_the_expected_payload() {
    use ceremonies::CeremonyState;

    let user_id = UserId::new();
    let session_id = sourceorigin_common::SessionId::new();
    let origin = Url::parse("https://auth.sourceorigin.dev").expect("origin");
    let webauthn = WebauthnBuilder::new("auth.sourceorigin.dev", &origin)
        .expect("builder")
        .build()
        .expect("WebAuthn");
    let (_, state) = webauthn
        .start_discoverable_authentication()
        .expect("challenge");
    let encoded_state = serde_json::to_value(&state).expect("state");
    let ceremony = Ceremony::Discover(DiscoverCeremony { state });
    assert_eq!(
        ceremony.kind(),
        sourceorigin_repository::CeremonyKind::Authentication
    );
    let encoded = serde_json::to_value(ceremony).expect("ceremony");
    assert_eq!(encoded, json!({"Discover":{"state":encoded_state}}));
    let stored = || serde_json::from_value(encoded.clone()).expect("stored ceremony");
    assert!(AuthenticationCeremony::extract(stored()).is_some());
    assert!(RegistrationCeremony::extract(stored()).is_none());
    assert!(EnrollmentCeremony::extract(stored()).is_none());
    assert!(ConfirmationCeremony::extract(stored()).is_none());

    let (_, state) = webauthn
        .start_passkey_registration(user_id.as_uuid(), "alice", "Alice", None)
        .expect("registration");
    let enrollment = Ceremony::Enroll(EnrollmentCeremony {
        user_id,
        session_id,
        state,
    });
    assert_eq!(enrollment.kind(), EnrollmentCeremony::KIND);
    assert!(EnrollmentCeremony::extract(enrollment).is_some());
}

/// Sign-in and confirmation accept only an active account's passkey; the
/// owner's undo of a recovery accepts a disabled account's too, without a
/// credential to sign in with. An account being deleted has nothing to accept.
#[test]
fn only_an_undo_accepts_a_disabled_accounts_passkey() {
    let passkey = PasskeyId::new();
    let credential = Credential::Passkey(passkey);
    let signs_in = |status| <Credential as Acceptance>::accept(status, passkey, credential);
    assert_eq!(signs_in(AccountStatus::Active).ok(), Some(credential));
    for status in [AccountStatus::Disabled, AccountStatus::Deleting] {
        assert!(matches!(
            signs_in(status),
            Err(PasskeyError::AccountInactive)
        ));
    }
    let undoes = |status| <Accepted as Acceptance>::accept(status, passkey, credential);
    assert!(matches!(undoes(AccountStatus::Active), Ok(Accepted::Active(id)) if id == passkey));
    assert!(matches!(undoes(AccountStatus::Disabled), Ok(Accepted::Disabled(id)) if id == passkey));
    assert!(matches!(
        undoes(AccountStatus::Deleting),
        Err(PasskeyError::AccountInactive)
    ));
}

/// A relying party `WebAuthn` refuses to build, as for an IP origin with no
/// domain, is a server fault: a 500 that records no sign-in failure, not the
/// 400 that blames the passkey.
#[test]
fn a_relying_party_that_cannot_be_built_is_a_server_error() {
    let origin: Origin = "https://127.0.0.1".parse().expect("origin");
    let related = Url::parse("https://notes.example").expect("related origin");
    let Err(error) = PasskeyApplication::relying_party(&origin, &related) else {
        panic!("WebAuthn refuses an origin without a domain");
    };
    assert!(matches!(error, PasskeyError::RelyingParty(_)));
    assert_eq!(error.sign_in_failure(), None);
    assert_eq!(
        ApiError::from(error).into_response().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}
