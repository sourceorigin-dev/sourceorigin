set working-directory := '..'

# `--slot NAME` keeps several previews of one branch.
# Deploy this worktree's Origin Auth, uncommitted changes included, to its preview; print its URLs.
preview *args: (_preview "sourceorigin-auth" args)

# Delete this worktree's preview of Origin Auth with its databases.
preview-delete *args: (_preview-delete "sourceorigin-auth" args)

# It sends people to staging's auth and records no analytics. `--slot NAME`
# keeps several previews of one branch.
# Deploy this worktree's sourceorigin.dev and documentation to their preview; print its URLs.
preview-site *args: (_preview "sourceorigin" args)

# Delete this worktree's preview of sourceorigin.dev and the documentation.
preview-site-delete *args: (_preview-delete "sourceorigin" args)

# The branch is read before deploying, so switching branch during the deploy
# doesn't change the preview it waits for.
# Deploy this worktree to its preview of APPLICATION; print its URLs.
_preview application *args:
    #!/usr/bin/env bash
    set -euo pipefail
    branch=$(git branch --show-current)
    piquelctl --timeout 30m --wait-timeout 30m preview deploy {{ application }} --local {{ args }}
    piquelctl --wait-timeout 10m preview wait {{ application }} "$branch" {{ args }} --ready routes

# Delete this worktree's preview of APPLICATION with its volumes.
_preview-delete application *args:
    #!/usr/bin/env bash
    set -euo pipefail
    branch=$(git branch --show-current)
    piquelctl --wait-timeout 5m preview delete {{ application }} "$branch" {{ args }} --yes

# ClickHouse's config is checked by the image infra/sourceorigin-auth.toml runs
# it with, so by the version that will read it. Needs piquelctl and Docker.
# Validate the piqueld manifests and ClickHouse's config.
check:
    #!/usr/bin/env bash
    set -euo pipefail
    piquelctl app validate --file infra/sourceorigin-auth.toml
    piquelctl app validate --file infra/sourceorigin.toml
    clickhouse=$(sed -n 's/^image = "\(clickhouse\/clickhouse-server:[^"]*\)"$/\1/p' infra/sourceorigin-auth.toml)
    docker run --rm --volume "$PWD/infra/clickhouse/config.xml:/etc/clickhouse-server/config.d/sourceorigin.xml:ro" \
        --entrypoint clickhouse "$clickhouse" extract-from-config \
        --config-file /etc/clickhouse-server/config.xml --key=max_server_memory_usage_to_ram_ratio >/dev/null
