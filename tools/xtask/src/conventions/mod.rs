//! `cargo xtask conventions`: SourceOrigin's own rules of its Rust code, which
//! the engineering standard doesn't hold. `just standard` runs them after the
//! standard's rules.

use crate::Workspace;
use anyhow::{Context, Result};
use std::{
    fmt, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
use syn::{
    Attribute, GenericArgument, Ident, ImplItem, Item, Meta, PathArguments, Token, TraitItem, Type,
    UseTree,
    punctuated::Punctuated,
    visit::{self, Visit},
};

#[cfg(test)]
mod tests;

/// A rule of SourceOrigin's Rust code outside tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Convention {
    /// No `Result` has `()` as its error, nor does a trait's `Err` or `Error`.
    UnitError,
    /// Auth's pages name no browser cookie but the ones they keep themselves,
    /// nor rename `BrowserCookie`. A macro's arguments, which aren't Rust
    /// syntax until it expands, and a type alias of `BrowserCookie` go unread.
    PageCookies,
}

impl Convention {
    /// The rule's name, which each violation ends with.
    const fn name(self) -> &'static str {
        match self {
            Self::UnitError => "unit-error",
            Self::PageCookies => "page-cookies",
        }
    }

    /// What to do instead.
    const fn help(self) -> &'static str {
        match self {
            Self::UnitError => {
                "a `Result` whose error is `()` says nothing of what failed: return an error type \
                 that does, or an `Option` when absence is the only failure"
            }
            Self::PageCookies => {
                "a page writes no browser cookie but the notice, the preferences (through \
                 `BrowserCookie::set_preferences_on`) and the dashboard's reveal: the operation \
                 it calls returns the cookie's change, such as a `FlowCookie` or `SignedOut`, \
                 which the page applies to its response after the commit"
            }
        }
    }
}

/// Where a file breaks a convention.
#[derive(Debug)]
struct Violation {
    /// The file, relative to the checkout.
    file: PathBuf,
    /// Its line.
    line: usize,
    /// The convention it breaks.
    convention: Convention,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {} ({})",
            self.file.display(),
            self.line,
            self.convention.help(),
            self.convention.name()
        )
    }
}

impl Workspace {
    /// Checks every Rust file here that git doesn't ignore against
    /// SourceOrigin's conventions, outside the files that hold only tests,
    /// printing each violation and failing the process when there is one.
    pub(crate) fn check_conventions(&self) -> Result<ExitCode> {
        let mut files = Vec::new();
        let listed = self.git(&[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
            "--",
            "*.rs",
        ])?;
        for file in listed.lines().map(PathBuf::from) {
            let path = self.root.join(&file);
            if !path.exists() || Source::is_test_path(&file) {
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
            .flat_map(|(file, syntax)| Source::test_modules(file, syntax))
            .collect();
        let mut violations = Vec::new();
        for (file, syntax) in &files {
            if Source::in_test_module(file, &test_modules) {
                continue;
            }
            violations.extend(
                Source::check(syntax, file.starts_with(Source::PAGES))
                    .into_iter()
                    .map(|(line, convention)| Violation {
                        file: file.clone(),
                        line,
                        convention,
                    }),
            );
        }
        for violation in &violations {
            eprintln!("{violation}");
        }
        if violations.is_empty() {
            return Ok(ExitCode::SUCCESS);
        }
        eprintln!(
            "{} violations of SourceOrigin's conventions (tools/xtask/src/conventions)",
            violations.len()
        );
        Ok(ExitCode::FAILURE)
    }
}

/// One file's syntax, as the conventions read it.
struct Source {
    /// Whether the file is one of auth's pages, under [`Self::PAGES`].
    page: bool,
    /// The line and convention of each violation found so far.
    found: Vec<(usize, Convention)>,
}

#[cfg_attr(
    dylint_lib = "standard_lints",
    expect(
        string_literal_logic,
        reason = "Rust syntax names its items as text: these are the names of the files and attributes that mark tests"
    )
)]
impl Source {
    /// Auth's pages, which only name the cookies of [`Self::PAGE_COOKIES`].
    const PAGES: &str = "apps/auth-service/src/web";
    /// The `BrowserCookie` variants a page writes itself.
    const PAGE_COOKIES: [&str; 2] = ["Notice", "DashboardReveal"];

    /// The line and convention of each violation in the file `syntax`,
    /// outside its tests, which is one of auth's pages when `page` is set.
    fn check(syntax: &syn::File, page: bool) -> Vec<(usize, Convention)> {
        let mut source = Self {
            page,
            found: Vec::new(),
        };
        if !Self::is_test(&syntax.attrs) {
            source.visit_file(syntax);
        }
        source.found
    }

    /// The modules `file` declares in their own files only for tests, or all
    /// it declares when it is test code itself, each as the path of its file
    /// without `.rs`, which its children's files sit under.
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

