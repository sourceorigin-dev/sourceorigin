//! Announcements to accounts: the list, one announcement with its email as its
//! recipients read it, and the form drafting one.

use super::{Action, Change, confirm, data_table, message_fields, moment};
use crate::icons::{Icon, icon};
use crate::{Checkbox, Query};
use crate::{
    clients::choice,
    email::{Mail, email_preview},
    layout::{alert_notice, page_head},
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::admin::{Announcement, AnnouncementDetail, User};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// The send page's query: the revision of the draft its sender checked, so a
/// change made meanwhile is not sent unseen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendAnnouncement {
    /// The draft's revision, as its page showed it.
    pub revision: u64,
}

impl Query for SendAnnouncement {}

/// Whom an announcement goes to, as its form chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnouncementAudience {
    /// Every account, as of its sending.
    #[default]
    Everyone,
    /// The accounts the form lists.
    Accounts,
}

/// The form drafting an announcement, or changing a draft, as typed: the
/// dashboard checks it, so a mistake is explained beside the form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftAnnouncement {
    /// The email's subject: one line, up to 150 characters.
    #[serde(default)]
    pub subject: String,
    /// Its text: up to 20,000 characters, paragraphs separated by blank lines.
    #[serde(default)]
    pub body: String,
    /// Whom it goes to.
    #[serde(default)]
    pub audience: AnnouncementAudience,
    /// For [`AnnouncementAudience::Accounts`], the accounts, one per line, each by
    /// handle, verified email or ID.
    #[serde(default)]
    pub accounts: String,
    /// Whether it is emailed to every recipient, whatever their preference.
    #[serde(default, skip_serializing_if = "Checkbox::is_off")]
    pub essential: Checkbox,
    /// What the button pressed asks for.
    #[serde(default)]
    pub intent: DraftIntent,
    /// The accounts search, as typed.
    #[serde(default)]
    pub find: String,
    /// The handle a search result's button adds to the accounts.
    #[serde(default)]
    pub add: Option<String>,
}

impl DraftAnnouncement {
    /// Whether the form only looks accounts up, or adds one: nothing is saved,
    /// and it shows again as typed.
    #[must_use]
    pub const fn composes(&self) -> bool {
        matches!(self.intent, DraftIntent::Find) || self.add.is_some()
    }

    /// Whether the accounts list `handle`, with or without its `@`, ignoring
    /// ASCII case as [`Handle::parse`](sourceorigin_common::Handle::parse) does.
    #[must_use]
    pub fn lists(&self, handle: &str) -> bool {
        self.accounts.lines().map(str::trim).any(|line| {
            line.strip_prefix('@')
                .unwrap_or(line)
                .eq_ignore_ascii_case(handle)
        })
    }

    /// Adds the account the pressed button names, by handle, to the accounts,
    /// unless they list it already, and sends the announcement to the accounts.
    pub fn add_chosen(&mut self) {
        let Some(handle) = self.add.take() else {
            return;
        };
        self.audience = AnnouncementAudience::Accounts;
        if self.lists(&handle) {
            return;
        }
        if !self.accounts.trim_end().is_empty() {
            self.accounts = format!("{}\n", self.accounts.trim_end());
        }
        self.accounts.push_str(&handle);
    }
}

/// What a draft's form asks for, by the button pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftIntent {
    /// Save it as a draft.
    #[default]
    Save,
    /// Save it, then send it as saved.
    Send,
    /// Look accounts up to add, saving nothing.
    Find,
}

/// An announcement in the list, and its page.
#[derive(Clone, Debug)]
pub struct AdminAnnouncementRow<'a> {
    /// The announcement.
    pub announcement: &'a Announcement,
    /// Its page.
    pub page: String,
}

