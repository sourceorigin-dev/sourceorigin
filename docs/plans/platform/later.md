# Distant plans and ideas

This page collects deferred decisions and proposals. None of it is on
the path to the first core product. Once that product is done, this page is
what gets turned into issues and a roadmap.

See [the plan's overview](README.md) for what each status means.

## Shared project membership

**Deferred.** Assign people in each repository's policy at first. Once
that becomes repetitive, seed new repositories from a project template.
An edit to shared membership proposes a policy change in each repository
as the human administrator, using token exchange. Respect each repository's
review rules. Show which edits landed, which need review and where a
local edit conflicts. Never silently overwrite a hand edit.

## Organizations

**Decided** in outline, and not urgent.

[Projects](platform.md#projects) with their own members cover most of what
people use GitHub organizations for, which is grouping repositories and
collaborators. So an organization here is only for a real one: a company, or
a group that owns things together. What such a group needs is:

- **Ownership that outlives a person.** A company's projects shouldn't hang
  off one employee's account.
- **One place to remove someone.** Track removal from every repository
  when someone leaves the roster.
- **Billing.**

Its shape:

- An organization is an owner that isn't a person: a name, the people who
  administer it, a roster of members and billing.
- Each project picks its members from the roster. Use the same
  [policy changes](#shared-project-membership) for removal. Access can
  persist until each repository accepts its change.
- **No teams at the organization's level at first.** They would be a third
  place where membership is defined, and that is the complexity projects
  avoid.
- **The roster lives in the platform's database.** It is tenancy, and no
  repository can hold it. That fits the rule for
  [what PostgreSQL may store](platform.md#data-lives-in-origin).
- **Owners are absent from repository URLs.** Moving a project from a
  person to an organization preserves `<project>/<repo>` addresses.

## Dynamic Markdown components

**Deferred.** Start with a [standard sidebar](projects.md#what-visitors-see).
Later, let authors place live information inside Markdown. For example,
these illustrative directives could render an installation command, the
latest release, visible repositories and recent activity.

```md
::install{package="origin" channel="stable"}
::latest-release
::repositories
::activity{limit=5}
```

Provide a curated set of declarative components backed by the public
APIs. A new release updates installation instructions and a new repository
appears automatically. Apply the reader's access rules. In historical
guides, pin versions to the selected release. Authors supply content and
options. SourceOrigin provides the rendering, without running author
scripts or application code.

## Software components

**Deferred.** Introduce components once hosting and management work well
and people need to follow part of a project. A component is something
people use or install. A repository can supply several, one or none.

For example, the Origin repository could produce a CLI, server and
client library. The SourceOrigin repository could contain the hosted
platform, Origin Auth and both SDKs. Infrastructure might ship nothing
publicly. A possible `project.toml` convention follows.

```toml
[[components]]
name = "Origin CLI"
repository = "origin"

[[components]]
name = "Rust SDK"
repository = "sourceorigin"
path = "crates/auth-sdk"

[[components]]
name = "TypeScript SDK"
repository = "sourceorigin"
path = "packages/auth"
```

Let someone browse just the TypeScript SDK's documentation, download
its releases and subscribe to its changes or release notifications
without subscribing to the whole monorepo. Give each component its own
version and release cadence. Two packages from the same acceptance can
have different versions and artifact digests.

**Open.** How to keep subscriptions across renames and path moves, and
how shared files affect which components a change touches. Paths help
people find code. They grant no additional repository access.

## Project releases

**Deferred for further design.** Keep this workflow as a proposal. A
project release could describe a tested combination of independently
published components. For example, a self-hosted SourceOrigin release
could pair the platform and Origin Auth with specific Origin server and
CLI builds. A patch might update only the server.

### Prepare and publish

1. In T3 Code, ask an agent to prepare the next release. Start from the
   previous manifest and gather changes since each component's recorded
   acceptance across the relevant repositories.
2. Propose a manifest and release notes as an ordinary Origin change in
   a designated repository. Record the project version, documentation
   source and exact documentation acceptance. For each component record
   its name, version, repository genesis ID, release acceptance ID,
   artifact digests and registry locations. A later push or new component
   release cannot silently replace a candidate.
3. Run compatibility checks against that exact set and attach the
   results as statements. Show the manifest diff, component changes and
   checks to the reviewer. A changed input needs evidence for the new set.
4. Land the reviewed manifest on a protected release target. Its signed
   acceptance identifies the combination. Only the publishing repository
   needs a landing. The other repositories have already released their parts.
5. Index the release in SourceOrigin. Workers send announcements and
   request configured deployments from piqueld. Retry a failed delivery
   against the same release without publishing it again. A correction
   gets a new version, reusing the unaffected components.

Keep the manifest and notes in the accepted tree so a rebuild can recover
them even if a statement's log payload expires. A public manifest must
only contain information intended for publication. Keep private build
details in a restricted record.

### Investigate a historical release

At `/<project>/-/releases/<version>`, show the corresponding guide, exact
source for each component, published artifacts and digests, checks that
passed and changes since the previous release. Link authorized readers
to the deployments that used it. piqueld remains authoritative for what
actually ran in each environment.

**Open in T3 Code** could create a workspace for each distinct repository
and acceptance, letting someone investigating a regression open the
sources together. Check access again and identify unavailable inputs
explicitly. Never silently substitute today's head. Reproducing the full
development environment would also need the matching toolchain, dependencies
and setup instructions.

**Open.** Which projects need coordinated releases, how to handle
withdrawn components, which evidence and artifacts to retain and how to
preserve release links when the publishing repository leaves a project.

## T3 Code automations

**Decided in outline, deferred.** Connect repository events to opt-in
webhook tasks configured in T3 Code. SourceOrigin supplies
the event, repository ID, change, revision and a link to the evidence.
T3 Code owns the prompt, model, execution environment and agent permissions.

| Event | Example task in T3 Code |
| --- | --- |
| Check fails | Investigate the failure and propose a fix |
| Conflict appears | Prepare a resolution |
| Reviewer requests changes | Address the review comments |
| Dependency lands | Update the dependent stack |
| Release candidate is ready | Prepare release notes |
| Deployment fails | Investigate the failed deployment |

Start with opted-in changes from trusted contributors. Pending submissions
never trigger a task. Group failures for the same revision, deduplicate
delivery retries and skip resolved failures or superseded revisions.
Limit automatic attempts per change so an agent's own failing fix cannot
start an endless loop. A proposed fix goes through normal review.

Connect the native Origin and SourceOrigin integrations in the fork to
**Open in T3 Code** links from repositories and changes. Use events and
public APIs in both directions. Share review progress and the inbox.

**Open.** A project task in T3 Code could produce related stacks across
repositories. Reconsider embedding T3 Code after trying the handoff.
SourceOrigin's [status view](projects.md#contributor-status) stays useful
with any client.

## Also far away

Each of these is described where it was discussed. They are listed here so
that nothing is missed when this page becomes issues.

| Idea | Status | Where |
| --- | --- | --- |
| Project pages, status and settings | Decided in shape | [projects](projects.md) |
| Release channels: nightly and stable for the CLI and the SDKs, feature flags for the hosted service | Deferred | [origin](origin.md#releases-and-channels) |
| Private changes, for sensitive fixes | Decided, to design. origin#87 | [origin](origin.md#private-changes) |
| Hidden folders, once the git mirror is no longer needed | Decided. origin#71 | [origin](origin.md#hidden-paths) |
| Rotating and recovering authority keys, and a key per repository | Open. origin#79 and origin#72 | [origin](origin.md#authority-keys) |
| More than one server: a storage boundary, object storage, events that survive a change of server | Deferred. origin#65 | [origin](origin.md#more-than-one-server) |
| An automatic CI worker in a sandbox, and other CI systems as statement issuers | Deferred | [origin](origin.md#ci) |
| Importing a git repository's history | Deferred. origin#82 | [origin](origin.md#the-git-mirror) |
| Platform-wide request and bandwidth limits, including lower limits for anonymous callers | Decided, deferred | [triage](triage.md#hosted-limits) |
| Storage budgets | Deferred. See origin#83 | [roadmap](roadmap.md) |
| The T3 Code pull request provider and development inbox | Provider in milestone 4, inbox later | [platform](platform.md#t3-code) |
| Moving Origin Auth's settings, developer console and admin dashboard to SvelteKit, then its remaining pages to maud | Decided, after the product's frontend exists | [frontend](frontend.md#moving-over) |
| Standalone `apps/analytics` service (`sourceorigin-analytics`) wrapping ClickHouse for external/browser ingest, complex filtering, rollups and user-facing repo insights | Deferred | [repository](repository.md#the-analytics-database) |
| Specific registry integrations, more notification channels, money, community features, content moderation | Not discussed | [platform](platform.md#not-discussed-yet) |
