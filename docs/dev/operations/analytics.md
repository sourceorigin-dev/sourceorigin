# Analytics database

This page helps you run each environment's analytics database, a ClickHouse
server, and read it: chart it on the admin dashboard, sign in to its own pages,
look up a failed request by its trace ID, follow what administrators do, and
check how much disk it uses.

Every environment and preview of `sourceorigin-auth` runs `clickhouse`, beside
`postgres`, from `infra/sourceorigin-auth.toml`. Auth and sourceorigin.dev's web
server, which reaches it over [a link](deploying.md#the-link-between-the-applications),
write their
[signals](../architecture/analytics.md) there, and their
[spans and logs](../architecture/telemetry.md). It needs neither auth nor the
admin dashboard to be read, so it works when they don't.
A deployment starts it before auth and waits for it to be healthy, so
`migrate` can create its tables: while it is down, deployments wait for it too.
A `migrate` that can't read its analytics variables fails before anything
else. One that can't reach it, or can't bring a table or a user to its
declaration, fails after PostgreSQL's migrations but before resetting its
runtime role. Either stops the deployment:
auth would otherwise run without the tables its rows need, or the passwords its
writer and reader use. Once auth runs,
nothing waits on it: when it stops answering, auth signs people in as usual and
drops the rows it can't send.

## Read it on the admin dashboard

The dashboard's **Analytics** page charts what ClickHouse counts, for any
administrator. **Last 24 hours** comes first:

- **Requests per hour**, to every server: auth, its dashboard and
  sourceorigin.dev's web server, with their total, and the server errors among
  them as columns in a strip of their own below, on their own scale, with their
  share of the requests;
- **Slowest routes**, by their 95th percentile, each with its method and the
  server that answered, and a bar against the slowest;
- **Page speed**: up to 8 of auth's pages, slowest first, with how many views
  reported, and the 75th percentile of their largest contentful paint (LCP),
  their longest interaction (INP) and their layout shift (CLS), as browsers
  [report them](../architecture/analytics.md#what-auths-pages-report), each
  rated good, needs improvement or poor by the Core Web Vitals' thresholds. A
  dash means no view measured it, such as INP for a page nobody clicked on;
- **Browser errors**: the errors auth's pages hit that no script caught, by
  kind, such as `TypeError`, and by script, such as `passkey`, most frequent
  first.

Then **Last 30 days**:

- **Sign-ins per day**, with the failed sign-ins as columns below, and their
  share of the attempts;
- **Signing in to apps**: how far sign-ins to apps got, step by step, each
  step's share of the requests beside it;
- **Passkeys used**: which kinds of passkeys people used, with each kind's
  share.

Those two leave out a request that sends Global Privacy Control and, once
auth knows who signs in, a person who left usage statistics.
[Consent](../architecture/analytics.md#consent) says which steps count before
that.

Last, **Storage**: how many rows each table holds, and the disk they take.

Times are UTC. Hovering a time on a chart shows every value there; focusing
the chart shows the latest. **Show as a table**, below each chart, lists them
all.
The page reads ClickHouse as `sourceorigin_reader` (see
[users and secrets](#users-and-secrets)), which may only read, and only within
limits on each query. Without `ANALYTICS_READER_URL`, it says analytics are off.
When ClickHouse refuses or doesn't answer, the page says the database didn't
answer, and auth logs `analytics could not be read`, with the page, the query and
the reason. ClickHouse's own pages, below, can say more. Every other page of
the dashboard works either way.

Each app's owner reads the same reader's counts of their own app on its
**Insights** tab in the developer console; see
[seeing how your app is used](../../user/apps/insights.md). The reader runs at
most 16 queries at once, so the developer console can't take ClickHouse over.
The dashboard and the console share them: when they're all taken, the page
that asked says it couldn't read, so an "unavailable" Analytics page can come
from busy Insights, and clears once their requests end. When ClickHouse
doesn't answer, the tab says so, and auth logs `an app's insights could not be
read`.

## Read it from a terminal

`auth-service analytics` reads ClickHouse as the dashboard's reader, which may
only read, within the same limits on each query, and needs
`ANALYTICS_READER_URL` and `ANALYTICS_READER_PASSWORD`, as auth's environment
sets them:

```sh
piquelctl app exec sourceorigin-auth auth --env production -- auth-service --operator alice analytics report
```

- `analytics report` prints what the Analytics page charts.
- `analytics trace <trace ID>` prints a trace's spans and log lines.
- `analytics query "<SQL>"` runs a read-only query of your own and prints its
  rows, with no `FORMAT` clause.

With `--json`, each prints the dashboard's view, or the rows, as JSON: agents
use these, through the `sourceorigin-analytics` skill (`.agents/skills`), to
find patterns and follow them into traces, on their own previews, and on
staging or production only when you ask. Each command is an administrative
operation (`ViewAnalytics`, `ViewTrace`, `QueryAnalytics`); the dashboard
runs the first two on its Analytics and trace pages, and only the terminal
runs a query of its own.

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
   piquelctl app exec sourceorigin-auth clickhouse --env production -- cat /run/secrets/analytics-password
   ```

   For a preview, run `piquelctl preview exec sourceorigin-auth <branch> clickhouse -- cat /run/secrets/analytics-password`.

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
piquelctl app exec sourceorigin-auth clickhouse --env production -- clickhouse-client --user sourceorigin --password "<password>" --database sourceorigin
```

## Look up a failed request

A trace ID names one request. You find it:

- below a server error on auth's pages and the admin dashboard, as the
  reference a user's report quotes;
- in the `X-Trace-Id` header of an API response;
- on an event's page, which its row on the admin dashboard's **Events** page
  opens, and which links the trace's page.

On the dashboard, open `/traces/<trace ID>`, or select the trace ID on an
event's page. The page opens with how long the trace took and how many spans failed.
It draws the spans on one time axis, each under the span that started it and
beside what it did, such as a query's SQL or an outbound request's host. Calls
to another system are colored apart from the service's own work, and failed
spans are marked. Select a span for its attributes. Below, each log line shows
its fields and links the span it was logged in. Times count from the trace's
first span or log line. The page shows the first 1,000 spans and log lines,
and says when a trace has more. Without a reader, or when ClickHouse doesn't
answer, it says so, as the Analytics page does.

When the dashboard can't, read them on `/play`, in the order they started:

```sql
SELECT time, name, status, duration_us, attributes FROM sourceorigin.spans
WHERE trace = '<trace ID>' ORDER BY time;

SELECT time, level, body, attributes FROM sourceorigin.logs
WHERE trace = '<trace ID>' ORDER BY time
```

Spans are kept 14 days, and logs 30.

## Watch administrator activity

Every committed event is logged as `event recorded`, with its kind, the kind
of actor, the account and, from the admin dashboard, the administrator. To
notice a stolen administrator session or a compromised server, read what
administrators and operators did over the last week:

```sql
SELECT attributes['event.actor'] AS actor, attributes['event.administrator'] AS administrator,
       attributes['event.kind'] AS kind, count()
FROM sourceorigin.logs
WHERE body = 'event recorded' AND actor IN ('admin', 'operator')
  AND time > now() - INTERVAL 7 DAY
GROUP BY ALL ORDER BY count() DESC
```

and the dashboard requests auth refused, by reason:

```sql
SELECT attributes['admin.failure'] AS reason, count() FROM sourceorigin.logs
WHERE body = 'admin dashboard request refused' AND time > now() - INTERVAL 7 DAY
GROUP BY reason
```

Work you know of should explain each. For anything that isn't, look up its
traces. Log lines, like all telemetry, are best effort: a request cancelled
while its commit is in flight can record an event that is never logged (see
[telemetry](../architecture/telemetry.md)). The stored history, on the admin
dashboard's **Events** page or through `auth-service audit list`, is the audit
record. If something looks wrong, see
[a stolen administrator session](incidents.md#a-stolen-administrator-session-or-a-compromised-administrator-account).

## What it keeps

`SHOW TABLES FROM sourceorigin` lists the tables, and
`DESCRIBE TABLE sourceorigin.events` a table's columns with what each holds.
Each table keeps rows for the retention its signal declares, such as 390 days
for `events`; `spans` keeps 14 days and `logs` 30.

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
| `sourceorigin_writer` | `analytics-writer-password` | `auth`, and `web` with [its application's copy](secrets.md#the-analytics-writers-password) | insert rows, into any table |
| `sourceorigin_reader` | `analytics-reader-password` | `auth`: the dashboard's Analytics and trace pages and each app's Insights | read each table `migrate` knows, `spans` and `logs` too, and their sizes: 5 seconds, 512 MiB and 10,000 rows a query, 16 queries at once |

The image configures `sourceorigin` from the password it mounts each time
ClickHouse starts, so regenerating `analytics-password` takes effect on the
next deployment, which restarts `clickhouse`. `migrate` creates
`sourceorigin_writer` and `sourceorigin_reader` as SQL users, and every
deployment's `migrate` resets their passwords to `analytics-writer-password`
and `analytics-reader-password`. Regenerating one costs a little analytics,
though auth keeps serving:

- the replicas the deployment replaces keep using the old password until they
  stop, so ClickHouse refuses their last inserts, which drops those rows, or
  their last reads, which the pages show as the database not answering;
- if the deployment's `migrate` fails on analytics, or on resetting
  `sourceorigin_auth` after it, the deployment stops before replacing any
  replica, though the old replicas are refused too once it has reset the
  analytics password: fix what it names, and deploy again, which runs `migrate` again.

## Locally

```sh
just analytics scratch -- sh -c 'export ANALYTICS_URL=$TEST_ANALYTICS_URL ANALYTICS_READER_URL=$TEST_ANALYTICS_URL ANALYTICS_PASSWORD=env://TEST_ANALYTICS_PASSWORD ANALYTICS_READER_PASSWORD=env://TEST_ANALYTICS_PASSWORD; just db migrate && just auth serve'
```

This starts a throwaway ClickHouse in Docker, creates its tables, and serves
auth with your own configuration, writing its spans, logs and rows there, and
charting them on the dashboard's **Analytics** page. The
container is deleted once auth stops. To point a local auth at a ClickHouse of
your own, set `ANALYTICS_URL` and `ANALYTICS_PASSWORD`, and
`ANALYTICS_READER_URL` and `ANALYTICS_READER_PASSWORD` for the dashboard's
pages. Then run `just db migrate` with `ANALYTICS_OWNER_URL` and
`ANALYTICS_OWNER_PASSWORD` set to its owner, which creates the writer and the
reader.
See [configuration](configuration.md).
