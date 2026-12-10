# Secrets

This page helps you find the secrets SourceOrigin's deployments use, store the
ones piqueld can't generate, and rotate any of them.

Every secret reaches a service as a file under `/run/secrets/`, and auth and
sourceorigin-web read theirs through a `file://` reference (see
[configuration](configuration.md)). piqueld keeps two kinds:

- **Generated secrets** are declared in an application's manifest
  (`[[spec.secrets]]`). piqueld generates each one per environment and per
  preview, on the first deployment that mounts it, and never changes it unless
  you regenerate it.
- **Stored secrets** are set by hand with `piquelctl app secret`, for the
  environments that may mount them. Their values can't be read back.

Each application has its own secrets: `sourceorigin-auth` holds every one but
the two [`sourceorigin` holds](#secrets-of-sourceorigin). The commands on this
page name `sourceorigin-auth`.

## List the secrets

```sh
piquelctl env secret sourceorigin-auth --env production list   # generated, with their versions
piquelctl app secret sourceorigin-auth list                    # stored, with who may mount them
```

Neither prints a value.

## Store a secret

Set a stored secret before the first deployment that mounts it, which fails
without it. Each is mountable by the environments that use it only:

```sh
piquelctl app secret sourceorigin-auth set resend-production --stdin --environments production --no-previews
```

`--stdin` asks for the value without echo on a terminal, and drops one trailing
newline. `--file <path>` reads it from a file instead.
[Stored secrets](#stored-secrets) lists each one's access and where its value
comes from.

## Rotate a stored secret

1. Get the new value from where the secret comes from, such as a new Resend key.
2. Set it again under the same name, with the same access:

   ```sh
   piquelctl app secret sourceorigin-auth set resend-production --stdin --environments production --no-previews
   ```

3. Deploy the environments that mount it. Running services keep the old value
   until then. Deploy staging with
   `piquelctl --wait-timeout 30m env deploy sourceorigin-auth staging`, and production by
   [deploying its own release again](deploying.md#pick-up-a-changed-secret-in-production).
4. Revoke the old value where it came from, once the deployments succeeded.

[Email](email.md#rotate-a-resend-key) and
[sign-in providers](sign-in-providers.md#rotate-a-client-secret) give the
steps for their keys, and [audit history](../security/audit-history.md#rotating-the-audit-key)
for the audit keys, which change in a commit.

## Rotate a generated secret

Check the secret's row in [generated secrets](#generated-secrets) first: some
change another way, and others need care.

1. Generate a new value:

   ```sh
   piquelctl env secret sourceorigin-auth --env production regenerate <name>
   ```

2. Deploy the environment. Running services keep the old value until then.

> **Warning:** a [restore or a rollback](deploying.md#roll-back-production)
> deploys the secret versions the earlier deployment used, so it brings an old
> value back.

### The database runtime password

`database-runtime-password` is `sourceorigin_auth`'s password. The next deployment's
`migrate` job sets the new one before the rollout. From then until the new auth
replicas are healthy, the old replicas keep their open connections but can't
open new ones.

If that deployment fails after `migrate`, auth goes down as its pool's
connections expire, within 30 minutes. So rotate it during a deployment you
watch, and fix forward if it fails: a retry reuses the new secret.

### The database password

`database-password` is the superuser `sourceorigin`'s password. Rotate it like any
generated secret:

1. Generate a new value:

   ```sh
   piquelctl env secret sourceorigin-auth --env production regenerate database-password
   ```

2. Deploy the environment: staging with
   `piquelctl --wait-timeout 30m env deploy sourceorigin-auth staging`, and production by
   [deploying its own release again](deploying.md#pick-up-a-changed-secret-in-production).

The deployment restarts `postgres` with the new value before its `migrate`
job runs. Each time PostgreSQL starts, it first sets the superuser's password
to the value it mounts, so `migrate` logs in with the new one. Auth's replicas
connect as `sourceorigin_auth`, whose password doesn't change, but they can't
reach the database for the few seconds PostgreSQL restarts.

The password always follows the deployment: a [restore or a rollback](deploying.md#roll-back-production)
starts PostgreSQL with the earlier value again, and a deployment whose job
fails returns it to the running one's. A new volume, such as a preview's, is
created with the value it mounts.

### The analytics writer's password

`analytics-writer-password` is `sourceorigin_writer`'s password, which
`sourceorigin-auth` generates. `web` runs in `sourceorigin`, which can't mount
another application's secret, so `sourceorigin` stores a copy for each
environment: `analytics-writer-staging` and `analytics-writer-production`.

Copy an environment's, once `sourceorigin-auth` has deployed there:

```sh
piquelctl app exec sourceorigin-auth auth --env staging -- cat /run/secrets/analytics-writer-password \
    | piquelctl app secret sourceorigin set analytics-writer-staging --stdin --yes --environments staging --no-previews
```

Then deploy that environment of `sourceorigin`, as for
[a stored secret](#rotate-a-stored-secret).

After regenerating `analytics-writer-password`, deploy `sourceorigin-auth`,
copy the new value and deploy `sourceorigin`. Between the two deployments,
sourceorigin.dev's rows are refused and discarded, and it keeps serving.

## Generated secrets

Of `sourceorigin-auth`:

| Secret | Mounted by | What it is | Regenerating it |
| --- | --- | --- | --- |
| `database-password` | `postgres`, the `migrate` job | the superuser `sourceorigin`'s password | takes effect on the next deployment, which restarts PostgreSQL: see [the database password](#the-database-password) |
| `database-runtime-password` | `auth` | `sourceorigin_auth`'s password | takes effect on the next deployment: see [the database runtime password](#the-database-runtime-password) |
| `analytics-password` | `clickhouse`, the `migrate` job | ClickHouse's owner `sourceorigin`'s password | takes effect on the next deployment, which restarts ClickHouse: see [users and secrets](analytics.md#users-and-secrets) |
| `analytics-writer-password` | `auth` | `sourceorigin_writer`'s password, which `migrate` sets | takes effect on the next deployment, like [the database runtime password](#the-database-runtime-password). `sourceorigin` then needs its copy again: see [the analytics writer's password](#the-analytics-writers-password) |
| `analytics-reader-password` | `auth` | `sourceorigin_reader`'s password, which `migrate` sets | takes effect on the next deployment, like [the database runtime password](#the-database-runtime-password): see [users and secrets](analytics.md#users-and-secrets) |
| `key-encryption-key` | `auth` | `AUTH_KEY_ENCRYPTION_KEY`, which seals the signing keys in the database | don't: the stored signing keys would no longer open. Change it with a new secret instead, in two deployments and a `keys rewrap`, as [changing the key-encryption key](signing-keys.md#change-the-key-encryption-key) describes |
| `token-digest-key` | `auth` | `AUTH_TOKEN_DIGEST_KEY` | ends every refresh token, device sign-in and login in progress under it: change it in two deployments instead, as [changing the token digest key](signing-keys.md#change-the-token-digest-key) describes |
| `audit-key` | `auth`, in previews | the seed that signs a preview's audit checkpoints | makes the preview's earlier checkpoints fail verification |
| `no-provider-secret` | `auth` | the placeholder mounted for a sign-in provider that's off | nothing: auth never reads it |

Each is 32 random bytes, as hex or unpadded base64url text.

## Stored secrets

Of `sourceorigin-auth`:

| Secret | Mountable by | What it is |
| --- | --- | --- |
| `resend-production` | production | the Resend key production sends with: see [email](email.md) |
| `resend-dev` | staging and previews | the Resend key for `dev.sourceorigin.dev` |
| `github-production`, `github-staging` | that environment | its GitHub OAuth app's client secret: see [sign-in providers](sign-in-providers.md) |
| `google-production`, `google-staging` | that environment | its Google OAuth client's secret |
| `audit-key-production-2`, `audit-key-staging-2` | that environment | the seed that signs its audit checkpoints, whose verifier key is committed: see [audit history](../security/audit-history.md#the-audit-key) |

The manifest's variables pick which stored secret each environment mounts:
`smtp_secret`, `github_secret`, `google_secret` and `audit_key`.

## Secrets of `sourceorigin`

| Secret | Kind | Mountable by | What it is |
| --- | --- | --- | --- |
| `analytics-writer-production`, `analytics-writer-staging` | stored | that environment | a copy of that environment's `analytics-writer-password`: see [the analytics writer's password](#the-analytics-writers-password) |
| `no-analytics-writer` | generated | previews | the placeholder `web` mounts in a preview, which records no analytics |

The manifest's `analytics_writer_secret` variable picks which one `web` mounts.

Signing keys are not secrets of the manifest: auth keeps them in its database
and rotates them on its own (see [signing keys](signing-keys.md)).
