//! The dashboard's list of invitations, and a new one.

use super::{Action, Badge, Change, badge, confirm, data_table, moment};
use crate::{clients::copyable, layout::page_head};
use chrono::{DateTime, Utc};
use sourceorigin_common::admin::{Invitation, InvitationSent, InvitationState};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// An invitation, and the changes it takes while it can still be used.
#[derive(Clone, Debug)]
pub struct InvitationRow<'a> {
    /// The invitation.
    pub invitation: &'a Invitation,
    /// Mailing it again, while it is open and was mailed.
    pub resend: Option<Action>,
    /// Revoking it, while it is open.
    pub revoke: Option<Action>,
}

impl InvitationRow<'_> {
    /// Whether it can still be used, as of `now`, as a badge.
    fn state(&self, now: DateTime<Utc>) -> Badge {
        match self.invitation.state(now) {
            InvitationState::Redeemed => Badge::new("ok", "Redeemed"),
            InvitationState::Revoked => Badge::new("danger", "Revoked"),
            InvitationState::Expired => Badge::new("neutral", "Expired"),
            InvitationState::Open => Badge::new("", "Open"),
        }
    }
}

/// The signup invitations as of `now`, with the page creating one at `create`,
/// and whether signup is `required` to start with one.
#[component]
pub async fn invitation_list<'a>(
    /// The invitations.
    rows: &'a [InvitationRow<'a>],
    /// Where an invitation is created.
    create: &'a str,
    /// The time expiry is judged at.
    now: DateTime<Utc>,
    /// Whether signing up needs an invitation.
    required: bool,
) -> Result<impl View> {
    let lead = if required {
        "Single-use signup links. Signup needs one: each lets one person create an account."
    } else {
        "Single-use signup links. Signup is open, so anyone can sign up: an invitation is a signup link you can follow."
    };
    Ok(view! {
        page_head(
            title: "Invitations",
            lead: lead.to_owned(),
            actions: view! { <a data-confirm-first="" class="button" href=(create)>"Invite someone"</a> },
        )
        <section class="card">
            data_table(
                headings: &["sent to", "created", "expires", "state", ""],
                empty: "No invitation yet.",
                filled: !rows.is_empty(),
                for row in rows {
                    let named = format!("Invitation ({})", row.invitation.id);
                    <tr>
                        <td>
                            match &row.invitation.email {
                                Some(email) => (email),
                                None => <span class="muted">"Link passed on"</span>,
                            }
                        </td>
                        <td>moment(at: row.invitation.created_at)</td>
                        <td>moment(at: row.invitation.expires_at)</td>
                        <td>badge(shown: row.state(now))</td>
                        <td class="right">
                            if let Some(resend) = &row.resend {
                                confirm(action: resend, change: Change::ResendInvitation, target: named.as_str())
                            }
                            if let Some(revoke) = &row.revoke {
                                confirm(action: revoke, change: Change::RevokeInvitation, target: named.as_str())
                            }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}

/// A new invitation, expiring at `expires_at`, as it was `sent`: its link,
/// shown only now, or the address it was mailed to. Both go back to `back`.
#[component]
pub async fn invitation_created<'a>(
    /// How the invitation was sent.
    sent: &'a InvitationSent,
    /// When it expires.
    expires_at: DateTime<Utc>,
    /// Where the page goes back to.
    back: &'a str,
) -> Result<impl View> {
    let (title, lead) = match sent {
        InvitationSent::Link(_) => (
            "Invitation created",
            "Send this link to the person you invite. It is shown only now, and works once."
                .to_owned(),
        ),
        InvitationSent::Mailed(email) => (
            "Invitation sent",
            format!(
                "Origin Auth mailed the link to {email}. The account created with it starts with this address, verified."
            ),
        ),
    };
    Ok(view! {
        page_head(title: title, lead: lead)
        <section class="card">
            <div class="body">
                if let InvitationSent::Link(link) = sent {
                    copyable(id: "invitation-link", label: "signup link", value: link.as_str())
                }
                <p class="help">"Expires " moment(at: expires_at)</p>
                <div class="row"><a class="button secondary" href=(back)>"Done"</a></div>
            </div>
        </section>
    })
}
