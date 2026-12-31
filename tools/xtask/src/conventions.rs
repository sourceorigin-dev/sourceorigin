//! `cargo xtask conventions`: SourceOrigin's own rule of its Rust code, which
//! the engineering standard doesn't hold: the browser cookies auth's pages may
//! name. `just standard` runs it after the standard's rules.

use crate::Workspace;
use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
use syn::{
    Attribute, Ident, Item, Meta, Token, UseTree,
    punctuated::Punctuated,
    visit::{self, Visit},
};

#[cfg(test)]
mod tests;

/// What a violation prints after its file and line: what to do instead, then
/// the convention's name.
const HELP: &str = "a page writes no browser cookie but the notice, the preferences (through \
                    `BrowserCookie::set_preferences_on`) and the dashboard's reveal: the operation \
                    it calls returns the cookie's change, such as a `FlowCookie` or `SignedOut`, \
                    which the page applies to its response after the commit (page-cookies)";

impl Workspace {
    /// Checks every Rust file of auth's pages that git doesn't ignore against
    /// SourceOrigin's conventions, outside the files that hold only tests,
    /// printing each violation and failing the process when there is one. The
    /// files directly in a directory above the pages, up to the repository's
    /// root, are read only for the test modules they declare. Errors when git
    /// can't list the files, or one can't be read or parsed.
    pub(crate) fn check_conventions(&self) -> Result<ExitCode> {
        let mut files = Vec::new();
        let listed = self.git(&[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
            "--",
            ":(glob)*.rs",
            ":(glob)apps/*.rs",
            ":(glob)apps/auth/*.rs",
            ":(glob)apps/auth/src/*.rs",
            "apps/auth/src/web/*.rs",
        ])?;
        for file in listed.lines().map(PathBuf::from) {
            let path = self.checkout.root().join(&file);
            if !path.exists() || Page::is_test_path(&file) {
                continue;
            }
            let text =
                fs::read_to_string(&path).with_context(|| format!("read {}", file.display()))?;
            let syntax =
                syn::parse_file(&text).with_context(|| format!("parse {}", file.display()))?;
            files.push((file, syntax));
        }
        let test_modules: Vec<PathBuf> = files
            .iter()
            .flat_map(|(file, syntax)| Page::test_modules(file, syntax))
            .collect();
        let mut violations = 0;
        for (file, syntax) in &files {
            if !file.starts_with(Page::DIRECTORY) || Page::in_test_module(file, &test_modules) {
                continue;
            }
            for line in Page::check(syntax) {
                eprintln!("{}:{line}: {HELP}", file.display());
                violations += 1;
            }
        }
        if violations == 0 {
            return Ok(ExitCode::SUCCESS);
        }
        eprintln!(
            "{violations} violations of SourceOrigin's conventions (tools/xtask/src/conventions)"
        );
        Ok(ExitCode::FAILURE)
    }
}

/// Visits one of auth's pages, recording where it names a `BrowserCookie`
/// variant outside [`Self::COOKIES`] or renames `BrowserCookie`. A macro's
/// arguments and a type alias of `BrowserCookie` go unread.
struct Page {
    /// The line of each violation found so far.
    found: Vec<usize>,
}

impl Page {
    /// The directory of auth's pages.
    const DIRECTORY: &str = "apps/auth/src/web";
    /// The `BrowserCookie` variants a page writes itself.
    const COOKIES: [&str; 2] = ["Notice", "DashboardReveal"];

    /// The line of each violation in the page `syntax`, outside its tests.
    fn check(syntax: &syn::File) -> Vec<usize> {
        let mut page = Self { found: Vec::new() };
        if !Self::is_test(&syntax.attrs) {
            page.visit_file(syntax);
        }
        page.found
    }

