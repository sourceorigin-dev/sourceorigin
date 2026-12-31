# External contributions

**Decided for public hosting.** A maintainer takes a quick look and
decides whether a change belongs in the repository. Admission happens
once per change. Review, checks and landing follow in the ordinary
workflow. The first hosted remote can ship without triage.

## Contributing

1. Clone the repository, open a change locally and sign in to contribute.
   Use the same remote and `origin push` throughout. No fork is required.
2. Before the first upload, the standard Origin client learns whether it
   can push directly, submit for triage or only read. Show the visibility
   and retention terms. If a client cannot represent a pending submission,
   explain the refusal before uploading.
3. For [public triage](#maintaining-a-repository), send the new objects
   to temporary storage. Return a **Submitted for triage** receipt
   with a stable link, change, submitted
   revision and expiry. Warn that the submission can disappear before
   expiry and tell contributors to keep their local copy until admission.
   Ordinary repository pushes have a stronger
   [durability guarantee](origin.md#continuous-backup).
4. Check the status, update the submission or withdraw it. Pushing a
   new revision updates the same queue entry. Notify the contributor of
   the decision. A decline or expiry leaves local work intact.
5. After admission, push follow-up revisions directly to that change.
   Keep the same link, change ID, revision IDs and author. A new change
   from the same person goes through the usual submission rules.

## Maintaining a repository

**Decided.** Repositories can close outside contributions, triage them or
allow eligible contributors to push directly. When a public repository
enables outside contributions, default to triage. Maintainers and selected
contributors can bypass the queue. Direct push access grants no right to
land.

Ordinary submissions are public on public repositories. Let visitors
find existing work before starting their own fix and let signed-in
participants reply in support or add context. Respect the repository's
read rules, including hidden paths. Keep explicitly
[private changes](origin.md#private-changes) out of the public queue.

Keep **Triage** separate from the ordinary change list. Show the intent,
contributor and previous contributions, target, affected paths, diff
size, storage impact and any dependencies. Reuse the normal change page
for the code, history and full diff. Mark pending work and its expiry
prominently. Give maintainers two actions.

- **Admit for review** brings the change into the repository. The author
  can continue pushing to it. Reviewers can now request changes, approve
  and run checks under the usual rules.
- **Decline** gives the contributor a reason and releases temporary
  storage. Let maintainers customize reusable reasons.

**Dropped.** A request-changes step in triage and separate admission of
each revision. Public replies carry no formal review or approval.

Give designated maintainers a single outstanding inbox item per queue.
Offer daily or weekly summaries and individual notifications for
discussions someone participates in. Keep status, decisions and
discussion available through public APIs subject to current access.

## Security triage

**Decided in outline.** SourceOrigin calls the private section of triage
**Security** to encourage vulnerability reports and fixes and discourage
unrelated submissions. SourceOrigin handles spam controls, discussions,
moderation, reports, investigations and advisories.

Origin supports generic private change submission. It authorizes access,
keeps staged work confidential and admits it as an ordinary
[private change](origin.md#private-changes) with its audience in place
from the first publication. If private submission is unavailable, refuse
the upload. Never fall back to public triage. Origin needs no special
security workflow or report, discussion or advisory types.

Keep private submissions out of public queues, counts and notifications.

### Report links

**Decided.** A SourceOrigin report can exist without a patch and later
relate to several changes, for example fixes for two supported versions.
Decide where to store each link based on whether its existence can be
shared with readers of the change, including after disclosure.

- **Shareable.** SourceOrigin issues an [independent statement](origin.md#independent-statements)
  for each report linked to the [change ID](origin.md#statements-about-a-change).
  Replace or withdraw a link by its statement ID. Each statement follows
  the change's visibility. A link grants no access to the report.
- **Confidential.** Store the relationship only in SourceOrigin and show
  it only to authorized readers. Publishing the fix must reveal no trace
  of the link. Even a withdrawn statement can survive in history, so never
  issue one for this relationship.

Keep Origin's ordinary statement permissions. Integrations introduce
no separate access rules per statement.

**Later.** Publishing a public advisory is an explicit SourceOrigin
action. SourceOrigin can issue new public statements linking the fixes
to that advisory independently of any report links. The original report,
investigation and discussion can stay private.
An advisory could list affected and fixed versions, severity, mitigations,
public fixes and releases, external identifiers and reporter credit
with consent.

**Open.** The exact link payload, routing and retention for private
submissions and reports remain open.

## Fetching pending work

**Decided in outline.** Allow an explicit fetch by submission link or ID,
including by the author on a second machine. Resolve the specific
submitted version and materialize it in a fresh local workspace on
request. Show its pending status and source. Neither fetching nor opening
that workspace admits the change. An ordinary clone or fetch skips the
queue. A local checkout survives server-side expiry.

## Hosted limits

**Decided.** SourceOrigin enforces platform-wide request and bandwidth
limits across repositories. Count submissions, updates in triage and
direct pushes against the caller's shared budget. Switching repositories
or gaining direct push rights gives no extra bandwidth. Bound incomplete
uploads and expire them too.

For public triage, start with five pending changes per contributor per
repository and 30 days of retention. These are initial defaults to refine.
Show the actual expiry on each submission.

Store only explicit repository overrides in that repository's `meta`
target. SourceOrigin reads the landed settings and applies its defaults
when no override exists. Repository settings cannot lift platform limits.
Keep global limits, usage counters and enforcement in SourceOrigin.
Origin stores the file like any other versioned content. A standalone
server can use its own defaults and enforcement.

## Stacks and limits

**Decided in outline.** Accept a related stack in one push. Group it in
the queue and count each distinct pending change against the author's limit.
An update uses its existing slot. An admitted dependency costs no slot.
Check capacity for the whole submission before upload and tell the author
if it cannot fit. A retry must not reserve the same slots twice.

For a stack where B depends on A and C depends on B, allow a maintainer
to admit A, A and B, or all three. Show any pending prerequisites before
confirming. Leave the rest pending. If A is declined, show B and C as
blocked until the author changes their bases or withdraws them. Avoid
resetting the expiry on each push or reply. Allow a maintainer to extend
it deliberately.

**Open.** How extensions work, whether to ship stacks immediately and
how to handle a stack with several authors or branches.

## Who owns triage

**Decided.** Triage is an optional Origin protocol capability. A standard
client can submit, fetch pending work, check status, admit and decline
on any host offering it. Reuse Origin's transfer, validation and
[authorization](origin.md#authorization) rules. A server with direct
pushes alone needs no queue.

The host chooses how to store, present and manage submissions. SourceOrigin
provides temporary storage, queue pages, replies, moderation, notifications,
reusable reasons and [hosted limits](#hosted-limits).

The repository enforces who can publish a new change directly, who can
admit one and whether the caller is the author updating an existing
change. Check current permissions and the normal rules for closed changes.
Admission never needs a per-revision grant or an edit to `policy.toml`.
Apply the normal admission rules to any new changes in the same push.

**Proposed implementation.** Keep submission logic in the shared Origin
server library. Plug in SourceOrigin's staging backend in `apps/origin-host`.
A self-hosted server could use a local directory. The wire format and
storage interface remain open.

## Storage and admission

**Decided in outline.** Route a submission before the first pack.
Keep pending objects outside the repository's object stores, transaction
history and indexes. Pending work cannot start CI, deployments
or agent tasks.

1. Store only new objects. Resolve dependencies through a read-only view
   of repository data the caller may access. Use that view plus the staged
   objects for diffs and explicit fetches. Keep the required base available
   for the lifetime of the submission. Check access again when serving it.
2. Record the complete submission version, target, expected heads,
   revisions and dependencies. Include only required objects and permitted
   statements. Reject unrelated records.
3. At admission, check that the pending version and expected heads still
   match what the maintainer saw. If anything moved, show the update
   before proceeding. Recheck permissions, authorship and dependencies.
   Record the admitting maintainer separately from the contributor.
4. Import through [normal publication](recovery.md#publishing-a-change).
   Resume an interrupted import by submission version. Confirm admission
   only after the durable tip advances. Reconcile the outcome before
   removing temporary objects. Later revisions go straight to the
   admitted change.

**Decided.** Public triage storage is best effort initially. The expiry is a
cleanup deadline. Recovery until that date is not guaranteed. A pending
receipt must never tell the client it is safe to discard local work.

**Deferred option.** Allow a storage backend to keep an independent
temporary copy of completed submissions and the metadata needed to
recover them. Apply the same expiry and cleanup on withdrawal, decline
or successful admission to both copies.
