# Analytics database

This page helps you run each environment's analytics database, a ClickHouse
server, and read it when you need to: sign in to its pages, query a table, and
check how much disk it uses.

Every environment and preview runs `clickhouse`, beside `postgres`, from
`infra/piqueld.toml`. Auth and sourceorigin.dev's web server write their
[signals](../architecture/analytics.md) there.
A deployment starts it before auth and waits for it to be healthy, so
`migrate` can create its tables: while it is down, deployments wait for it too.
A `migrate` that can't read its analytics variables, can't reach it, or can't
bring a table or a user to its declaration fails, after PostgreSQL's
migrations but before resetting its runtime role, and so stops the deployment:
auth would otherwise run without the tables and the writer password its rows
need. Once auth runs,
nothing waits on it: when it stops answering, auth signs people in as usual and
drops the rows it can't send.

## Sign in to ClickHouse

ClickHouse serves its own pages on a private route, reachable from the
tailnet only:

| Deployment | Address |
| --- | --- |
| production | `https://analytics.sourceorigin.dev` |
| staging | `https://analytics.staging.sourceorigin.dev` |
| previews | `https://analytics-<slug>.dev.sourceorigin.dev` |

1. Print the password of ClickHouse's `sourceorigin` user:

   ```sh
   piquelctl app exec sourceorigin clickhouse --env production -- cat /run/secrets/analytics-password
   ```

   For a preview, run `piquelctl preview exec sourceorigin <branch> clickhouse -- cat /run/secrets/analytics-password`.

2. Open `/play` at the environment's address, such as
   `https://analytics.sourceorigin.dev/play`, and sign in as `sourceorigin`
   with that password.
3. Run a query, such as the last day's events, by kind:

   ```sql
   SELECT kind, count() FROM sourceorigin.events
   WHERE time > now() - INTERVAL 1 DAY
   GROUP BY kind ORDER BY count() DESC
   ```

`/dashboard`'s health charts stay empty: `infra/clickhouse/config.xml` turns
off the metric logs they read, to keep the disk small. From a terminal, the
same queries run through `clickhouse-client`:

```sh
piquelctl app exec sourceorigin clickhouse --env production -- clickhouse-client --user sourceorigin --password "<password>" --database sourceorigin
```

## What it keeps

`SHOW TABLES FROM sourceorigin` lists the tables, and
`DESCRIBE TABLE sourceorigin.events` a table's columns with what each holds.
Each table keeps rows for the retention its signal declares, such as 390 days
for `events`.

ClickHouse keeps two logs of its own: `system.query_log`, a week, and
`system.crash_log`, the stack trace of any crash. `infra/clickhouse/config.xml`
turns off every other one. It logs warnings and errors to its container's
output.

## Check how much it stores

```sql
SELECT table, formatReadableSize(sum(bytes_on_disk)) AS stored, sum(rows) AS rows
FROM system.parts WHERE active AND database = 'sourceorigin'
GROUP BY table ORDER BY sum(bytes_on_disk) DESC
```

`infra/clickhouse/config.xml` compresses every column with ZSTD. ClickHouse
caps its memory at three quarters of the container's 1 GiB.

## Users and secrets

| User | Password | Used by | Allowed to |
| --- | --- | --- | --- |
| `sourceorigin` | `analytics-password` | the `migrate` job, and you on its pages | everything, and managing users |
| `sourceorigin_writer` | `analytics-writer-password` | `auth`, `web` | insert rows, into any table |

The image configures `sourceorigin` from the password it mounts each time
ClickHouse starts, so regenerating `analytics-password` takes effect on the
next deployment, which restarts `clickhouse`. `migrate` creates
`sourceorigin_writer` as a SQL user, and every deployment's `migrate` resets
its password to `analytics-writer-password`. Regenerating that one drops some
rows, though auth keeps serving:

- the replicas the deployment replaces keep inserting with the old password
  until they stop, so ClickHouse refuses their last batches;
- if the deployment's `migrate` fails on analytics, or on resetting
  `sourceorigin_auth` after it, the deployment stops before replacing any
  replica, though the old replicas' inserts are refused too once it has reset
  the password: fix what it names, and deploy again, which runs `migrate` again.

## Locally

```sh
just analytics scratch -- env
```

This starts a throwaway ClickHouse in Docker and prints `TEST_ANALYTICS_URL`
among the variables it sets; the container is deleted when the command ends.
To point a local auth at a ClickHouse of your own, set `ANALYTICS_URL` and
`ANALYTICS_PASSWORD`, and run `just db migrate` with `ANALYTICS_OWNER_URL`
and `ANALYTICS_OWNER_PASSWORD` set to its owner. See
[configuration](configuration.md).
