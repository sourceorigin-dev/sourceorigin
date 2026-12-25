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
| [Publication and recovery](recovery.md) | What a successful write guarantees, how to restore a repository and what to prove before moving development |
| [The platform](platform.md) | What SourceOrigin stores, its services, hosting, notifications, integrations and product ideas |
| [Project pages and releases](projects.md) | Default pages, versioned settings, contributor status and individual releases |
| [External contributions](triage.md) | Public triage, private submissions, vulnerability reports and admission |
| [The frontend](frontend.md) | Why Topcoat goes, why SvelteKit replaces it, and what the experiment that chose it found |
| [The repository, CI and deployment](repository.md) | The layout of this repository, the databases, the piqueld applications, CI by area and the tests to add |
| [Distant plans and ideas](later.md) | What is agreed in outline and far away, such as organizations. It becomes issues and a roadmap once the core product is done |
| [The council review](review.md) | What three reviewers found in this plan, what was decided about each finding, and what is still unanswered |
| [The original notes](notes.md) | piquel's notes that started the discussion, unchanged |

Linear tracks Origin and SourceOrigin in ORI, and piqueld, infrastructure
and Standard in PQD. Earlier entries retain their GitHub issue numbers.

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
| Where data lives | Reviews, CI results, deploys and releases are Origin statements. The platform database holds hosted `HEAD` and service state | Decided | [platform](platform.md#data-lives-in-origin) |
| Permissions | No second permission system. The permissions page edits `policy.toml` and lands the change on `policy` | Decided | [platform](platform.md#permissions) |
| Repository metadata | Keep `policy` separate from an optional `meta` target for descriptive information | Decided | [origin](origin.md#portable-metadata) |
| Sign-in for Origin | Stock Origin validates tokens from an OpenID Connect issuer. On SourceOrigin, every caller signs in through Origin Auth | Decided | [origin](origin.md#sign-in-with-openid-connect) |
| Principals | Records hold an opaque, stable ID, never a name. One issuer per repository, named in its policy | Decided | [origin](origin.md#principals) |
| Display names | The identity provider is the only source of names. Origin asks it through a lookup | Decided | [origin](origin.md#display-names) |
| Readable policy files | How `policy.toml` stays readable when it holds IDs | Open | [origin](origin.md#readable-policy-files) |
| Authorization in Origin | Origin checks stable identity, capabilities under current policy narrowed by credentials, and change audience separately | Decided in outline | [origin](origin.md#authorization) |
| Hosting | One Origin node with a local volume, built in `apps/origin-host` over Origin's `origin-server` library crate (Apache-2.0). Stock `origin serve` uses the same crate. Every environment has its own node and key | Decided | [origin](origin.md#finding-repositories) |
| Authority key | One node key per environment, mounted as a piqueld secret with offline recovery. Rotation is deferred | Decided in part | [origin](origin.md#authority-keys) |
| Before keeping history | Ignore rules, record times, principal IDs, repository identity and a store version | Decided | [origin](origin.md#before-keeping-history) |
| Origin's roadmap | Four milestones in `sourceorigin-dev/origin`, with epics as parent issues: v0.1 the prototype merged, v0.2 hostable, v0.3 daily use, v1.0 the rest | Decided | [roadmap](roadmap.md#origins-milestones) |
| Origin libraries | Publish Origin before adding dependencies in SourceOrigin, Standard or piqueld. Review the GitHub draft before publication | Decided | [roadmap](roadmap.md#distributing-origin-to-the-other-projects) |
| Finding repositories | The hosted `RepoCatalog` makes live lookups through a private piqueld link to the platform API and reuses open stores by ID | Decided | [origin](origin.md#catalog-access) |
| Projects | Top-level projects give repositories stable `<project>/<repo>` URLs. Set membership per repository initially | Decided | [platform](platform.md#projects) |
| Project homepage | Read `project.toml` on the default repository's `meta` target. Fall back to the README and offer setup to maintainers | Decided | [projects](projects.md) |
| Contributor status | Show ready and blocked changes in SourceOrigin. Keep agent work in T3 Code | Decided | [projects](projects.md#contributor-status) |
| External contributions | Public triage by default when opening a public repository to contributions. Admit each change once, then its author can push updates directly | Decided in outline | [triage](triage.md) |
| Triage ownership | Origin defines the optional protocol. Hosts manage temporary storage and the queue. Contributors keep a local copy until admission | Decided | [triage](triage.md#who-owns-triage) |
| Security triage | Origin stages and admits private changes. SourceOrigin manages independent reports, discussions, moderation and later public advisories | Decided in outline | [triage](triage.md#security-triage) |
| Review and discussion | Origin stores portable review decisions and evidence. SourceOrigin owns conversations and moderation | Decided | [platform](platform.md#data-lives-in-origin) |
| Statement subjects | Use a stable `ChangeId` for facts about the whole change | Decided | [origin](origin.md#statements-about-a-change) |
| Independent statements | An issuer can add several claims of the same kind on one subject and replace or withdraw each by ID | Decided | [origin](origin.md#independent-statements) |
| Landing policy | Every `require` rule must be satisfied. Any matching `block` rule prevents landing. Permission to approve gives no implicit veto | Decided | [origin](origin.md#landing-requirements) |
| Evidence scope | Requirements and holds may apply across revisions of a change. Code reviews and checks retain their coverage rules | Decided | [origin](origin.md#landing-requirements) |
| Conflicting verdicts | An issuer with active `PASS` and `FAIL` for the same subject and kind cannot satisfy that requirement until it resolves the conflict | Decided | [origin](origin.md#landing-requirements) |
| Report links | SourceOrigin issues statements for shareable relationships and keeps confidential links solely in the platform | Decided | [triage](triage.md#report-links) |
| Rate limits | SourceOrigin enforces global request and bandwidth limits. Only explicit repository overrides live in `meta` | Decided | [triage](triage.md#hosted-limits) |
| Names | Origin Auth reserves and confirms a name for a stable project ID. SourceOrigin activates the pending project after confirmation | Decided | [platform](platform.md#creating-a-project) |
| Visibility | Everyone able to see a project must be able to read its default repository. If access narrows, show the catalog overview and notify maintainers | Decided | [platform](platform.md#project-visibility) |
| Project membership | Templates and administrator-driven changes across repositories | Deferred | [later](later.md#shared-project-membership) |
| Public APIs | Use Origin directly for repository operations. SourceOrigin adds hosting and personal state. Check revision expectations where stale data could change intent | Decided | [platform](platform.md#public-apis) |
| Organizations | An owner that isn't a person: a name, administrators, a roster and billing. No teams at first. Moving a project to an org changes zero URLs | Decided, far away | [later](later.md#organizations) |
| Repositories | Private when created, public by the owner's choice, three per account unless an administrator changes it. A public one can be cloned without an account | Decided | [platform](platform.md#projects) |
| Colocated mode | Try the native workspace adapter first | On hold | [origin](origin.md#colocated-mode) |
| Encrypted remotes | The CLI and SDK support HTTPS | Decided | [origin](origin.md#operations) |
| Publication | Each instance has one private `HEAD` pointing directly to an immutable transaction. Ordinary sync transfers authorized records | Decided | [recovery](recovery.md#what-makes-a-write-visible) |
| Adaptive group commit | Start immediately. Publish a bounded group with one atomic `HEAD` update, keeping one transaction and receipt per logical operation | Decided | [recovery](recovery.md#adaptive-group-commit) |
| Publication boundaries | Only the final transaction of each atomic group carries `ends_publication = true`. Only these transactions on the committed chain were published tips | Decided | [recovery](recovery.md#publication-boundaries) |
| Events | Each stateless encrypted cursor lasts 30 days from issuance by default, configurable per host. Reconcile visible state on expiry or an access change | Decided | [origin](origin.md#cursor-lifetime) |
| Landing | Publish at most one successor per target and predecessor, including genesis. Hash the unsigned acceptance and store its detached signature in the committed transaction | Decided | [recovery](recovery.md#publishing-a-landing) |
| Durability | Store required objects twice before advancing hosted `HEAD`. Every acknowledged PostgreSQL `HEAD` update must survive primary loss | Required before cutover. Infrastructure design and implementation deferred | [recovery](recovery.md#hosted-storage) |
| Completeness | Rebuild each instance's retention obligations from repository and workspace roots with scoped exceptions. Missing required bytes are damage | Decided | [recovery](recovery.md#what-each-instance-must-retain) |
| Local edits | Retain both sides of each change where present, including reused bytes, plus its metadata, trees and local dependencies | Decided | [recovery](recovery.md#local-edits-and-active-workspaces) |
| Offline undo | Each active workspace retains materialized content and needed bases for its current and immediately previous checkouts | Decided | [recovery](recovery.md#local-edits-and-active-workspaces) |
| Offline pins | Target pins follow the latest acceptance and change pins follow every visible head. Acceptance and revision pins stay fixed. Pins last until explicitly removed from the repository instance | Decided | [recovery](recovery.md#offline-pins) |
| Historical file redaction | Follow explicit renames within the selected history. Preview shared content and ambiguous paths. The administrator confirms the distinct content IDs before publication | Decided | [origin](origin.md#erasing-content) |
| Tree redaction | Block listing and traversal by default. Redacting shared descendants repository-wide requires explicit recursion and an impact preview | Decided | [origin](origin.md#erasing-content) |
| Lifting a redaction | A lift alone restores nothing. Deliberately reintroducing the identical object restores access through all eligible historical references | Decided | [origin](origin.md#erasing-content) |
| Local work after a push | By default, keep locally authored work until explicitly released. An opt-in policy can release the exact work confirmed durable on the remote, subject to all other retention obligations | Decided | [recovery](recovery.md#local-retention-after-a-push) |
| Git mirror | A one-way Origin-to-git mirror, built before the web UI, for Nix, Cargo and as the fallback. It continues the existing git history | Decided | [origin](origin.md#the-git-mirror) |
| CI | No automatic CI at first. Checks are run by hand, after review. A worker in a sandbox comes later | Decided | [origin](origin.md#ci) |
| Deploys | piqueld builds from Origin, told by a webhook. Deploys are recorded as statements. Environments stay in piqueld | Decided | [origin](origin.md#deploys) |
| Hidden paths | Only folders can be hidden, each with a nonce. Built once the mirror is no longer needed | Decided | [origin](origin.md#hidden-paths) |
| Origin compatibility | Every later client reads history from 0.1.0 onward. Only minor releases may change formats. Older clients ask the user to update when they encounter a newer format | Decided | [roadmap](roadmap.md#revision-compatibility) |
| Frontend framework | SvelteKit, chosen by an experiment against React with TanStack Start. The product renders on a server | Decided | [frontend](frontend.md#the-experiment) |
| Topcoat | It goes entirely. The pages that stay in Rust move to maud, last. One stylesheet is the source of the look for both kinds of page, and a browser test compares them | Decided | [frontend](frontend.md#topcoat-goes) |
| Origin Auth's pages | Sign-in, consent and recovery stay in Origin Auth (`rp_id = "auth.sourceorigin.dev"`, step-up redirect for passkey confirmation). Settings on their own hostname, developer console and unified admin dashboard move to SvelteKit | Decided | [frontend](frontend.md#the-account-api) |
| Between services | Internal calls use private listeners linked through piqueld; `apps/origin-host` serves the data plane (and streamed diffs directly to the browser) while `apps/sourceorigin` serves the control plane | Decided | [platform](platform.md#services) |
| Private changes | Commit the initial audience atomically with the change. Audience updates preserve revision IDs. Protect related records and dependencies | Decided | [origin](origin.md#private-changes) |
| Audience management and disclosure | Policy grants separate rights to manage participants and to make a change public. Each can cover the caller's own changes or any ordinarily accessible change | Decided | [origin](origin.md#managing-an-audience-and-disclosing-a-change) |
| Group audiences | Current group members join the audience for earlier work still shared with the group. Leaving preserves independent grants | Decided | [origin](origin.md#group-audiences) |
| Wider disclosure | Every target reader must be allowed to see the change. Explicitly disclose the entire change or create an independent one with its own reviews and checks | Decided | [origin](origin.md#landing-for-a-wider-audience) |
| Derivation links | An optional private transaction effect links the exact source and initial destination revisions. Ordinary readers need current access to both | Decided | [origin](origin.md#derivation-links) |
| Hosting trust | The hosting authority can read and process repository contents in plaintext | Decided | [origin](origin.md#private-changes) |
| Full repository history | A repository owner can explicitly grant access to all retained committed activity. Administration, file reads and operator replication are separate | Decided. Proposed name `history.full` | [origin](origin.md#full-repository-history) |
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

The SourceOrigin design thread coordinates [phases 0–6](roadmap.md#release-and-cutover-boundaries).
Existing pull requests stay with their owners. Publish Origin before
building the project and repository catalog and connecting it to Origin Host.

SourceOrigin deploys continuously. Its APIs and SDKs have versions.
Earlier references to SourceOrigin v0.2 group milestones 0 and 1.

## Open questions

- How to handle project renames and transfers across [name claims](platform.md#names).
- The wire format for [remote discovery](origin.md#remote-addresses) and
  the file format for [portable metadata](origin.md#portable-metadata).
- The [triage protocol and storage interface](triage.md#who-owns-triage),
  expiry extensions and [stacks with several authors](triage.md#stacks-and-limits).
- How [Security triage](triage.md#security-triage) routes and retains
  private submissions and reports, and how to encode shareable report links.
- How to encode [change subjects](roadmap.md#statement-subject-compatibility)
  and whether to migrate existing statement kinds.
- Whether to [coordinate releases](later.md#project-releases) across repositories.
- How `policy.toml` stays readable once principals are IDs. See
  [readable policy files](origin.md#readable-policy-files).
- How [authorization](origin.md#authorization) handles group identity
  and reuse, per-change delegation and new policy defaults.
- How to rotate authority keys and recover after losing every copy.
  See [authority keys](origin.md#authority-keys).
- Which storage encryption design the [trusted host](origin.md#private-changes) uses.
- Which Git assumptions remain after the [agent workflow rehearsal](roadmap.md#agent-workflow-rehearsal).
- How to record [agent attribution](platform.md#friendly-to-agents).
- Everything in [not discussed yet](platform.md#not-discussed-yet).
