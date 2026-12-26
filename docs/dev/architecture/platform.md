# SourceOrigin platform API

Enable the platform on an installation of `sourceorigin-web` and check a
request against Origin Auth. The account ID comes from the access token.
Serving the site and API requires no PostgreSQL credentials.

## Register the resource

1. On the Origin Auth operator's machine, register the platform and grant
   your client access. Replace `my-client` and the example origin.

   ```console
   api=https://api.sourceorigin.dev/api
   auth-service resource create "$api" --name SourceOrigin --reason "Enable the platform"
   auth-service resource scope add "$api" platform:read --description "Read your account ID" --reason "Enable account lookup"
   auth-service resource grant my-client "$api" --scope platform:read --reason "Allow account lookup"
   ```

   Use [the resource commands](../operations/cli-commands.md#auth-service-resource)
   to list resources and revoke access.

   An administrator can also [use the admin dashboard](../operations/clients.md#apis)
   to register the platform, define `platform:read` and grant your client access.
   Register Origin separately with its own identifier and scopes.
2. Run `sourceorigin-web` with `PLATFORM_ORIGIN=https://api.sourceorigin.dev`
   and the existing `WEB_AUTH_ORIGIN`. The service discovers the issuer
   before listening. Route the API origin to that listener.
3. [Check your account](../../user/apps/platform.md#check-your-account).
   Requests under `/api` receive JSON errors for unknown paths. Unmatched
   site paths still redirect to Origin Auth.

## Set up the database

Run this separately to prepare the empty `platform` schema and its runtime
login. You can skip this step for `GET /api/v1/me`.

1. Create a dedicated PostgreSQL database for the platform. Give it a
   separate runtime login name such as `sourceorigin_platform`. Provisioning
   refuses a login with grants in another database on the server. Only the
   platform service needs its credentials. If both services share a server,
   run each service's `migrate` command with its owner credentials. Each
   removes the default `PUBLIC` connection grant on its own database.
2. Set [the platform variables](../operations/configuration.md#sourceorigin-web)
   for the migration job. For example, on a private network with the owner
   URL and runtime password mounted as files, run the following there.

   ```console
   export PLATFORM_DATABASE_URL='postgres://sourceorigin_platform@postgres/platform?sslmode=disable'
   export PLATFORM_DATABASE_PASSWORD=file:///run/secrets/platform-password
   export PLATFORM_DATABASE_OWNER_URL=file:///run/secrets/platform-owner-url
   sourceorigin-web migrate
   ```

   The owner URL must name the same database and a superuser. Check that
   both URLs reach the same server. The command checks the database names
   before connecting, applies migrations and creates or resets the runtime login.
   The login has `USAGE` on the schema. Keep database credentials out of
   the serving process.

## Add an operation

1. Declare the scope in `apps/sourceorigin/src/api.rs` and use the SDK's
   `Scoped` extractor. The router's `BearerLayer` validates the token once.
2. Add the handler with `#[utoipa::path]` and register it with `routes!` in
   `contract`. Derive `ToSchema` and test-only `ts_rs::TS` on response types.
   Include each declaration in `api/tests.rs`.
3. Put typed queries in `crates/database/src/platform.rs`. [Add migrations](../extending/migration.md#1-create-it) in
   `crates/database/platform-migrations`. Qualify tables
   with `platform.` and grant the runtime role only the access it needs
   in `src/connection/platform_grants.sql`.
4. Run `just db prepare` after SQL changes and `just docs reference` to
   regenerate the client contracts. Run `just db test` to exercise the
   router through Origin Auth and check platform database permissions separately.
