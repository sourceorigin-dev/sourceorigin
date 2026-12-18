set working-directory := '..'

# Runs the tests marked as needing TEST_ANALYTICS_URL, whose names say
# `analytics`, in a scratch ClickHouse unless it names one. The dashboard's
# page tests, under `web::`, need PostgreSQL too: `just db test` runs them.
# Run the analytics tests against ClickHouse.
[positional-arguments]
test *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z "${TEST_ANALYTICS_URL:-}" ]]; then exec just analytics scratch just analytics test "$@"; fi
    cargo nextest run --locked --workspace --run-ignored only -E 'test(/analytics/) & !test(/^web::/)' "$@"

# TEST_ANALYTICS_URL and TEST_ANALYTICS_PASSWORD name its owner, `sourceorigin`,
# on a free loopback port, and the `sourceorigin` database, which a test's
# `migrate` creates. The container has a name of its own, so worktrees
# never share one. Needs Docker.
[doc("Run a command against a throwaway ClickHouse, e.g. `just analytics scratch -- just coverage`.")]
[positional-arguments]
scratch *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "${1-}" == -- ]] && shift
    image=$(sed -n 's/^image = "\(clickhouse\/clickhouse-server:[^"]*\)"$/\1/p' infra/sourceorigin-auth.toml)
    # A run killed outright (SIGKILL) skips the trap below and leaves its
    # container: remove those whose run, the PID in their name, has ended.
    # Every run on this Docker daemon must share this PID namespace.
    docker ps --all --filter name='^sourceorigin-analytics-[0-9]+-[0-9]+$' --format '{{{{.Names}}' | while read -r old; do
        pid=${old#sourceorigin-analytics-}
        ps -p "${pid%%-*}" >/dev/null || docker rm --force "$old" >/dev/null 2>&1 || true
    done
    name="sourceorigin-analytics-$$-$RANDOM"
    trap 'docker rm --force "$name" >/dev/null 2>&1 || true' EXIT
    docker run --detach --name "$name" --publish 127.0.0.1::8123 \
        --env CLICKHOUSE_USER=sourceorigin \
        --env CLICKHOUSE_PASSWORD=scratch --env CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1 \
        --volume "$PWD/infra/clickhouse/config.xml:/etc/clickhouse-server/config.d/sourceorigin.xml:ro" \
        "$image" >/dev/null
    port=$(docker port "$name" 8123/tcp | head -n 1 | sed 's/.*://')
    for _ in $(seq 100); do
        curl --silent --fail "http://127.0.0.1:$port/ping" >/dev/null && break
        sleep 0.2
    done
    curl --silent --fail "http://127.0.0.1:$port/ping" >/dev/null || {
        echo "ClickHouse did not start; its log:" >&2
        docker logs "$name" >&2
        exit 1
    }
    export TEST_ANALYTICS_URL="http://sourceorigin@127.0.0.1:$port/sourceorigin" TEST_ANALYTICS_PASSWORD=scratch
    "$@"
