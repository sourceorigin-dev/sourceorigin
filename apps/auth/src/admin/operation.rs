//! The list of administrative operations, which the dashboard and the CLI must
//! both cover.

use crate::operations::operations;

operations! {
    /// Every operation [`AdminService`](super::AdminService) performs, which each
    /// new operation must join. The dashboard maps each to the page running it,
    /// or to none when only the CLI may run it, which that variant's doc
    /// comment explains. Every CLI command names the
    /// operation it runs, and a CLI test checks that each operation has a command
    /// naming it: the terminal can do whatever the dashboard does.
    pub(crate) enum AdminOperation {
        /// Search accounts.
        SearchUsers,
        /// Show one account, recording that it was viewed.
        ViewUser,
        /// Disable an account and end its sessions.
        DisableUser,
        /// Reactivate a disabled account.
        EnableUser,
        /// Start recovering an account whose owner lost every passkey.
        RecoverAccount,
        /// Undo an account's recovery for its owner, once they are confirmed.
        UndoRecovery,
        /// Schedule an account's deletion, with a grace period.
        ScheduleDeletion,
        /// Restore an account scheduled for deletion.
        RestoreUser,
        /// Delete an account at once, without a grace period. Only the CLI runs
        /// it: a purge can't be undone, so the dashboard schedules deletions
        /// instead.
        PurgeUser,
        /// Send one account a message: it lands in the account's inbox, and is
        /// emailed to its primary verified address.
        MessageUser,
        /// List invitations.
        ListInvitations,
        /// Create a signup link, mailed to an address or shown to pass on.
        CreateInvitation,
        /// Mail an open invitation's link again.
        ResendInvitation,
        /// Revoke an unredeemed invitation.
        RevokeInvitation,
        /// List OIDC clients, and the origins approved for their pages to sign
        /// users in.
        ListClients,
        /// Show one OIDC client.
        ViewClient,
        /// Register a client operators manage.
        CreateClient,
        /// Register or update a client a deployment manages. Only the CLI runs
        /// it: a deployment applies its own clients, with the secret it
        /// generated for a confidential one, and only the terminal takes a
        /// secret. The dashboard registers clients with `CreateClient`, and
        /// Origin Auth makes their secrets.
        ApplyClient,
        /// Change a client's registration.
        UpdateClient,
        /// Enable a client.
        EnableClient,
        /// Disable a client.
        DisableClient,
        /// Suspend a client, so that its owner cannot enable it.
        SuspendClient,
        /// Lift a client's suspension.
        UnsuspendClient,
        /// Delete a client for good.
        DeleteClient,
        /// Give a confidential client a new secret.
        RotateClientSecret,
        /// Show a client's SCIM target: where its accounts are pushed, and how
        /// that went last.
        ViewScimTarget,
        /// Set where a client's accounts are pushed over SCIM, with the token its
        /// app takes. Only the CLI runs it: only the terminal takes a secret, as
        /// with `ApplyClient`.
        SetScimTarget,
        /// Enable a disabled or paused SCIM target.
        EnableScimTarget,
        /// Disable a SCIM target.
        DisableScimTarget,
        /// Remove a SCIM target, with what auth knew of the accounts it pushed.
        RemoveScimTarget,
        /// Push every account of a SCIM target again, repairing any drift.
        SyncScimTarget,
        /// List the APIs registered as resources.
        ListResources,
        /// Show one resource, with its scopes and the clients it admits.
        ViewResource,
        /// Register a resource operators manage.
        CreateResource,
        /// Give a resource another name.
        RenameResource,
        /// Define a scope of a resource, or describe it anew.
        DefineResourceScope,
        /// Remove a scope from a resource.
        RemoveResourceScope,
        /// Let a client ask for a resource's tokens, with scopes of it.
        GrantResourceAccess,
        /// End a client's access to a resource.
        RevokeResourceAccess,
        /// Delete a resource for good.
        DeleteResource,
        /// Approve an origin for a client's pages to sign users in.
        ApproveRelatedOrigin,
        /// Remove an approved origin.
        RemoveRelatedOrigin,
        /// Page through domain events.
        ListEvents,
        /// List administrators.
        ListAdministrators,
        /// Make an account an administrator.
        GrantAdministrator,
        /// Remove an account's administrator rights.
        RevokeAdministrator,
        /// List accounts whose current handle is reserved, the released handles, and
        /// the handles administrators reserved.
        CheckHandles,
        /// Give an account a new handle.
        RenameHandle,
        /// Free a released handle for anyone to claim.
        ReleaseHandle,
        /// Block a handle and its look-alikes at signup, in account settings
        /// and when creating projects.
        ReserveHandle,
        /// Remove a handle from the reserved list.
        UnreserveHandle,
        /// List outbound deliveries.
        ListDeliveries,
        /// Retry a failed or cancelled delivery.
        RetryDelivery,
        /// Cancel a pending or failed delivery.
        CancelDelivery,
        /// List signing keys, with their state and dates.
        ListSigningKeys,
        /// Publish a new signing key, or make it sign at once.
        RotateSigningKey,
        /// Delete a signing key at once, such as a compromised one.
        RevokeSigningKey,
        /// Seal every signing key again under the current key-encryption key.
        RewrapSigningKeys,
        /// Recompute the audit chain and check its checkpoints.
        VerifyAuditChain,
        /// Delete the audit history through a checkpoint. Only the CLI runs it:
        /// pruning needs the schema owner, which auth never holds, so the
        /// dashboard's audit page shows the command instead.
        PruneAuditChain,
        /// List announcements, drafts and sent ones.
        ListAnnouncements,
        /// Show one announcement, with whom its email reaches.
        ViewAnnouncement,
        /// Draft an announcement to every account or to chosen ones.
        DraftAnnouncement,
        /// Change a draft announcement.
        EditAnnouncement,
        /// Delete a draft announcement.
        DiscardAnnouncement,
        /// Send a draft announcement: email it, and show it in its recipients'
        /// settings.
        SendAnnouncement,
        /// List the current alerts, or those that cleared, with their updates.
        ListAlerts,
        /// Post an update on a current alert, saying where its handling stands.
        UpdateAlert,
        /// Show what the analytics database counts: traffic, page speed,
        /// browser errors, sign-ins, passkeys and storage.
        ViewAnalytics,
        /// Show one trace's spans and log lines.
        ViewTrace,
        /// Run a read-only SQL query on the analytics database. Only the CLI
        /// runs one: free-form SQL belongs at a terminal holding the reader's
        /// credentials, not in a browser session.
        QueryAnalytics,
    }
}
