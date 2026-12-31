# sourceorigin

SourceOrigin is the project and its site. Origin Auth is its sign-in service
(sign-in, the account settings, the developer console, the admin dashboard and
the SDKs), and a person's account is an Origin Account. Use these names in
everything people read.

This repository contains everything under the sourceorigin.dev domain:

- `apps/auth`: auth.sourceorigin.dev (OIDC, its sign-in pages, the account
  settings and the developer console), the admin dashboard and the operator CLI.
- `apps/sourceorigin`: sourceorigin.dev's own site.
- `crates/`: `crates/auth-sdk` (the Rust SDK), `crates/common`, `crates/crypto`,
  `crates/database`, `crates/telemetry` and `crates/ui`.
- `packages/auth`: the TypeScript SDK.
- `infra/`: Dockerfiles and piqueld deployments.
- `tools/xtask`: `cargo xtask`, behind `just standard`, `just check-changed`,
  `just publish` (the SDKs) and `just release` (a version).
- `tests/browser` (Playwright) and `tests/sdk-vectors` (cases every SDK passes).
- `docs/`: the documentation book, a user guide and a contributor guide.
  `docs/plans/` holds plans for work that isn't built yet, outside the book:
  read `docs/plans/platform/README.md` before working on the SourceOrigin
  platform.

Terms that are easy to mix up:

- **App and client:** the documentation calls a site that signs people in an
  *app*; the code, the CLI (`client`) and the dashboard's **Clients** page call
  it an OIDC *client*. `AdminApplication` is the admin dashboard itself.
- **Operator and administrator:** an operator runs `auth-service` commands at a
  terminal, with the database's credentials. An administrator is an Origin
  Account holding administrator rights, acting on the dashboard.
- **Sessions:** an auth session is a browser, or an app's passkey sign-in on its
  own page (an inline session), signed in to auth. The dashboard's session hangs
  off an auth session. An app's own session is the app's, which the SDKs keep.

This is still very early development. Breaking changes are expected. There are
no real users yet so breaking things doesn't matter.

## Hazards

What you run here can reach beyond your worktree. Each rule says why, so you
can recognise a case it doesn't name.

- **Never deploy, promote or delete staging or production**, or change the
  application on piqueld (`piquelctl env …`, `app deploy`, `app apply`). They
  are the owner's, and only merges to `main` and the owner's promotions change
  them.
- **Previews:** deploy and delete only your own branch's preview, or your own
  `--slot` of it when another agent shares the branch, and pass that `--slot`
  to every preview command. Other previews belong to other agents at work;
  delete one only when the owner asks.
- **Permissions:** report a permission error to the owner. Never work around
  it with other credentials or tokens found on the machine: they grant what the
  owner chose not to give you.
- **Databases:** `just db test` and `just coverage` make scratch PostgreSQL and
  ClickHouse servers and delete them. Never point `TEST_DATABASE_URL` or
  `TEST_ANALYTICS_URL` at a server that matters: the tests migrate it, leave
  accounts, create databases and users, and create and drop roles, server-wide.
  `auth-service` commands, `just auth` included, act on whatever database their
  `AUTH_DATABASE_*` variables name: run them on your preview
  (`piquelctl preview exec sourceorigin <branch> auth -- auth-service --operator <you> …`).
- **Analytics:** read what the environments record with `auth-service
  analytics`, through the `sourceorigin-analytics` skill: on your own preview at
  will, on staging or production only when the owner asks, and always as its
  read-only reader, running nothing else through their `app exec`. Their rows
  are about real people, even without names: never copy them into an issue, a
  pull request or a commit.
- **Processes:** stop only a process you started, by the PID you captured, or
  the one that owns your own port. Never kill by name or pattern (`pkill -f`,
  `killall`): your own agent process has the worktree's path in its arguments,
  and other worktrees run the same binaries.
