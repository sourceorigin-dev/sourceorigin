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
3. For triage, send the new objects to temporary storage. Return a
   **Submitted for triage** receipt with a stable link, change, submitted
   revision and expiry. Make clear that the work can be dropped. Keep
   the local copy. Ordinary repository pushes have a stronger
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

Pending submissions are public on public repositories. Let visitors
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
discussion available through public APIs.

## Fetching pending work

**Proposed.** Allow an explicit fetch of a pending change by its link or
ID, including by its author on a second machine. Resolve the specific
submitted version and materialize it in a fresh local workspace on
request. Show its pending status and source. Neither fetching nor opening
that workspace admits the change. An ordinary clone or fetch skips the
queue. A local checkout survives server-side expiry.

## Stacks and limits

**Decided in outline.** Start with a repository setting of 30 days for
pending work. Show the actual deadline. Limit open changes per contributor
per repository. Apply rate limits to requests and bytes, including direct
updates after admission. Bound incomplete uploads and expire them too.

**Proposed.** Accept a related stack in one push. Show one group in the
queue and count each distinct pending change against the author's limit.
An update uses its existing slot. An admitted dependency costs no slot.
Check capacity for the whole submission before upload and tell the author
if it cannot fit. A retry must not reserve the same slots twice.

For a stack where B depends on A and C depends on B, allow a maintainer
to admit A, A and B, or all three. Show any pending prerequisites before
confirming. Leave the rest pending. If A is declined, show B and C as
blocked until the author changes their bases or withdraws them. Avoid
resetting the expiry on each push or reply. Allow a maintainer to extend
it deliberately.

**Open.** The default count, how extensions work, whether to ship stacks
immediately and how to handle a stack with several authors or branches.

## Who owns triage

**Decided.** A standard Origin client must work with any host offering
triage. Keep repository authorization in [Origin](origin.md#authorization).
The server implementation and the exact protocol are open.

**Proposed.** Define submission, pending fetch, status, admission and
decline as an optional Origin capability. Reuse Origin's transfer and
validation code. Start with a staging backend in `apps/origin-host`
behind that interface. Keep the submission logic in the shared Origin
server library so a self-hosted server can use a local directory instead.
A server with direct pushes alone needs no queue. SourceOrigin provides
the public pages, replies, moderation, notifications, reusable reasons
and hosted limits.

The repository enforces who can publish a new change directly, who can
admit one and whether the caller is the author updating an existing
change. Check current permissions and the normal rules for closed changes.
Admission never needs a per-revision grant or an edit to `policy.toml`.
Apply the normal admission rules to any new changes in the same push.

## Storage and admission

**Decided in outline.** Origin can split a push across packs and write
snapshots before checking expected heads. Route a submission before the
first pack. Keep pending objects outside the repository's store, log,
indexes and permanent archive. Pending work cannot start CI, deployments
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
4. Import through Origin's normal validation and archival path. Resume an
   interrupted import by submission version. Confirm admission only once
   the primary and independent archive are durable. Reconcile the outcome
   before removing temporary objects. Later revisions go straight to
   the admitted change.

**Open.** A second temporary copy could recover a completed submission
after loss of the staging disk. It would include the staged objects and
the metadata needed to reconstruct the queue, with the same expiry and
cleanup on withdrawal, decline or successful admission. Decide whether
the service promises recovery until expiry or offers best-effort storage
with a clear warning. This choice leaves permanent push guarantees intact.
