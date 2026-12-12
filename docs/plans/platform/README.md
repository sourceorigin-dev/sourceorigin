# The SourceOrigin platform plan

This folder records the plan for the SourceOrigin platform: the service that
hosts [Origin](https://github.com/sourceorigin-dev/origin) repositories. It was
written from a planning discussion on 12 and 13 November 2026, and it keeps
every decision, proposal and open question from that discussion.

It is a plan, not documentation. It says what we intend to build, not how
SourceOrigin works today. Nothing here is listed in `docs/SUMMARY.md`, so none
of it is published in the book.

## Keeping it current

This is the design document of the whole product while it is being planned.
Update it in the same session whenever something is decided, changed or
dropped, and push the change to its pull request,
[sourceorigin#527](https://github.com/sourceorigin-dev/sourceorigin/pull/527).
A decision that only lives in a conversation is lost.

## The goal

Move all of piquel's development off Git and GitHub onto SourceOrigin, as early
as possible. Using the platform every day is the fastest way to find its
problems and to get ideas for it. That is why the platform starts almost at the
same time as Origin itself.

## The pages

| Page | What it holds |
| --- | --- |
| [Roadmap](roadmap.md) | The milestones, what each one waits for, and where the three repositories stood when this was written |
| [What the platform needs from Origin](origin.md) | Identity, authorization, keys, the registry, the git mirror, hidden paths, and what running more than one server needs |
| [The platform](platform.md) | What SourceOrigin stores, its services, hosting, notifications, integrations and product ideas |
| [Project pages and releases](projects.md) | Default pages, versioned settings, contributor status and individual releases |
| [External contributions](triage.md) | Public triage and admission before an outside change enters a repository |
| [The frontend](frontend.md) | Why Topcoat goes, why SvelteKit replaces it, and what the experiment that chose it found |
| [The repository, CI and deployment](repository.md) | The layout of this repository, the databases, the piqueld applications, CI by area and the tests to add |
| [Distant plans and ideas](later.md) | What is agreed in outline and far away, such as organizations. It becomes issues and a roadmap once the core product is done |
| [The council review](review.md) | What three reviewers found in this plan, what was decided about each finding, and what is still unanswered |
| [The original notes](notes.md) | piquel's notes that started the discussion, unchanged |

Issues are written with their repository: origin#54 is in
`sourceorigin-dev/origin`, sourceorigin#68 in this repository, and piqueld#340
in `sourceorigin-dev/piqueld`.

## How to read a status

Every item carries one of these:

- **Decided**: piquel agreed to it in the discussion.
- **Proposed**: suggested, and not answered yet. Treat it as a default, not a
  decision.
- **Open**: needs more thought before anyone can decide.
- **Deferred**: agreed, but for a later milestone.
- **Dropped**: considered and rejected. The reason is kept so it isn't proposed
  again.

## Decisions at a glance

| Topic | Decision | Status | Page |
| --- | --- | --- | --- |
| Where data lives | Reviews, CI results, deploys and releases are Origin statements. PostgreSQL holds only what can't live in a repository | Decided | [platform](platform.md#data-lives-in-origin) |
| Permissions | No second permission system. The permissions page edits `policy.toml` and lands the change on `policy` | Decided | [platform](platform.md#permissions) |
| Repository metadata | Keep `policy` separate from an optional `meta` target for descriptive information | Decided | [origin](origin.md#portable-metadata) |
| Sign-in for Origin | Stock Origin validates tokens from an OpenID Connect issuer. On SourceOrigin, every caller signs in through Origin Auth | Decided | [origin](origin.md#sign-in-with-openid-connect) |
| Principals | Records hold an opaque, stable ID, never a name. One issuer per repository, named in its policy | Decided | [origin](origin.md#principals) |
| Display names | The identity provider is the only source of names. Origin asks it through a lookup | Decided | [origin](origin.md#display-names) |
| Readable policy files | How `policy.toml` stays readable when it holds IDs | Open | [origin](origin.md#readable-policy-files) |
| Authorization in Origin | Origin's defaults are too open for a public host. piquel is designing a proper authorization system | Open | [origin](origin.md#authorization) |
| Hosting | One Origin node with a local volume, built in `apps/origin-host` over Origin's `origin-server` library crate (Apache-2.0). Stock `origin serve` uses the same crate. Every environment has its own node and key | Decided | [origin](origin.md#finding-repositories) |
| Authority key | One node key for every hosted repository, mounted as a piqueld secret. Rotation and recovery are still to design | Decided in part | [origin](origin.md#authority-keys) |
| Before keeping history | Ignore rules, record times, principal IDs, repository identity and a store version | Decided | [origin](origin.md#before-keeping-history) |
| Origin's roadmap | Four milestones in `sourceorigin-dev/origin`, with epics as parent issues: v0.1 the prototype merged, v0.2 hostable, v0.3 daily use, v1.0 the rest | Decided | [roadmap](roadmap.md#origins-milestones) |
| The open pull requests | Nothing in the stack has to change for hosting. piquel reviews and merges it from the bottom | Decided | [roadmap](roadmap.md#origin) |
| Finding repositories | `origin-server` exposes an async `RepoCatalog` for two-segment routes. The hosted implementation is under discussion | Decided in part | [origin](origin.md#catalog-access) |
| Projects | Top-level projects give repositories stable `<project>/<repo>` URLs. Set membership per repository initially | Decided | [platform](platform.md#projects) |
| Project homepage | Read `project.toml` on the default repository's `meta` target. Fall back to the README and offer setup to maintainers | Decided | [projects](projects.md) |
| Contributor status | Show ready and blocked changes in SourceOrigin. Keep agent work in T3 Code | Decided | [projects](projects.md#contributor-status) |
| External contributions | Public triage by default when opening a public repository to contributions. Admit each change once, then its author can push updates directly | Decided in outline | [triage](triage.md) |
| Triage ownership | Origin defines the optional protocol. Hosts manage temporary storage and the queue. Contributors keep a local copy until admission | Decided | [triage](triage.md#who-owns-triage) |
| Rate limits | SourceOrigin enforces global request and bandwidth limits. Only explicit repository overrides live in `meta` | Decided | [triage](triage.md#hosted-limits) |
| Names | Origin Auth reserves and confirms a name for a stable project ID. SourceOrigin activates the pending project after confirmation | Decided | [platform](platform.md#creating-a-project) |
| Visibility | Everyone able to see a project must be able to read its default repository | Decided | [platform](platform.md#project-visibility) |
| Project membership | Templates and administrator-driven changes across repositories | Deferred | [later](later.md#shared-project-membership) |
| Public APIs | Use Origin directly for repository operations. SourceOrigin adds hosting and personal state. Check revision expectations where stale data could change intent | Decided | [platform](platform.md#public-apis) |
| Organizations | An owner that isn't a person: a name, administrators, a roster and billing. No teams at first. Moving a project to an org changes zero URLs | Decided, far away | [later](later.md#organizations) |
| Repositories | Private when created, public by the owner's choice, three per account unless an administrator changes it. A public one can be cloned without an account | Decided | [platform](platform.md#projects) |
| Colocated mode | Try the native workspace adapter first | On hold | [origin](origin.md#colocated-mode) |
| Encrypted remotes | The client has no TLS, which blocks a hosted node. Fixed in v0.2 | Decided | [origin](origin.md#operations) |
| Backups | Recover every acknowledged push and landing from a stopped-node backup and an independent archive. Prove it after losing the primary volume | Decided | [platform](platform.md#hosting-and-backups) |
| Git mirror | A one-way Origin-to-git mirror, built before the web UI, for Nix, Cargo and as the fallback. It continues the existing git history | Decided | [origin](origin.md#the-git-mirror) |
| CI | No automatic CI at first. Checks are run by hand, after review. A worker in a sandbox comes later | Decided | [origin](origin.md#ci) |
| Deploys | piqueld builds from Origin, told by a webhook. Deploys are recorded as statements. Environments stay in piqueld | Decided | [origin](origin.md#deploys) |
| Hidden paths | Only folders can be hidden, each with a nonce. Built once the mirror is no longer needed | Decided | [origin](origin.md#hidden-paths) |
| Release channels | Nightly and stable map to targets for the CLI and the SDKs. The hosted service uses feature flags on one version | Deferred | [origin](origin.md#releases-and-channels) |
| Frontend framework | SvelteKit, chosen by an experiment against React with TanStack Start. The product renders on a server | Decided | [frontend](frontend.md#the-experiment) |
| Topcoat | It goes entirely. The pages that stay in Rust move to maud, last. One stylesheet is the source of the look for both kinds of page, and a browser test compares them | Decided | [frontend](frontend.md#topcoat-goes) |
| Origin Auth's pages | Sign-in, consent and recovery stay in Origin Auth (`rp_id = "auth.sourceorigin.dev"`, step-up redirect for passkey confirmation). Settings on their own hostname, developer console and unified admin dashboard move to SvelteKit | Decided | [frontend](frontend.md#the-account-api) |
| Between services | Internal calls use private listeners linked through piqueld; `apps/origin-host` serves the data plane (and streamed diffs directly to the browser) while `apps/sourceorigin` serves the control plane | Decided | [platform](platform.md#services) |
| Private changes | A change can be made private by choice, for sensitive fixes | Decided | [origin](origin.md#private-changes) |
| Diff performance | Diffs must be as fast as Pierre's diffshub. Origin gains a diff endpoint | Decided | [frontend](frontend.md#what-pierre-provides) |
| Incremental review | Open a stack at the files that need review. Each file has its own private review position in PostgreSQL | Decided | [platform](platform.md#marking-files-as-reviewed) |
| Development inbox | Show decisions needed across projects separately from work in progress | Decided | [platform](platform.md#notifications) |
| Integrations | A worker that needs only Origin's API is an Origin plugin. One that needs accounts, tenancy or billing lives here | Decided | [platform](platform.md#integrations) |
| T3 Code | Native Origin workspaces in the fork for milestone 1, pull request provider for milestone 4. Other clients can use the same public APIs | Decided | [platform](platform.md#t3-code) |
| Repository layout | Origin stays its own repository. `apps/auth-service` becomes `apps/auth`, `apps/web` becomes `apps/sourceorigin`, the database crate is renamed, each service gets its own database | Decided | [repository](repository.md) |
| piqueld applications | Three: `sourceorigin-auth`, `sourceorigin-origin` and `sourceorigin`. Telemetry and analytics are in each environment's ClickHouse | Decided |
| The analytics database | ClickHouse is never the source of truth, every service (including `apps/origin-host` via `tracing`) records into it the same way, it runs in `sourceorigin-auth`, and its backup is not drilled | Decided | [repository](repository.md#the-analytics-database) |
| Issues | Issues live in Linear. No project management system is built | Decided | [platform](platform.md#dropped) |
| Issues as changes, `production` as a target, reviewed marks as statements | Not built | Dropped | [platform](platform.md#dropped) |

## What comes next

While the Origin stack lands, exercise one change against a disposable
repository, adapt the development tools and separate piqueld's source
providers. See [work that can start now](roadmap.md#work-that-can-start-now).

Writing SourceOrigin's own milestone 0 as issues in its v0.2 milestone was
offered and declined for now.

## Open questions

- Whether the host uses a [private catalog API](origin.md#catalog-access)
  over a piqueld link or a restricted PostgreSQL role.
- How to allocate reserved names and release failed [name claims](platform.md#names).
- The wire format for [remote discovery](origin.md#remote-addresses) and
  the file format for [portable metadata](origin.md#portable-metadata).
- The [triage protocol and storage interface](triage.md#who-owns-triage),
  expiry extensions and [stacks with several authors](triage.md#stacks-and-limits).
- Whether to [coordinate releases](later.md#project-releases) across repositories.
- Which [encoding details](origin.md#before-keeping-history) need to be
  settled before committing the final test vectors.
- Everything under [still to answer](review.md#still-to-answer) in the council
  review.
- How `policy.toml` stays readable once principals are IDs. See
  [readable policy files](origin.md#readable-policy-files).
- What Origin's authorization system looks like. It is needed before
  accounts open to anyone, and not before the first repository. See
  [authorization](origin.md#authorization).
- How authority keys are rotated and recovered. It is needed, and deferred.
  See [authority keys](origin.md#authority-keys).
- How private changes work. See [private changes](origin.md#private-changes).
- Which Git assumptions remain after the [agent workflow rehearsal](roadmap.md#agent-workflow-rehearsal).
- How to record [agent attribution](platform.md#friendly-to-agents).
- Everything in [not discussed yet](platform.md#not-discussed-yet).