/// What may be done to a draft: changing it on its page at `edit`, and sending
/// and discarding it, each from a dialog on the draft's page or a page of its
/// own.
#[derive(Clone, Debug)]
pub struct DraftActions<'a> {
    /// Changing its text or recipients.
    pub edit: &'a str,
    /// Sending it, which needs the dashboard's passkey confirmation.
    pub send: Action,
    /// Deleting it, which needs none.
    pub discard: Action,
}

/// Whom `announcement` goes to, in words; how many, while auth knows.
fn audience(announcement: &Announcement) -> String {
    if !announcement.recipients_kept {
        return if announcement.everyone {
            "Everyone".to_owned()
        } else {
            "Chosen accounts".to_owned()
        };
    }
    let accounts = match announcement.recipients {
        1 => "1 account".to_owned(),
        count => format!("{count} accounts"),
    };
    if announcement.everyone {
        format!("Everyone, {accounts}")
    } else {
        accounts
    }
}

/// The announcements in `rows`, newest first, with the page drafting one at
/// `create`.
#[component]
pub async fn announcement_list<'a>(
    /// The announcements, newest first.
    rows: &'a [AdminAnnouncementRow<'a>],
    /// Where an announcement is drafted.
    create: &'a str,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Announcements",
            lead: "Emails to every account, or to chosen ones, such as a security incident or a change to the privacy policy. Recipients also find them in their inbox.".to_owned(),
            actions: view! { <a class="button" href=(create)>"New announcement"</a> },
        )
        <section class="card">
            data_table(
                headings: &["subject", "to", "sent"],
                empty: "No announcement yet.",
                filled: !rows.is_empty(),
                for row in rows {
                    <tr>
                        <td><a href=(row.page.as_str())>(row.announcement.subject.as_str())</a></td>
                        <td>(audience(row.announcement))</td>
                        <td>
                            match row.announcement.sent_at {
                                Some(at) => moment(at: at),
                                None => <span class="badge warning">"Draft"</span>,
                            }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}

/// One announcement, `detail`, the chosen `accounts` it goes to, linking their
/// pages, and its email, `preview`, as it will be sent; the crumb
/// leads back to the list. A draft has its `drafts` actions; a sent one says how
/// its emails fared and how many recipients read it.
#[component]
pub async fn announcement_page<'a>(
    /// The announcement.
    detail: &'a AnnouncementDetail,
    /// The accounts chosen to receive it, each with its page.
    accounts: &'a [(&'a User, String)],
    /// The email as it will be sent.
    preview: &'a Mail,
    #[into]
    #[default]
    /// The draft-only actions, if it is still a draft.
    drafts: Option<DraftActions<'a>>,
) -> Result<impl View> {
    let announcement = &detail.announcement;
    let unmailed = announcement.recipients.saturating_sub(detail.mailed);
    let emails = detail.emails;
    let revision = announcement.revision.to_string();
    let named = format!("{} ({})", announcement.subject, announcement.id);
    Ok(view! {
        page_head(
            title: announcement.subject.as_str(),
            actions: view! {
                match announcement.sent_at {
                    Some(_) => <span class="badge ok">"Sent"</span>,
                    None => <span class="badge warning">"Draft"</span>,
                }
            },
        )
        <section class="card">
            <div class="body">
                <dl class="facts">
                    <dt>"To"</dt><dd>(audience(announcement))</dd>
                    <dt>"Essential"</dt><dd>(announcement.essentiality())</dd>
                    if announcement.recipients_kept {
                        <dt>"Emailed to"</dt>
                        <dd>
                            (format!("{} {}", detail.mailed, announcement.emailed()))
                            if unmailed > 0 {
                                <small>(format!(" · the other {unmailed} only find it in their inbox"))</small>
                            }
                        </dd>
                    }
                    <dt>"Drafted"</dt><dd>moment(at: announcement.created_at)</dd>
                    match announcement.sent_at {
                        Some(at) => {
                            <dt>"Sent"</dt><dd>moment(at: at)</dd>
                            <dt>"Read"</dt>
                            if announcement.recipients_kept {
                                <dd>(format!("by {} of {} recipients, in their inbox", detail.read, announcement.recipients))</dd>
                            } else {
                                <dd>"Unknown: whom it went to, and who read it, are deleted a year after it is sent."</dd>
                            }
                            <dt>"Emails"</dt>
                            <dd>
                                (format!(
                                    "{} sent, {} waiting, {} failed, {} cancelled",
                                    emails.succeeded, emails.pending, emails.failed, emails.cancelled,
                                ))
                                <small>" · The queue keeps sent emails 7 days, failed ones 30."</small>
                            </dd>
                        },
                        None => {
                            <dt>"Last changed"</dt><dd>moment(at: announcement.updated_at)</dd>
                        },
                    }
                </dl>
                if let Some(actions) = &drafts {
                    <p class="help">
                        (if announcement.everyone {
                            "Nothing is sent until you send it. It then goes to every account at that moment, and nobody can change it."
                        } else {
                            "Nothing is sent until you send it, and nobody can change it once it is."
                        })
                    </p>
                    <div class="row actions">
                        confirm(
                            action: &actions.send,
                            change: Change::SendAnnouncement,
                            target: named.as_str(),
                            <input type="hidden" name="revision" value=(revision.as_str())>
                        )
                        <a class="button secondary small" href=(actions.edit)>"Edit"</a>
                        confirm(action: &actions.discard, change: Change::DiscardAnnouncement, target: named.as_str())
                    </div>
                }
            </div>
        </section>
        if !accounts.is_empty() {
            <section class="card">
                <header><h2>"Chosen accounts " <span class="count">(accounts.len().to_string())</span></h2></header>
                <ul class="list">
                    for (user, page) in accounts {
                        <li>
                            <div class="text">
                                <a href=(page.as_str())>(format!("@{}", user.handle))</a>
                                <small>(user.display_name.as_str())</small>
                            </div>
                        </li>
                    }
                </ul>
            </section>
        }
        <section class="card">
            <header><h2>"The email"</h2></header>
            <div class="body stack">
                email_preview(mail: preview)
            </div>
        </section>
    })
}

