use super::{Convention, Source};

#[test]
fn a_page_names_only_the_cookies_it_keeps() {
    let text = "use crate::security::BrowserCookie::{Notice, Session as Signed};\n\
                use crate::security::BrowserCookie as Cookie;\n\
                use crate::security::BrowserCookie::{self as Jar};\n\n\
                fn answer(response: &mut Response) {\n    \
                BrowserCookie::Notice.clear_on(response);\n    \
                BrowserCookie::set_preferences_on(response, &change);\n    \
                BrowserCookie::Session.clear_on(response);\n}\n";
    let syntax = syn::parse_file(text).expect("the source parses");
    assert_eq!(
        Source::check(&syntax, true),
        [
            (1, Convention::PageCookies),
            (2, Convention::PageCookies),
            (3, Convention::PageCookies),
            (8, Convention::PageCookies)
        ]
    );
    assert_eq!(Source::check(&syntax, false), []);
}
