use super::{Convention, Source};

#[test]
fn a_result_without_an_error_fails_outside_tests() {
    let text = "fn parse(text: &str) -> Result<u8, ()> {\n    Err(())\n}\n\n\
                #[cfg(test)]\nmod tests {\n    fn helper() -> Result<(), ()> {\n        Ok(())\n    }\n}\n\n\
                fn fine() -> std::io::Result<()> {\n    Ok(())\n}\n";
    assert_eq!(
        Source::check(text).expect("the source parses"),
        [(1, Convention::UnitError)]
    );
}