/// An account the draft form's search found, and whether its accounts already
/// list it.
#[derive(Clone, Copy, Debug)]
pub struct FoundAccount<'a> {
    /// The account.
    pub user: &'a User,
    /// Whether the form's accounts list it already.
    pub added: bool,
}

/// The form drafting an announcement, or changing a draft, as `change` says,
/// with a link `back`, filled in with `form`, the accounts its search `found`,
/// and why the last attempt was refused, if it was.
///
/// Its accounts take a pasted list, one per line, and a search whose results each
/// add themselves to it; a search saves nothing. Its first button, which Enter
/// presses, searches, so Enter never sends. "Send" saves the draft and sends it
/// as saved, after the dashboard's passkey confirmation; "Save draft" needs none.
#[component]
pub async fn announcement_form<'a>(
    /// The change the form makes.
    change: Change,
    /// Where the form goes back to.
    back: &'a str,
    /// The values the form holds.
    form: &'a DraftAnnouncement,
    /// The accounts the search found.
    found: &'a [FoundAccount<'a>],
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    let chosen = form.audience == AnnouncementAudience::Accounts;
    let subject = Some(form.subject.trim()).filter(|subject| !subject.is_empty());
    let sending = Change::SendAnnouncement.confirming(subject);
    Ok(view! {
        page_head(title: change.title(), lead: change.description().to_owned())
        alert_notice(message: refusal)
        <section class="card">
            <form class="stack" method="post" data-submit-once="" data-unconfirmed="" data-confirming=(sending.as_str())>
                message_fields(subject: form.subject.as_str(), body: form.body.as_str())
                <fieldset>
                    <legend>"Send it to"</legend>
                    choice(
                        name: "audience",
                        value: Some("everyone"),
                        checked: !chosen,
                        label: view! { "Everyone" },
                        detail: view! {
                            "Every account when it is sent, disabled ones and ones being deleted included: SourceOrigin still holds their data."
                        },
                    )
                    choice(
                        name: "audience",
                        value: Some("accounts"),
                        checked: chosen,
                        label: view! { "These accounts" },
                        detail: view! { "Up to 1,000, found below or pasted into the list." },
                    )
                </fieldset>
                chosen_accounts(form: form, found: found)
                choice(
                    name: "essential",
                    checked: form.essential.0,
                    label: view! { "Essential" },
                    detail: view! {
                        "Emailed even to recipients who turned announcement emails off, without a link to unsubscribe. Only for a security incident, or a change to the privacy policy or terms."
                    },
                )
                <p class="help">"Send emails it at once, to every account when “Everyone” is chosen, and nobody can take it back. Save it as a draft to check its email first."</p>
                <div class="row actions">
                    <button name="intent" value="send" data-confirms="">"Send"</button>
                    <button class="secondary" name="intent" value="save">"Save draft"</button>
                    <a class="button secondary" href=(back)>"Cancel"</a>
                </div>
            </form>
        </section>
    })
}

