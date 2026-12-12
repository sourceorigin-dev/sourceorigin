# External contributions

**Proposed for opening repositories to outside contributors.** Let a
maintainer decide whether a contribution belongs in the repository
before storing its history there or asking reviewers to spend time on it.
Keep this out of the first hosted remote.

## Contributing

1. Clone the repository, open a change locally and sign in to contribute.
2. Push as usual. Before uploading, the client learns whether the caller
   can push directly, submit for triage or only read. Show the destination
   and retention terms. A client that cannot represent a pending submission
   must get a clear explanation instead of a misleading push success.
3. For triage, send the new objects to temporary storage. When the upload
   completes, return **Submitted for triage** with a stable link, revision
   and expiry. Keep the local work. The repository has yet to accept a push.
4. See the status, update the submission or withdraw it. An update replaces
   the pending version in the same queue entry. A maintainer can ask a
   question or decline with a reason without creating a repository change.
   Notify the contributor through their inbox. Keep their local change
   usable even after a decline or expiry.
5. Once admitted, follow the link to the ordinary Origin change. Keep the
   contributor's authorship, change ID, revision IDs and review history.
   The contributor can fetch it and continue working locally.

## Maintaining a repository

Give each repository a **Triage** queue, separate from ordinary changes.
Show the contributor, intent, target, affected paths, diff size and new
storage required. Include the revisions and dependencies that would enter
history, even if the final diff is small. Allow a full read-only preview.
Keep the queue visible to maintainers and each submission to its author by
default. Offer a digest or a single inbox count to designated maintainers.

- **Admit for review** imports the exact submission shown. It grants no
  approval, landing rights or permanent trust. Normal policy, review and
  checks apply after import.
- **Request changes** keeps the discussion and next version in triage.
- **Decline** gives the contributor a reason and releases the staged
  objects. Withdrawal and expiry also clean up the upload. Keep only the
  limited status information needed to explain the outcome.

Use repository policy for direct push rights. Maintainers and selected
contributors can bypass triage without receiving the right to land.
Repositories can also close outside submissions entirely. Keep the same
operations available to clients through the public APIs.

## Updates after admission

**Proposed starting point.** A new revision from an external contributor
is a pending update on the same change. Let reviewers admit it inline
after seeing the delta. Keep the previous admitted head intact meanwhile.
Show that an update is pending before anyone lands the old version.
An unrelated change still starts in triage.

**Open.** Should maintainers be able to allow direct follow-up pushes
for one author on one change until it closes? That would speed up review,
but an update could add arbitrary history. Keep direct access explicit,
revocable and subject to storage limits if introduced.

## Storage and admission

Origin's current push can span multiple packs and can write snapshots
before checking the expected heads. Filtering changes in the UI after
the push would leave objects in the store. Choose the destination before
the first pack and keep the whole upload there.

1. Stage only new objects. Resolve dependencies against repository data
   the contributor can read. Keep staged records out of ordinary reads,
   clones, activity, search, the permanent archive and repository events.
   Pending submissions cannot start CI, deployments or agent tasks.
2. Bound uploads by bytes, object count, outstanding submissions and
   lifetime per contributor and repository. Expire incomplete uploads too.
   Prefer an independent temporary copy for completed submissions until
   the stated deadline or a decision. Use the same cleanup rules for
   both copies. Only admission adds the work to permanent backups.
3. Seal each complete version with the target, expected heads and exact
   revisions and dependencies. Include only required objects and permitted
   statements. Reject unrelated records. For an initial implementation,
   support one change based on an existing acceptance. Explain unsupported
   stacks before uploading. Later, preview the entire stack before admitting it.
4. On admission, recheck permissions, authorship, dependencies and current
   heads. Compare the selected submission version atomically with the
   pending version. If either side moved, ask the maintainer to review the
   new state. Record who admitted it separately from who authored it.
5. Import through Origin's normal validation and
   [durability rules](origin.md#continuous-backup). Resume an interrupted
   import by submission version. Never publish duplicate changes or issue
   a successful push receipt before the independent copy is durable.
   Reclaim temporary objects only once the outcome is known.

**Open protocol work.** Origin needs a way to negotiate submission before
upload, report a distinct result and import the selected version without
impersonating the contributor. SourceOrigin can own the hosted queue,
notifications and temporary storage budgets. Decide which capabilities
belong in stock Origin and how long a submission receipt is guaranteed.
Avoid a second implementation of Origin's transfer and validation rules.
