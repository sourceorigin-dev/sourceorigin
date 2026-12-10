---
name: preview
description: >
  Deploy this worktree to a piqueld preview: a disposable copy of Origin Auth
  (auth with its settings pages and developer console, the admin dashboard,
  PostgreSQL and ClickHouse), or of sourceorigin.dev and the documentation book,
  on private tailnet URLs, built from the worktree's files without committing or
  pushing. Use whenever a change needs the running app: to try it, debug it
  against real services, or share it with the user. Also for reading a
  preview's logs or deleting it.
---

# Previews

SourceOrigin is two piqueld applications, and a preview runs one of them. Each
branch (and optional slot) gets its own preview of each, with its own slug,
generated secrets and URLs.

`just preview` deploys `sourceorigin-auth`, from `infra/sourceorigin-auth.toml`,
with its own database and analytics. Almost every change needs this one:

| Route | URL |
| --- | --- |
| auth, with the settings at `/settings` | `https://<slug>.dev.sourceorigin.dev` |
| admin | `https://admin-<slug>.dev.sourceorigin.dev` |
| analytics, ClickHouse's `/play` and `/dashboard` | `https://analytics-<slug>.dev.sourceorigin.dev` |

`just preview-site` deploys `sourceorigin`, from `infra/sourceorigin.toml`, for a
change to sourceorigin.dev (`apps/sourceorigin`) or to the documentation:

| Route | URL |
| --- | --- |
| web, sourceorigin.dev's homepage and policies (other paths redirect to auth, keeping the path and query) | `https://<slug>.dev.sourceorigin.dev` |
| www (redirects to web) | `https://www-<slug>.dev.sourceorigin.dev` |
| docs, the documentation book | `https://docs-<slug>.dev.sourceorigin.dev` |

The two previews of a branch don't know each other. A preview of auth links
staging's sourceorigin.dev. A preview of sourceorigin.dev sends people to
staging's auth, and records no analytics. A change that spans both is tested by
CI's browser suite and on staging.

URLs are private: they work from devices on the tailnet, including this machine
and the user's devices, and nowhere else. Each preview's database starts empty
and registration needs no invitation.

## Deploy

```sh
just preview        # or: just preview-site
```

This snapshots the worktree (committed, uncommitted and untracked files, except
ignored ones) without touching Git, builds every image, runs migrations, rolls
out, and waits until the URLs serve. It then prints the deployment with its URLs.
A cold build compiles auth in release mode and can take 15 minutes or more: run
it as a background command, not in a polling loop.

Run it again after every change: each run replaces the same preview with a new
snapshot. Add `--slot NAME` only when another agent already uses this branch's
preview. A preview is addressed by its branch and slot, so then pass the same
`--slot NAME` to every `just preview*` and `piquelctl preview` command below.
Those commands name `sourceorigin-auth`: for a preview of sourceorigin.dev, name
`sourceorigin` instead.

On failure, the exit code says what happened:

| Exit | Meaning | Do |
| --- | --- | --- |
| 2 | Invalid command or manifest | Fix it; retrying won't help |
| 3 | Superseded by a newer deployment, or preview limit reached | Wait for the newer one; on the limit, ask the user which preview to delete |
| 4 | Timed out or daemon unreachable | The deployment continues: `piquelctl preview wait sourceorigin-auth "$(git branch --show-current)" --ready routes` |
| 5 | Deployment failed | Read the error, then the logs below; fix, deploy again |

Permission errors mean the credentials lack `previews:deploy` or
`previews:delete`. Report them to the user. Never work around them with other
credentials.

## Inspect

```sh
branch=$(git branch --show-current)
piquelctl preview show sourceorigin-auth "$branch"                    # state, commit, URLs
piquelctl preview logs sourceorigin-auth "$branch" --service auth --tail 100
piquelctl preview url sourceorigin-auth "$branch" --route auth       # or --route admin
```

Build and `migrate` job output live in the build history:
`piquelctl --json preview show sourceorigin-auth "$branch"` gives the preview's
`environment_id`, then `piquelctl builds list --environment ID` and
`piquelctl builds logs BUILD_ID`.

## Pushed branches

To preview a pushed branch, see
`docs/dev/operations/deploying.md#previews`. A local snapshot is replaced once
its branch is pushed again.

## Clean up

Leave the preview running when you hand work to the user, and tell them it is
still up. Delete it once they are done, or when asked:

```sh
just preview-delete        # or: just preview-site-delete
```

Never deploy, promote or delete staging or production, or change the
application (`piquelctl env …`, `app deploy`, `app apply`): they are the owner's.
