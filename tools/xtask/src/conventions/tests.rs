use super::{Convention, Source};

#[test]
fn a_result_without_an_error_fails_outside_tests() {
    let text = "fn parse(text: &str) -> Result<u8, ()> {\n    Err(())\n}\n\n\
                #[cfg(test)]\nmod tests {\n    fn helper() -> Result<(), ()> {\n        Ok(())\n    }\n}\n\n\
                #[cfg(all(test, unix))]\nimpl Fixture {\n    fn helper() -> Result<(), ()> {\n        Ok(())\n    }\n}\n\n\
                impl FromStr for Mode {\n    type Err = ();\n}\n\n\
                fn fine() -> std::io::Result<()> {\n    Ok(())\n}\n";
    let syntax = syn::parse_file(text).expect("the source parses");
    assert_eq!(
        Source::check(&syntax, false),
        [(1, Convention::UnitError), (20, Convention::UnitError)]
    );
}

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
