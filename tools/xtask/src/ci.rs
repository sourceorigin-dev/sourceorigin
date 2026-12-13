//! How `just check-changed` runs the recipes of .github/workflows/ci.yml.

use sourceorigin_standard::check_changed::{Ci, Recipe, Run};

/// A recipe that only CI runs, for `reason`.
const fn in_ci(command: &'static [&'static str], reason: &'static str) -> Recipe {
    Recipe {
        command,
        run: Run::InCi(reason),
    }
}

/// Why the browser suite's steps run only in CI.
const E2E: &str = "needs the built service behind Caddy, with PostgreSQL and Mailpit";

/// The recipes `check-changed` doesn't run as `just <recipe>` on the whole
/// workspace: those only CI runs, and `doc-test`, which CI passes arguments.
pub(crate) const CI: Ci = Ci {
    recipes: &[
        in_ci(&["just", "web", "smoke"], "needs Bun and workerd"),
        Recipe {
            command: &["just", "doc-test"],
            run: Run::Workspace,
        },
        in_ci(
            &["just", "publish", "--dry-run"],
            "slow: packages every SDK and builds it from its package",
        ),
        in_ci(&["just", "msrv"], "installs the oldest supported Rust"),
        in_ci(&["just", "db", "install-sqlx"], "installs sqlx-cli"),
        in_ci(
            &["just", "coverage"],
            "slow: every test, instrumented, on a scratch cluster",
        ),
        in_ci(
            &["just", "db", "prepare-check"],
            "needs the database the coverage run migrated",
        ),
        in_ci(&["just", "coverage-build"], "main builds its cache with it"),
        in_ci(&["just", "db", "check"], "main builds its cache with it"),
        in_ci(&["just", "rust", "build"], E2E),
        in_ci(&["just", "auth", "generate-secret"], E2E),
        in_ci(&["just", "web", "browser-client"], E2E),
        in_ci(&["just", "web", "test-browser"], E2E),
        in_ci(&["just", "infra", "check"], "needs piquelctl and Docker"),
    ],
};

#[cfg(test)]
mod tests {
    use sourceorigin_standard::workspace;

    /// Fails until the table, ci.yml and filters.yml agree.
    #[test]
    fn ci_matches_the_workflow() {
        super::CI
            .check_workflow(workspace!().root())
            .expect("the CI table matches ci.yml and filters.yml");
    }
}