    /// The modules `file` declares in their own files only for tests, or all
    /// it declares when it is test code itself, each as the conventional path of
    /// its file without `.rs`, which its children's files sit under: `#[path]`
    /// goes unread.
    fn test_modules<'a>(file: &Path, syntax: &'a syn::File) -> impl Iterator<Item = PathBuf> + 'a {
        let owns_directory = file
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| matches!(name, "mod.rs" | "lib.rs" | "main.rs"));
        let directory = if owns_directory {
            file.parent().unwrap_or(file).to_path_buf()
        } else {
            file.with_extension("")
        };
        let test_file = Self::is_test(&syntax.attrs);
        syntax.items.iter().filter_map(move |item| match item {
            Item::Mod(module)
                if module.content.is_none() && (test_file || Self::is_test(&module.attrs)) =>
            {
                Some(directory.join(module.ident.to_string()))
            }
            _ => None,
        })
    }

    /// Whether `file`'s path says it holds only tests: a `tests.rs`, or a file
    /// under a `tests` directory.
    fn is_test_path(file: &Path) -> bool {
        file.file_name().is_some_and(|name| name == "tests.rs")
            || file.components().any(|part| part.as_os_str() == "tests")
    }

    /// Whether `file` is the file of one of `test_modules`, or of one of their
    /// children.
    fn in_test_module(file: &Path, test_modules: &[PathBuf]) -> bool {
        test_modules
            .iter()
            .any(|module| file.with_extension("") == *module || file.starts_with(module))
    }

    /// Whether `attrs` mark their item as test code: a `cfg` that holds only in
    /// tests, or a test attribute, such as `#[test]` or `#[tokio::test]`.
    fn is_test(attrs: &[Attribute]) -> bool {
        attrs.iter().any(|attr| {
            let path = attr.path();
            path.segments
                .last()
                .is_some_and(|last| last.ident == "test")
                || (path.is_ident("cfg")
                    && attr
                        .parse_args::<Meta>()
                        .is_ok_and(|meta| Self::requires_test(&meta)))
        })
    }

    /// Whether the `cfg` predicate `meta` holds only when `test` or a feature
    /// named for tests does, as `test`, `all(test, unix)` and
    /// `any(test, feature = "test-util")` do.
    fn requires_test(meta: &Meta) -> bool {
        match meta {
            Meta::Path(path) => path.is_ident("test"),
            Meta::List(list) => {
                let Ok(predicates) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                else {
                    return false;
                };
                if list.path.is_ident("all") {
                    predicates.iter().any(Self::requires_test)
                } else {
                    list.path.is_ident("any")
                        && !predicates.is_empty()
                        && predicates.iter().all(Self::requires_test)
                }
            }
            Meta::NameValue(feature) => {
                feature.path.is_ident("feature")
                    && matches!(
                        &feature.value,
                        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(name), .. })
                            if name.value().split(['-', '_']).any(|part| matches!(part, "test" | "tests" | "testing"))
                    )
            }
        }
    }

    /// Records `variant`, a `BrowserCookie` variant a page names, unless the
    /// page keeps that cookie itself.
    fn page_cookie(&mut self, variant: &Ident) {
        if variant.to_string().starts_with(char::is_uppercase)
            && !Self::COOKIES.iter().any(|kept| variant == kept)
        {
            self.found.push(variant.span().start().line);
        }
    }

    /// Records each `BrowserCookie` variant `tree` imports into a page, unless
    /// the page keeps that cookie itself: a glob imports them all.
    fn imported_page_cookies(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Name(name) => self.page_cookie(&name.ident),
            UseTree::Rename(rename) if rename.ident == "self" => {
                self.found.push(rename.rename.span().start().line);
            }
            UseTree::Rename(rename) => self.page_cookie(&rename.ident),
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.imported_page_cookies(tree);
                }
            }
            UseTree::Glob(glob) => self.found.push(glob.star_token.span.start().line),
            UseTree::Path(_) => {}
        }
    }
}

/// `Visit` methods that skip each `$node` its attributes mark as test code,
/// and visit the others.
macro_rules! skip_tests {
    ($($visit:ident: $node:ty),+ $(,)?) => {$(
        fn $visit(&mut self, node: &'ast $node) {
            if !Self::is_test(&node.attrs) {
                visit::$visit(self, node);
            }
        }
    )+};
}

impl<'ast> Visit<'ast> for Page {
    skip_tests!(
        visit_item_const: syn::ItemConst,
        visit_item_enum: syn::ItemEnum,
        visit_item_fn: syn::ItemFn,
        visit_item_impl: syn::ItemImpl,
        visit_item_macro: syn::ItemMacro,
        visit_item_mod: syn::ItemMod,
        visit_item_static: syn::ItemStatic,
        visit_item_struct: syn::ItemStruct,
        visit_item_trait: syn::ItemTrait,
        visit_item_type: syn::ItemType,
        visit_item_use: syn::ItemUse,
        visit_impl_item_const: syn::ImplItemConst,
        visit_impl_item_fn: syn::ImplItemFn,
        visit_impl_item_macro: syn::ImplItemMacro,
        visit_impl_item_type: syn::ImplItemType,
        visit_trait_item_const: syn::TraitItemConst,
        visit_trait_item_fn: syn::TraitItemFn,
        visit_trait_item_macro: syn::TraitItemMacro,
        visit_trait_item_type: syn::TraitItemType,
        visit_field: syn::Field,
        visit_variant: syn::Variant,
        visit_local: syn::Local,
        visit_arm: syn::Arm,
    );

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let mut segments = path.segments.iter().rev();
        if let (Some(variant), Some(cookie)) = (segments.next(), segments.next())
            && cookie.ident == "BrowserCookie"
        {
            self.page_cookie(&variant.ident);
        }
        visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, path: &'ast syn::UsePath) {
        if path.ident == "BrowserCookie" {
            self.imported_page_cookies(&path.tree);
        }
        visit::visit_use_path(self, path);
    }

    fn visit_use_rename(&mut self, rename: &'ast syn::UseRename) {
        if rename.ident == "BrowserCookie" {
            self.found.push(rename.rename.span().start().line);
        }
        visit::visit_use_rename(self, rename);
    }
}
