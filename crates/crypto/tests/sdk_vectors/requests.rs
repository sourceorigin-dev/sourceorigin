//! Cases for what an app checks of a browser's request: its origin and `return_to`.

use super::{Case, Expected, Vectors};
use serde_json::json;

impl Vectors {
    /// Same-origin cases: whether a browser request with these `Sec-Fetch-Site` and
    /// `Origin` headers comes from the pages of an app whose redirect URI is
    /// `redirect_uri`, the CSRF check of logout and of reading a session.
    pub(super) fn same_origin(&mut self) {
        let app = "https://client.example.com/callback";
        let opaque = "com.example.notes:/callback";
        for (name, description, redirect_uri, fetch_site, origin, own) in [
            (
                "no-referrer-form",
                "a form on a no-referrer page sends Origin: null, and Sec-Fetch-Site decides",
                app,
                Some("same-origin"),
                Some("null"),
                true,
            ),
            (
                "fetch-site-only",
                "Sec-Fetch-Site: same-origin is enough without Origin",
                app,
                Some("same-origin"),
                None,
                true,
            ),
            (
                "origin-only",
                "without Sec-Fetch-Site, an Origin equal to the app's is accepted",
                app,
                None,
                Some("https://client.example.com"),
                true,
            ),
            (
                "same-site",
                "Sec-Fetch-Site: same-site is refused, whatever Origin says",
                app,
                Some("same-site"),
                Some("https://client.example.com"),
                false,
            ),
            (
                "cross-site",
                "Sec-Fetch-Site: cross-site is refused, whatever Origin says",
                app,
                Some("cross-site"),
                Some("https://client.example.com"),
                false,
            ),
            (
                "origin-null",
                "without Sec-Fetch-Site, Origin: null is refused",
                app,
                None,
                Some("null"),
                false,
            ),
            (
                "no-headers",
                "a request with neither header is refused",
                app,
                None,
                None,
                false,
            ),
            (
                "sibling-origin",
                "a sibling under the same domain is another origin",
                app,
                None,
                Some("https://evil.client.example.com"),
                false,
            ),
            (
                "opaque-origin-null",
                "an opaque redirect URI's origin serializes as null but matches nothing",
                opaque,
                None,
                Some("null"),
                false,
            ),
        ] {
            self.case(
                &format!("same-origin/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({
                        "redirect_uri": redirect_uri,
                        "sec_fetch_site": fetch_site,
                        "origin": origin,
                    }),
                    expected: Expected::ok(&own),
                },
            );
        }
    }

    /// `return_to` cases: whether login accepts `return_to` as a path on the app to
    /// come back to, a printable ASCII path a `Location` header can hold that cannot
    /// lead to another site. Anything else returns home.
    pub(super) fn return_to(&mut self) {
        let printable: String = ('!'..='~')
            .filter(|character| !matches!(character, '\\' | '#'))
            .collect();
        let longest = format!("/{}", "a".repeat(2047));
        let too_long = format!("{longest}a");
        for (name, description, return_to, accepted) in [
            ("root", "the site root is accepted", "/".into(), true),
            (
                "printable-ascii",
                "every printable ASCII character but \\ and # is accepted",
                format!("/{printable}"),
                true,
            ),
            (
                "query",
                "a path with a query string is accepted",
                "/notes?page=2&sort=title".into(),
                true,
            ),
            (
                "percent-encoded-utf8",
                "UTF-8 percent-encoded is accepted",
                "/caf%C3%A9".into(),
                true,
            ),
            ("longest", "a path of 2048 bytes is accepted", longest, true),
            (
                "too-long",
                "a path over 2048 bytes is refused",
                too_long,
                false,
            ),
            (
                "space",
                "a raw space is refused, as a Location header cannot hold it",
                "/a b".into(),
                false,
            ),
            (
                "raw-utf8",
                "raw UTF-8 is refused, as a Location header cannot hold it",
                "/café".into(),
                false,
            ),
            (
                "control-character",
                "a control character is refused",
                "/a\nb".into(),
                false,
            ),
            ("delete", "DEL (U+7F) is refused", "/a\u{7f}b".into(), false),
            (
                "protocol-relative",
                "// starts a path on another host",
                "//evil.example".into(),
                false,
            ),
            (
                "backslash-relative",
                "/\\ starts a path on another host for browsers",
                "/\\evil.example".into(),
                false,
            ),
            (
                "backslash",
                "a backslash anywhere is refused",
                "/a\\b".into(),
                false,
            ),
            (
                "fragment",
                "a fragment is refused",
                "/notes#x".into(),
                false,
            ),
            ("empty", "an empty path is refused", String::new(), false),
            (
                "relative",
                "a path not starting with / is refused",
                "notes".into(),
                false,
            ),
            (
                "absolute-url",
                "a URL is refused, even one on another site",
                "https://evil.example/".into(),
                false,
            ),
        ] {
            self.case(
                &format!("return-to/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({ "return_to": return_to }),
                    expected: Expected::ok(&accepted),
                },
            );
        }
    }
}
