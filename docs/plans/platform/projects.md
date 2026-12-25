# Project pages and releases

**Decided.** Projects help people discover software, contribute to it and
get a release. Aim for a homepage good enough to serve as an open-source
project's public site. SourceOrigin understands projects. Origin hosts
ordinary files, changes, acceptances and statements.

## What visitors see

At `/sourceorigin`, lead with what the project does and how to get started.
Give the introduction the main column. Start with a simple sidebar of
visible repositories, documentation links and the latest stable release
where available. Hide empty sections. At `/sourceorigin/origin`, go straight
to the repository and its file tree.

| Project path | Purpose |
| --- | --- |
| `/<project>` | Introduction, getting started and repository navigation |
| `/<project>/-/docs` | Guides and versioned documentation |
| `/<project>/-/releases` | Downloads, release notes and links to the source |
| `/<project>/-/activity` | History of visible events |
| `/<project>/-/work` | Changes ready to land, waiting for review or blocked |
| `/<project>/-/settings` | Project administration and page settings |

Keep the overview useful at every stage.

1. With no repository, show the project name and description. Give
   maintainers setup instructions.
2. Use the first repository that meets the
   [visibility rule](platform.md#project-visibility) as the initial
   default. Render its README
   from the default target. If there is no readable README, keep the
   description and repository links.
3. Look for `project.toml` at the root of the default repository's
   [`meta` target](origin.md#portable-metadata). If the target or file is
   absent, keep the default page and show only maintainers a notice
   explaining how to customize it.
4. A configured page can use its own Markdown, images and guides.
   [Dynamic Markdown components](later.md#dynamic-markdown-components)
   can wait.

Public content must be readable anonymously, including every embedded
asset. Check current access even for cached pages and historical releases.
Hide inaccessible repositories, activity and counts. If the default
loses the required audience, immediately show the catalog overview
without its content and notify maintainers to choose an eligible default.
Offer a signed-out preview.

## What goes under version control

**Decided.** The default repository's `meta` target is the one place
SourceOrigin looks for project configuration. A typical tree could hold
`repository.toml` for the individual repository, `project.toml` for the
project and `homepage.md` alongside them. The file syntax is illustrative.

```toml
homepage = "homepage.md"

[[guides]]
title = "Host your first repository"
path = "guides/hosting.md"
```

Resolve the page and its relative links and assets at the same `meta`
acceptance. Preview a proposed revision before landing. Once it lands,
publish the update. A maintainer can revert it through the same review
flow. A file in another repository has no effect on the project page.

The settings form, SDKs and automation use a public SourceOrigin API.
A maintainer can choose a homepage or edit settings without reading TOML.
Like the [permissions editor](platform.md#permissions), the API edits the
file as the caller and follows the target's normal review rules. A pending
change has a preview. The live page continues to show the landed version.

**Proposed details.** Create missing configuration on the first edit.
Check both the default repository ID and the expected `meta` acceptance,
including an absent target. Preserve unrelated keys and comments. If the
file is invalid, show the default page and give maintainers a diagnostic
and a link to the source. Never silently replace a hand-written file.

SourceOrigin keeps the name claim, owner, repository list, default
repository ID and integration credentials. Changing the default can
change both the published page and who can edit it. Preview the new
source and show who can land on it before confirming the switch.
Keep publication settings out of `policy` and credentials out of `meta`.

## Contributor status

**Decided.** Keep **Work** focused on status. Reuse the
[development inbox](platform.md#notifications) filtered to this project.
Show changes ready to land, awaiting review, needing revisions or blocked
by failed checks, conflicts or other changes. Show what changed since
the last review and link to recently landed work. Open a change or stack
at the reviewer's saved position. Keep the full history in **Activity**.

Count only submissions the viewer may see and link to the separate
[triage queue](triage.md). Public counts exclude private submissions.
T3 Code handles prompts, agents and workspaces. An opt-in
[webhook integration](later.md#t3-code-automations) connects events to
tasks there.

## Individual releases

**Decided in outline.** An [individual release](origin.md#releases)
uses an acceptance on a release target. Statements on that acceptance
describe the version, build results, published artifacts and digests,
registry locations, compatibility information and release notes.
Allow independent release schedules from the start. A project can list
these releases before it has a formal component model.

## Coordinating releases

**Deferred for design.** Keep independent releases useful on their own.
The [component proposal](later.md#software-components) covers products
within a monorepo. The [project release workflow](later.md#project-releases)
explores publishing a tested combination, inspecting its history and
recreating its sources in T3 Code. No project-wide version is required.
