use super::Page;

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
    assert_eq!(Page::check(&syntax), [1, 2, 3, 8]);
}
