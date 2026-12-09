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
        Source::check(&syntax),
        [(1, Convention::UnitError), (20, Convention::UnitError)]
    );
}
