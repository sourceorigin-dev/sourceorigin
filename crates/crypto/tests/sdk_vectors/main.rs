//! Builds the cross-language SDK vectors in `tests/sdk-vectors` from fixed test keys
//! and the shared protocol types, signing with auth's own signer. Without
//! `UPDATE_SDK_VECTORS=1` it only compares, so `just validate` fails on stale files;
//! `just sdk-vectors` rewrites them. The format is described in that directory's README.
#![expect(
    clippy::expect_used,
    reason = "a test, whose builder helpers fail it with a message rather than return errors"
)]

mod access_tokens;
mod callbacks;
mod challenges;
mod claims;
mod cookies;
mod discovery;
mod id_tokens;
mod keys;
mod logout_tokens;
mod requests;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::Value;
use sourceorigin_common::{
    config::Variable,
    protocol::{
        jwt::{JwkSet, TokenType},
        sdk::{ErrorCategory, ErrorReason, SdkError},
    },
};
use sourceorigin_crypto::Rs256Key;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Every case's clock: 2026-01-01T00:00:00Z.
const NOW: i64 = 1_767_225_600;
/// Issuer the SDK is configured with.
const ISSUER: &str = "https://auth.example.com";
/// Resource identifier, the access token audience.
const RESOURCE: &str = "https://notes.example.com";
/// Client that requested the tokens, the ID token audience.
const CLIENT: &str = "notes-web";
/// The fixture user's account ID.
const USER: &str = "01936f3e-8c00-7000-8000-000000000001";
/// Nonce sent with the authorization request.
const NONCE: &str = "n-0S6_WzA2Mj";
/// `state` sent with the authorization request.
const STATE: &str = "af0ifjsldkj";
/// Key signing before the rotation.
const OLD_KID: &str = "key-2025";
/// Key signing after the rotation.
const NEW_KID: &str = "key-2026";

/// One case file: inputs, the clock, and the expected result.
#[derive(Serialize)]
struct Case {
    /// What the case checks.
    description: &'static str,
    /// Unix time the SDK's clock is pinned to, for time-dependent cases.
    #[serde(skip_serializing_if = "Option::is_none")]
    now: Option<i64>,
    /// Category-specific inputs.
    input: Value,
    /// The parsed value, or the shared error code.
    expected: Expected,
}

/// A case's expected result.
#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase")]
enum Expected {
    /// The operation succeeds with this value.
    Ok(Value),
    /// The operation fails with this error: an [`SdkError`], with auth's
    /// [`ErrorResponse`] for a denied authorization, or, for cookie keys, the
    /// refusal's code and length.
    Error(Value),
}

impl Expected {
    /// Success with a serializable value.
    fn ok(value: &impl Serialize) -> Self {
        Self::Ok(serde_json::to_value(value).expect("serialize expected value"))
    }

    /// Failure in `code` caused by `reason`.
    fn error(code: ErrorCategory, reason: ErrorReason) -> Self {
        Self::refused(&SdkError::new(code, reason))
    }

    /// Failure with `error`, serialized.
    fn refused(error: &impl Serialize) -> Self {
        Self::Error(serde_json::to_value(error).expect("serialize expected error"))
    }
}

/// The vector files being built, keyed by path relative to the vector directory.
struct Vectors {
    /// Rendered files.
    files: BTreeMap<PathBuf, String>,
    /// Key that signs before the rotation.
    old: Rs256Key,
    /// Key that signs after the rotation.
    new: Rs256Key,
}

impl Vectors {
    /// The committed vector directory.
    fn directory() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/sdk-vectors")
    }

    /// Loads the fixed test keys.
    fn new() -> Self {
        let pem = |kid: &str| {
            fs::read_to_string(Self::directory().join(format!("keys/{kid}.pem")))
                .expect("read fixed test key")
        };
        let key = |kid: &str| Rs256Key::from_pem(kid, &pem(kid)).expect("parse fixed test key");
        Self {
            files: BTreeMap::new(),
            old: key(OLD_KID),
            new: key(NEW_KID),
        }
    }

    /// Records one case as pretty JSON at `path`.
    fn case(&mut self, path: &str, case: &Case) {
        let mut text = serde_json::to_string_pretty(case).expect("serialize case");
        text.push('\n');
        assert!(
            self.files.insert(path.into(), text).is_none(),
            "{path} is generated twice"
        );
    }

    /// Writes the files when updating; otherwise fails on any difference, including
    /// committed cases that are no longer generated.
    fn finish(self) {
        let directory = Self::directory();
        let entries = |directory: &Path| {
            fs::read_dir(directory)
                .expect("read vector directory")
                .map(|entry| entry.expect("read vector directory").path())
        };
        let committed: Vec<PathBuf> = entries(&directory)
            .filter(|path| path.is_dir())
            .flat_map(|category| entries(&category))
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .collect();
        if Variable::new("UPDATE_SDK_VECTORS").is_set() {
            for path in committed {
                fs::remove_file(path).expect("remove old vector");
            }
            for (path, text) in &self.files {
                let path = directory.join(path);
                fs::create_dir_all(path.parent().expect("vector category"))
                    .expect("create vector category");
                fs::write(path, text).expect("write vector");
            }
            return;
        }
        let mut stale: Vec<String> = committed
            .iter()
            .filter_map(|path| path.strip_prefix(&directory).ok())
            .filter(|path| !self.files.contains_key(*path))
            .map(|path| format!("{} is no longer generated", path.display()))
            .collect();
        for (path, text) in &self.files {
            if fs::read_to_string(directory.join(path)).ok().as_ref() != Some(text) {
                stale.push(format!("{} is missing or out of date", path.display()));
            }
        }
        assert!(
            stale.is_empty(),
            "SDK vectors are stale; run `just sdk-vectors`:\n{}",
            stale.join("\n")
        );
    }

    /// The published key set holding the keys named in `kids`.
    fn jwks(&self, kids: &[&str]) -> Value {
        let keys = kids
            .iter()
            .flat_map(|kid| {
                [(OLD_KID, &self.old), (NEW_KID, &self.new)]
                    .into_iter()
                    .find(|(name, _)| name == kid)
                    .map(|(_, key)| key.jwks().keys.clone())
                    .expect("a known test key")
            })
            .collect();
        serde_json::to_value(JwkSet { keys }).expect("serialize JWKS")
    }

    /// Signs `claims` as auth does.
    fn sign(key: &Rs256Key, typ: TokenType, claims: &impl Serialize) -> String {
        key.sign(typ, claims).expect("sign test token")
    }

    /// Records a token case.
    fn token(&mut self, name: &str, description: &'static str, input: Value, expected: Expected) {
        self.case(
            &format!("tokens/{name}.json"),
            &Case {
                description,
                now: Some(NOW),
                input,
                expected,
            },
        );
    }
}

/// `seconds` from [`NOW`].
fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(NOW, 0).expect("fixed clock") + Duration::seconds(seconds)
}

/// Generates every case, then writes or compares them.
#[test]
fn sdk_vectors_are_current() {
    let mut vectors = Vectors::new();
    vectors.discovery();
    vectors.jwks_cases();
    vectors.key_cache();
    vectors.access_tokens();
    vectors.id_tokens();
    vectors.logout_tokens();
    vectors.challenges();
    vectors.callbacks();
    vectors.same_origin();
    vectors.return_to();
    vectors.sessions();
    vectors.cookie_keys();
    vectors.finish();
}
