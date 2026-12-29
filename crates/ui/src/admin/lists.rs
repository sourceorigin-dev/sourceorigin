//! Invitations and registration tokens on the dashboard.

use super::{Action, Badge, Change, badge, confirm, data_table, moment};
use crate::{
    clients::{copyable, registration_token_status},
    icons::Icon,
    layout::page_head,
};
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    ClientId,
    admin::{Invitation, InvitationSent, InvitationState},
};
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
    let tip = if required {
        "Single-use signup links. Signup needs one: each lets one person create an account."
    } else {
        "Single-use signup links. Signup is open, so anyone can sign up: an invitation is a signup link you can follow."
    };
    Ok(view! {
        page_head(
            title: "Invitations",
            tip: Some(tip),
            actions: view! { <a class="button" href=(create)>"Invite someone"</a> },
        )
        <section class="card">
            data_table(
                headings: &["sent to", "created", "expires", "state", ""],
                empty: "No invitation yet.",
                filled: !rows.is_empty(),
                for row in rows {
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
                                confirm(action: resend, change: Change::ResendInvitation, glyph: Icon::Send)
                            }
                            if let Some(revoke) = &row.revoke {
                                confirm(action: revoke, change: Change::RevokeInvitation, glyph: Icon::Trash)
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
    let (title, said) = match sent {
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
        page_head(title: title)
        <section class="card">
            <div class="body">
                if let InvitationSent::Link(link) = sent {
                    copyable(id: "invitation-link", label: "signup link", value: link.as_str())
                }
                <p class="help">(said) " Expires " moment(at: expires_at) "."</p>
                <div class="row"><a class="button secondary" href=(back)>"Done"</a></div>
            </div>
        </section>
    })
}

/// An initial access token and its revocation action when still usable.
pub struct RegistrationTokenRow<'a> {
    /// The public record and the clients registered with this token.
    pub token: &'a sourceorigin_common::admin::RegistrationToken,
    /// The owner's account page, or none for an operator token.
    pub owner: Option<String>,
    /// Where to revoke it.
    pub revoke: Option<Action>,
}

/// All initial access tokens and their owners, newest first.
#[component]
pub async fn registration_token_list<'a>(
    /// The tokens and their actions.
    rows: &'a [RegistrationTokenRow<'a>],
    /// Where to issue an operator token.
    create: &'a str,
    /// The dashboard overview for each registered client.
    client_page: &'a (dyn Fn(&'a ClientId) -> String + Sync),
    /// The time used to show expiry.
    now: DateTime<Utc>,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Registration tokens",
            tip: Some("Initial access tokens let clients register themselves. Revocation leaves existing clients alone."),
            actions: view! { <a class="button" href=(create)>"Create token"</a> },
        )
        <section class="card">
            data_table(
                headings: &["token", "owner", "status", "expires", "clients", ""],
                empty: "No registration tokens yet.",
                filled: !rows.is_empty(),
                for row in rows {
                    <tr id=(row.token.id.to_string())>
                        <td><strong>(row.token.label.as_str())</strong><br><code>(row.token.id.to_string())</code></td>
                        <td>
                            if let Some(href) = &row.owner {
                                <a class="mono" href=(href.as_str())>
                                    if let Some(handle) = &row.token.owner_handle {
                                        (format!("@{handle}"))
                                    } else {
                                        "Account"
                                    }
                                </a>
                            } else {
                                "Operator"
                            }
                        </td>
                        <td>registration_token_status(token: row.token, now: now)</td>
                        <td>moment(at: row.token.expires_at)</td>
                        <td>
                            <div class="stack tight">
                                for client in &row.token.clients {
                                    <a href=(client_page(&client.id))>
                                        <bdi>(if client.name.is_empty() { "Deleted client" } else { client.name.as_str() })</bdi>
                                    </a>
                                }
                            </div>
                        </td>
                        <td class="right">
                            if let Some(revoke) = &row.revoke {
                                confirm(action: revoke, change: Change::RevokeRegistrationToken, glyph: Icon::Trash, subject: row.token.label.as_str())
                            }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}
