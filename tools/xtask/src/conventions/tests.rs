use super::Page;
use crate::Workspace;
use std::{
    fs,
    path::Path,
    process::{self, ExitCode},
};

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

#[test]
fn a_page_beside_a_test_module_of_main_rs_is_checked() {
    let main = "#[cfg(test)]\n#[path = \"fixtures.rs\"]\nmod child;\n\
                #[path = \"main/child.rs\"]\nmod live;\n";
    let files = [("web/main.rs", main), ("web/main/child.rs", VIOLATION)];
    assert_eq!(check_sources("main-rs", &files), ExitCode::FAILURE);
}

#[test]
fn a_file_beside_the_pages_and_the_test_module_it_declares_are_skipped() {
    let web = format!("#[cfg(test)]\nmod fixture;\n{VIOLATION}");
    let files = [("web.rs", web.as_str()), ("web/fixture.rs", VIOLATION)];
    assert_eq!(check_sources("web-rs", &files), ExitCode::SUCCESS);
}

/// A page that names a cookie it doesn't keep.
const VIOLATION: &str = "use crate::security::BrowserCookie::Session;\n";

/// What `cargo xtask conventions` exits with in a repository, in a temporary
/// folder named for `name`, whose `apps/auth/src` holds `files`, each a path and
/// its text.
fn check_sources(name: &str, files: &[(&str, &str)]) -> ExitCode {
    let root = std::env::temp_dir().join(format!("conventions-{name}-{}", process::id()));
    for (file, text) in files {
        let path = root.join("apps/auth/src").join(file);
        let directory = path.parent().expect("the file has a folder");
        fs::create_dir_all(directory).expect("the folder is created");
        fs::write(path, text).expect("the file is written");
    }
    let root: &'static Path = Box::leak(root.into_boxed_path());
    let workspace = Workspace {
        checkout: sourceorigin_standard::Workspace::new(root),
        packages: Vec::new(),
    };
    workspace.git(&["init", "--quiet"]).expect("git init runs");
    let code = workspace.check_conventions().expect("the check runs");
    fs::remove_dir_all(root).expect("the repository is removed");
    code
}
