# Distant plans and ideas

This page collects what is agreed in outline and far away. None of it is on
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

## Also far away

Each of these is described where it was discussed. They are listed here so
that nothing is missed when this page becomes issues.

| Idea | Status | Where |
| --- | --- | --- |
| Projects as a product: pages, members, settings | Decided in shape | [platform](platform.md#projects) |
| Release channels: nightly and stable for the CLI and the SDKs, feature flags for the hosted service | Deferred | [origin](origin.md#releases-and-channels) |
| Private changes, for sensitive fixes | Decided, to design. origin#87 | [origin](origin.md#private-changes) |
| Hidden folders, once the git mirror is no longer needed | Decided. origin#71 | [origin](origin.md#hidden-paths) |
| Rotating and recovering authority keys, and a key per repository | Open. origin#79 and origin#72 | [origin](origin.md#authority-keys) |
| More than one server: a storage boundary, object storage, events that survive a change of server | Deferred. origin#65 | [origin](origin.md#more-than-one-server) |
| An automatic CI worker in a sandbox, and other CI systems as statement issuers | Deferred | [origin](origin.md#ci) |
| Importing a git repository's history | Deferred. origin#82 | [origin](origin.md#the-git-mirror) |
| Storage and request budgets, and rate limits for callers who aren't signed in | Deferred. origin#83 | [platform](platform.md#projects) |
| The T3 Code pull request provider and development inbox | Provider in milestone 4, inbox later | [platform](platform.md#t3-code) |
| Moving Origin Auth's settings, developer console and admin dashboard to SvelteKit, then its remaining pages to maud | Decided, after the product's frontend exists | [frontend](frontend.md#moving-over) |
| Standalone `apps/analytics` service (`sourceorigin-analytics`) wrapping ClickHouse for external/browser ingest, complex filtering, rollups and user-facing repo insights | Deferred | [repository](repository.md#the-analytics-database) |
| Registries, more notification channels, money, community features, content moderation | Not discussed | [platform](platform.md#not-discussed-yet) |
