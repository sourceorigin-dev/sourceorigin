# Getting started

This page sets up a checkout of SourceOrigin so you can build it, test it and run
your changes on a preview.

## Install the tools

- [rustup](https://rustup.rs). It installs Rust stable, which
  `rust-toolchain.toml` selects, with rustfmt and Clippy, the first time you
  build. CI and the deployment images build with stable too. The standard's
  Dylint lints, which `just lint` runs, build with the nightly their library
  pins, which rustup installs the first time they run. After the library's
  pinned `rev` in `Cargo.toml` changes, delete `target/dylint`: Dylint keeps
  using the library it built there.
- [just](https://just.systems) 1.42 or later. Every task runs through it.
- Node 24 or later and pnpm, for the web tools and the TypeScript SDK. The
  workspace pins pnpm's version.
- The PostgreSQL 18 server binaries (`initdb`, `pg_ctl`) and `psql`, for the database
  tests and `just coverage`.
- Docker, for the scratch ClickHouse that `just db test`, `just analytics test`
  and `just coverage` start, and for `just infra check` and `just auth mailpit`.
- For previews, [piquelctl](https://docs.piqueld.dev), piqueld's CLI
  (`cargo install --locked piquelctl`), signed in to the daemon that runs
  SourceOrigin's previews with a token that has `previews:deploy` and
  `previews:delete` on `sourceorigin-auth` and `sourceorigin`. Ask [contact@sourceorigin.dev](mailto:contact@sourceorigin.dev)
  for one.

Then install the rest:

```console
just install         # Prettier, ESLint, tsc, knip and Playwright
just install-tools   # cargo-nextest, cargo-llvm-cov, cargo-deny, cargo-machete, cargo-semver-checks, cargo-dylint, dylint-link, sqlx-cli, mdBook and lychee
```

Recipes are grouped into the `rust`, `web`, `db`, `analytics`, `auth`, `infra`
and `docs` modules under `just/`. `just --list --list-submodules` shows every
recipe.

## Build

```console
just build
```

Building needs no database: SQL is checked against the committed query cache in
`crates/database/.sqlx/`. It needs no Node either, because auth builds no
JavaScript.

The executables are `target/release/auth-service` and
`target/release/sourceorigin-web`. Both embed the stylesheet (`crates/ui/assets/style/`,
its parts joined into one file) and its typefaces (`crates/ui/assets/fonts`,
under the SIL Open Font License). Auth also embeds its pages' scripts
(`apps/auth/assets/`), and sourceorigin-web the policies
(`apps/sourceorigin/assets/policies/`). Rebuild after changing them.

The T3 Code action in `t3.json` runs `just settle-worktree` when a thread
settles. It uses `flock` to remove intermediate Cargo files from idle build
profiles in the linked worktree's `target` directory. It skips the main
checkout and leaves all output in place if `flock` is unavailable.

## Run your changes

Develop through an HTTPS preview on piqueld:

```console
just preview
```

This snapshots the checkout, uncommitted changes included, builds auth and the
admin dashboard, applies migrations, and prints the preview's URLs. The settings
are at `/settings` on its auth URL, and the developer console at `/developers`.
The preview has its own database and keys, and its URLs work from any device on
the tailnet. Run the same command again after changing code, and
`just preview-delete` to remove it. `just preview-site` deploys sourceorigin.dev
and the documentation the same way. See [deploying](operations/deploying.md#previews)
for what each preview runs.

Agents use the `preview` and `test-change` skills in `.agents/skills/`, which
follow the same steps.

## Next

- [Contributing](contributing.md): how a change gets to `main`.
- [Testing](testing.md): what to run before you open a pull request.
- [Architecture](architecture/overview.md): how the repository fits together.