/// The chosen accounts of `form`: a search, the accounts it `found`, each adding
/// itself, and the list, which also takes pasted accounts. Hidden while the form
/// chooses everyone.
#[component]
async fn chosen_accounts<'a>(
    /// The announcement being drafted.
    form: &'a DraftAnnouncement,
    /// The accounts the search found.
    found: &'a [FoundAccount<'a>],
) -> Result<impl View> {
    let find = form.find.trim();
    Ok(view! {
        <div class="stack chosen-accounts">
            <div class="row search">
                <label class="search-box grow">
                    icon(kind: Icon::Search)
                    <input
                        type="search"
                        name="find"
                        value=(find)
                        placeholder="Handle, name, email or account ID"
                        aria-label="Find accounts"
                        autocomplete="off"
                        autofocus=(!find.is_empty())
                        data-live="found-accounts"
                    >
                </label>
                <button class="secondary" name="intent" value="find" formnovalidate="" data-live-submit="">"Find"</button>
            </div>
            <div class="live-results" id="found-accounts">
                if !find.is_empty() {
                    if found.is_empty() {
                        <p class="empty">(format!("No account matches “{find}”."))</p>
                    } else {
                        <ul class="list">
                            for account in found {
                                let handle = format!("@{}", account.user.handle);
                                <li>
                                    <div class="text">
                                        <strong>(handle.as_str())</strong>
                                        <small>(account.user.display_name.as_str())</small>
                                    </div>
                                    if account.added {
                                        <span class="badge ok">"Added"</span>
                                    } else {
                                        <button
                                            class="secondary small"
                                            name="add"
                                            value=(account.user.handle.as_str())
                                            formnovalidate=""
                                            aria-label=(format!("Add {handle}"))
                                        >"Add"</button>
                                    }
                                </li>
                            }
                        </ul>
                    }
                }
            </div>
            <label>
                "Accounts"
                <textarea name="accounts" rows="5">(form.accounts.as_str())</textarea>
                <small>"One per line: a handle, a verified email or an account ID, as added above or pasted. Only used for “These accounts”."</small>
            </label>
        </div>
    })
}

#[cfg(test)]
mod tests {
    use super::{AnnouncementAudience, DraftAnnouncement};

    /// Adding an account from the search lists it once, however its handle was
    /// typed: handles match ignoring case, as `Handle::parse` lowercases them.
    #[test]
    fn announcements_list_an_account_once_whatever_its_case() {
        let mut draft = DraftAnnouncement {
            accounts: " @Ada \n".into(),
            add: Some("ada".into()),
            ..DraftAnnouncement::default()
        };
        assert!(draft.lists("ada"));
        draft.add_chosen();
        assert_eq!(draft.accounts, " @Ada \n");
        assert_eq!(draft.audience, AnnouncementAudience::Accounts);
    }
}