    /// The attributes of `item`, or none for the kinds of item tests never
    /// hold alone.
    fn item_attrs(item: &Item) -> &[Attribute] {
        match item {
            Item::Const(syn::ItemConst { attrs, .. })
            | Item::Enum(syn::ItemEnum { attrs, .. })
            | Item::Fn(syn::ItemFn { attrs, .. })
            | Item::Impl(syn::ItemImpl { attrs, .. })
            | Item::Macro(syn::ItemMacro { attrs, .. })
            | Item::Mod(syn::ItemMod { attrs, .. })
            | Item::Static(syn::ItemStatic { attrs, .. })
            | Item::Struct(syn::ItemStruct { attrs, .. })
            | Item::Trait(syn::ItemTrait { attrs, .. })
            | Item::Type(syn::ItemType { attrs, .. })
            | Item::Use(syn::ItemUse { attrs, .. }) => attrs,
            _ => &[],
        }
    }

    /// Records `variant`, a `BrowserCookie` variant a page names, unless the
    /// page keeps that cookie itself.
    fn page_cookie(&mut self, variant: &Ident) {
        if variant.to_string().starts_with(char::is_uppercase)
            && !Self::PAGE_COOKIES.iter().any(|kept| variant == kept)
        {
            self.found
                .push((variant.span().start().line, Convention::PageCookies));
        }
    }

    /// Records each `BrowserCookie` variant `tree` imports into a page, unless
    /// the page keeps that cookie itself: a glob imports them all.
    fn imported_page_cookies(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Name(name) => self.page_cookie(&name.ident),
            UseTree::Rename(rename) if rename.ident == "self" => self
                .found
                .push((rename.rename.span().start().line, Convention::PageCookies)),
            UseTree::Rename(rename) => self.page_cookie(&rename.ident),
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.imported_page_cookies(tree);
                }
            }
            UseTree::Glob(glob) => self
                .found
                .push((glob.star_token.span.start().line, Convention::PageCookies)),
            UseTree::Path(_) => {}
        }
    }

    /// The attributes of `item`, or none for the kinds of item tests never
    /// hold alone.
    fn impl_item_attrs(item: &ImplItem) -> &[Attribute] {
        match item {
            ImplItem::Const(syn::ImplItemConst { attrs, .. })
            | ImplItem::Fn(syn::ImplItemFn { attrs, .. })
            | ImplItem::Macro(syn::ImplItemMacro { attrs, .. })
            | ImplItem::Type(syn::ImplItemType { attrs, .. }) => attrs,
            _ => &[],
        }
    }

    /// The attributes of `item`, or none for the kinds of item tests never
    /// hold alone.
    fn trait_item_attrs(item: &TraitItem) -> &[Attribute] {
        match item {
            TraitItem::Const(syn::TraitItemConst { attrs, .. })
            | TraitItem::Fn(syn::TraitItemFn { attrs, .. })
            | TraitItem::Macro(syn::TraitItemMacro { attrs, .. })
            | TraitItem::Type(syn::TraitItemType { attrs, .. }) => attrs,
            _ => &[],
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

#[cfg_attr(
    dylint_lib = "standard_lints",
    expect(
        string_literal_logic,
        reason = "Rust syntax names its items as text: these are the names of the items the conventions look for"
    )
)]
impl<'ast> Visit<'ast> for Source {
    fn visit_item(&mut self, item: &'ast Item) {
        if !Self::is_test(Self::item_attrs(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        if !Self::is_test(Self::impl_item_attrs(item)) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        if !Self::is_test(Self::trait_item_attrs(item)) {
            visit::visit_trait_item(self, item);
        }
    }

    skip_tests!(
        visit_field: syn::Field,
        visit_variant: syn::Variant,
        visit_local: syn::Local,
        visit_arm: syn::Arm,
    );

    fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
        let last = ty.path.segments.last();
        if let Some(last) = last.filter(|last| last.ident == "Result")
            && let PathArguments::AngleBracketed(arguments) = &last.arguments
            && let Some(GenericArgument::Type(Type::Tuple(error))) = arguments.args.iter().nth(1)
            && error.elems.is_empty()
        {
            self.found
                .push((last.ident.span().start().line, Convention::UnitError));
        }
        visit::visit_type_path(self, ty);
    }

    fn visit_impl_item_type(&mut self, item: &'ast syn::ImplItemType) {
        if (item.ident == "Err" || item.ident == "Error")
            && let Type::Tuple(error) = &item.ty
            && error.elems.is_empty()
        {
            self.found
                .push((item.ident.span().start().line, Convention::UnitError));
        }
        visit::visit_impl_item_type(self, item);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let mut segments = path.segments.iter().rev();
        if self.page
            && let (Some(variant), Some(cookie)) = (segments.next(), segments.next())
            && cookie.ident == "BrowserCookie"
        {
            self.page_cookie(&variant.ident);
        }
        visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, path: &'ast syn::UsePath) {
        if self.page && path.ident == "BrowserCookie" {
            self.imported_page_cookies(&path.tree);
        }
        visit::visit_use_path(self, path);
    }

    fn visit_use_rename(&mut self, rename: &'ast syn::UseRename) {
        if self.page && rename.ident == "BrowserCookie" {
            self.found
                .push((rename.rename.span().start().line, Convention::PageCookies));
        }
        visit::visit_use_rename(self, rename);
    }
}
