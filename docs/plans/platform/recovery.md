# Publication and recovery

**Decided, 23 December 2026.** A hosted repository must survive the loss
of its primary volume without losing any acknowledged write. This includes
an unlanded draft, its reviews and the result of a request whose reply was
lost. Keep GitHub authoritative until the [cutover tests](#cutover-tests)
pass.

## What makes a write visible

Each repository instance has one mutable `HEAD`. Its value is the hash of
the latest immutable, canonically encoded `Transaction` object. Following
predecessor hashes reaches the first transaction. This chain is the
publication history. It needs no separate log, sequence numbers, segments
or stored metadata trees.

| Value | What it identifies |
| --- | --- |
| First signed policy acceptance | The [repository identity](origin.md#a-repositorys-identity) pinned across clones and restores |
| Revision or statement ID | One portable record, independent of how each instance learned about it |
| Signed acceptance ID | One landing step in a particular target's chain |
| Repository `HEAD` | The latest committed transaction on this instance, across all targets and changes |

A transaction records the previous hash and the facts that took effect
together. These include published record IDs and publication times, target
advances, queue changes with submitter, scope and expiry, request IDs and
original results. Later, include redactions. Replay applies recorded
outcomes. It never signs again, merges again or reevaluates old policy
decisions. Use the original signed bytes.

## Publishing a change

Origin separates immutable object storage from reading and atomically
comparing and swapping `HEAD`. Local repositories use a filesystem
`HEAD`. Hosted repositories use [SourceOrigin's database](#hosted-storage).

1. Give a multipart push a stable request ID and agree on the complete
   set to publish. Stage the parts resumably. Storing bytes makes nothing
   visible, even to someone who knows their hash.
2. Prepare expensive work concurrently. Serialize final publication per
   repository. Recheck the affected change heads, target, policy, evidence
   and other relevant preconditions. If an unrelated write advanced
   `HEAD`, retry internally against the new predecessor. Report an actual
   conflict if a condition the caller relied on changed.
3. Build the transaction with the outcome and receipt. Make every new
   required object, including the transaction itself, durable at both
   hosted destinations before attempting publication.
4. Atomically replace the expected `HEAD` with the transaction hash. This
   publishes the entire agreed set at once. A failed comparison publishes
   nothing from that attempt. Reconcile against committed history before
   retrying an uncertain outcome.
5. Confirm success only after durable publication. A retry of the same
   request returns the original result, even if later writes have advanced
   `HEAD`. Never reuse a receipt for different input. If the result cannot
   be confirmed, say so and keep the request ID for reconciliation.

**Landing.** Persist a recoverable decision for the chosen successor
before signing. A restart must never sign a competing successor for the
same target predecessor. Preserve one signed acceptance per landing step.
Resume queue work from committed state. A failed queue retry cannot undo
or turn an acknowledged evidence submission into a failure.

**Open details.** Decide how to reserve a signing decision and recover
across each interruption. Group commit may share a durable write while
retaining each operation, its preconditions and its result. Benchmark it
before settling batch size or how much of a ready queue prefix to publish.

[Pending triage](triage.md#storage-and-admission) stays separate and
best effort. Admission follows the full publication protocol.

## Hosted storage

- **Origin** owns transaction semantics, generic storage interfaces,
  replay, verification, the protocol, CLI and SDK.
- **SourceOrigin** owns the hosted adapters, database, deployment, operating
  policy and recovery. One writable host uses a local disk and a separate,
  independent object store. Keep the provider interchangeable. If either
  destination cannot durably store required objects, wait or fail without
  publishing. Never acknowledge a primary-only write.
- **piqueld** owns environment backups, restores and scheduled drills.
  Keep stopped-volume backups and retain immutable encrypted historical
  backups. Use the Pi only for those backups. Its connection is unsuitable
  for synchronous publication. Mount the private authority key as a
  piqueld secret and keep an offline recovery copy.

The platform stores hosted `HEAD` in its PostgreSQL database.
`apps/origin-host` uses the [private API](origin.md#catalog-access) to
read and conditionally advance it. Only `apps/sourceorigin` accesses SQL.
Origin assumes that a successful swap is durable.

**Required before cutover.** Every acknowledged hosted PostgreSQL
`HEAD` update must survive loss of the primary database. Independently
protect each commit and prove recovery in the [loss drill](#cutover-tests).
Periodic dumps leave a gap between backups. Infrastructure design and
implementation are deferred.

A valid older `HEAD` can omit acknowledged work. A bucket can contain
several valid successors uploaded before failed swaps. Neither listing
objects nor checking signatures proves which tip committed. If the latest
trusted tip cannot be established, keep writes disabled.

## Rebuilding the store

Packs are a physical optimization. Pack metadata separately from bulk file
content and include object kinds in pack indexes so recovery can fetch
metadata in parallel. Object locations must be discoverable without
SQLite. Repacking, batching and compression preserve all logical IDs.

1. Start at trusted `HEAD`. Follow and verify predecessor links backward,
   then replay forward into an empty SQLite index. Ignore unreachable
   uploads. Fail closed if required history is missing or corrupt.
2. For catch-up, stop the backward walk at a verified indexed ancestor.
   If the local index cannot be trusted, discard it and rebuild.
3. Verify the pinned genesis, signed target chains, published objects,
   change heads, queue and receipts. Check the index against the trusted
   tip before serving the recovered state.

**Deferred.** Measure real rebuilds before adding checkpoints, persistent
metadata trees or another transaction index. The local synthetic test
supports waiting. It does not predict production performance.

Defer garbage collection. Eventually trace from `HEAD` and all live roots,
including workspace state, and protect in-flight uploads. Apply retention
and redactions even after restoring an older backup. Keep immutable
historical backups and prevent restored redacted content from resurfacing.

## Sync and local work

Each instance records what it learned. Clone, fetch and push exchange
only authorized portable records and their required objects. Ordinary
sync, events and history queries must reveal no private transaction IDs,
sequence gaps or other clues about hidden activity. Enforce current access
even for questions about the past. Reserve exact transaction history
transfer for trusted backup, migration and restore.

Checkout and undo have lightweight, independent histories per workspace.
Navigation never advances repository `HEAD`. Local snapshots stay local
until pushed. A clone can start at the tips and cannot replace a backup.

## Cutover tests

Use a disposable repository. Record expected IDs and receipts outside
the host for comparison only. Never use them as recovery inputs.

1. Take a stopped-volume backup. Then push several changes, leave a draft
   with review and CI statements, land policy and code changes and leave
   part of a stack waiting.
2. Interrupt multipart uploads, signing and publication. Drop a successful
   reply, advance the repository and retry the original request. Check for
   one result and no duplicate landing. Simulate an unavailable destination
   and verify there is no primary-only success.
3. Fence the former writer and discard the primary volume and SQLite
   index. Simulate loss of the primary database. Test a missing tail,
   wrong identity, a corrupt dependency and a stale but valid database
   restore. Each must block writes until recovery is verified.
4. Restore the environment and key on fresh volumes. Recover the
   independently protected `HEAD` and rebuild through that tip. Run
   `origin verify`. Compare original IDs, bytes, draft files, reviews,
   CI statements, signed chains, queue state and receipts. Confirm
   staged uploads stayed invisible.
5. Clone, fetch and land again. Verify the new acceptances extend the same
   recovered chains. Repeat with piqueld's scheduled drills (PQD-88).

Measure concurrent agent pushes, publication latency and throughput,
cold rebuild, catch-up and fetch under normal and degraded networks.
Inject process, disk and network failures. Measure group commit against
individual publication with the same durability guarantees.

Also pass the [agent rehearsal](roadmap.md#agent-workflow-rehearsal)
and prove a repair build from the [one-way Git mirror](origin.md#the-git-mirror).
The mirror preserves landed source for repairs. It omits unlanded work,
policy history and signatures.