- **Shared containers and ports:** `just auth mailpit` starts a Docker
  container with a fixed name and ports, and `just docs serve` takes port 3000.
  Another worktree may be using them: reuse one that is running, and don't stop
  it. `just analytics scratch` removes its `sourceorigin-analytics-<pid>-<n>`
  container when done, and the others whose `<pid>` has ended.

## Surfaces

A feature reaches every surface it applies to. Before handing one back, walk
this list and say which entries applied:

- the operator CLI (`apps/auth/src/cli`), the most complete surface;
- the user settings (`/settings`) and the developer console (`/developers`);
- the admin dashboard (`apps/auth/src/web/admin`);
- the Rust SDK (`crates/auth-sdk`) and the TypeScript SDK (`packages/auth`);
- the SDK test vectors (`tests/sdk-vectors`), when both SDKs must agree;
- for what an account holds, its history (`DomainEvent`), its data export and
  its purge (the tests of `crates/database/src/inventory` fail until a new
  table says what it holds);
- the browser tests' accessibility pass, for a new page;
- the documentation, in the same pull request: the user guide, the contributor
  guide, the screenshots and the skills in `docs/user/agents/skills`. Use the
  `docs` skill, with `docs/dev/documentation.md` as the documentation page.

Every way in needs a way out and a way to see it, on the same surfaces: create
needs delete, enable needs disable, grant needs revoke, and each state shows
where people look for it.

Every admin operation is an `AdminOperation`: `AdminApplication::page()`
(`apps/auth/src/web/admin/mod.rs`) fails to compile until it maps it to
a dashboard page or `None`, and the CLI's `every_operation_has_its_command` test
fails until a command names it. An operation may stay CLI-only (`None`) only
with a documented reason in its `AdminOperation` variant's doc comment
(`apps/auth/src/admin/operation.rs`), as `PurgeUser`, `ApplyClient` and
`PruneAuditChain` have.

## Guidelines

Generated files are committed; regenerate them with `just db prepare` (SQLx
cache), `just sdk-vectors`, `just sdk-types` and `just docs reference` (the CLI
and configuration references). Nobody edits a `snapshots/` file by hand: insta
writes it, as `docs/dev/testing.md` shows. Nor does anyone edit an applied
migration in `crates/database/migrations`: a new migration changes the schema.

Read a dependency's real source, at the version `Cargo.lock` pins, in
`~/.cargo/registry/src` (`node_modules` for TypeScript), rather than trusting
what you remember of a fast-moving crate's API.

If a rule here fights the task, say so plainly, and get the owner's sign-off
before breaking it.

## Conventions

The engineering standard is the `sourceorigin-standard` crate, whose README lists
its rules: `just standard` checks them, and the `standard` skill says how to fix
a violation or challenge a rule. It also runs `cargo xtask conventions`,
SourceOrigin's own rules. `docs/dev/testing.md` says which tests to write.

## Validation

`just validate` (or `just` alone) formats the code and runs the lints, type
checks, unit tests, Rust docs and audits. Run it before handing work back, plus
`just docs` when a change touches Markdown, `just db test` when it touches SQL
or the database, and the browser suite when it changes a page, a script or a
sign-in flow. While iterating, run only what you changed, such as
`just test -p auth-service`. If a step cannot run, report the exact command and
why. Coverage is `just coverage` for Rust, or the `rust-coverage` artifact of
the latest merge queue run, and `just web test` for the TypeScript SDK.

## Issues, commits & pull requests

Issues live in Linear's `ORI` team, through the Linear MCP server: file new ones
in Triage with a Type label, and name them in a pull request as `Fixes ORI-123`
or `Part of ORI-123`. Titles of issues and pull requests follow Conventional
Commits and say what changes for whoever uses it; pull requests are
squash-merged, so the title becomes the commit on `main`.

Keep pull requests small and focused: one change each, which a reviewer can
read in one sitting. Split refactors from behaviour changes, and stack
dependent pull requests, each on the last. Open them as drafts while
iterating. `docs/dev/contributing.md` has the rest.
