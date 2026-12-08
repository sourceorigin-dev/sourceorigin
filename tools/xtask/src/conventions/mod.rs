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
    Attribute, GenericArgument, PathArguments, Type,
    visit::{self, Visit},
};

#[cfg(test)]
mod tests;

/// A rule of SourceOrigin's Rust code outside tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Convention {
    /// No `Result` has `()` as its error.
    UnitError,
}

impl Convention {
    /// The rule's name, which each violation ends with.
    const fn name(self) -> &'static str {
        match self {
            Self::UnitError => "unit-error",
        }
    }

    /// What to do instead.
    const fn help(self) -> &'static str {
        match self {
            Self::UnitError => {
                "a `Result` whose error is `()` says nothing of what failed: return an error type \
                 that does, or an `Option` when absence is the only failure"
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
    /// Checks every Rust file git tracks here against SourceOrigin's
    /// conventions, printing each violation and failing the process when there
    /// is one.
    pub(crate) fn check_conventions(&self) -> Result<ExitCode> {
        let mut violations = Vec::new();
        for file in self.git(&["ls-files", "--", "*.rs"])?.lines() {
            let file = PathBuf::from(file);
            if Source::is_test_file(&file) {
                continue;
            }
            let text = fs::read_to_string(self.root.join(&file))
                .with_context(|| format!("read {}", file.display()))?;
            let found =
                Source::check(&text).with_context(|| format!("parse {}", file.display()))?;
            violations.extend(found.into_iter().map(|(line, convention)| Violation {
                file: file.clone(),
                line,
                convention,
            }));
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
#[derive(Default)]
struct Source {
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
    /// The line and convention of each violation in the Rust source `text`,
    /// outside its tests.
    fn check(text: &str) -> syn::Result<Vec<(usize, Convention)>> {
        let mut source = Self::default();
        source.visit_file(&syn::parse_file(text)?);
        Ok(source.found)
    }

    /// Whether `file` holds only tests: a `tests.rs`, or a file under a `tests`
    /// directory.
    fn is_test_file(file: &Path) -> bool {
        file.file_name().is_some_and(|name| name == "tests.rs")
            || file.components().any(|part| part.as_os_str() == "tests")
    }

    /// Whether `attrs` mark their item as test code: `#[cfg(test)]` or a test
    /// attribute, such as `#[test]` or `#[tokio::test]`.
    fn is_test(attrs: &[Attribute]) -> bool {
        attrs.iter().any(|attr| {
            let path = attr.path();
            path.segments
                .last()
                .is_some_and(|last| last.ident == "test")
                || (path.is_ident("cfg")
                    && attr
                        .meta
                        .require_list()
                        .is_ok_and(|list| list.tokens.to_string() == "test"))
        })
    }
}

#[cfg_attr(
    dylint_lib = "standard_lints",
    expect(
        string_literal_logic,
        reason = "Rust syntax names its items as text: these are the names of the items the conventions look for"
    )
)]
impl<'ast> Visit<'ast> for Source {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !Self::is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !Self::is_test(&item.attrs) {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !Self::is_test(&item.attrs) {
            visit::visit_impl_item_fn(self, item);
        }
    }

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
}
