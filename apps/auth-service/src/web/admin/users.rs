//! Account search, one account's page, and the changes made to an account.

use super::{
    AdminApplication as App, ReasonForm, ReasonPage, Refusal, Refused, invitations, lists, settings,
};
use crate::{
    AdminError, Letter, Reason,
    account::{Subject, Viewer},
    admin::SignedInAdmin,
    deliveries::EmailSender,
    routes,
};
use sourceorigin_common::{
    AccountStatus, PictureId, SessionId, UserId,
    admin::{EventSearch, Recovery, User},
};
use sourceorigin_ui::{
    AccountLinks, AccountPages, AccountRows, AccountView, Action, Change, ConnectedAppRow, Crumb,
    EmailRow, MessageIntent, MessagePreview, MessageUser, Pager, Query, RecoveryKey, RecoveryRow,
    Rights, SessionRow, Tab, Target, UserFilter, UserRow, UserSearch,
};
use topcoat::{
    Result,
    context::Cx,
    router::{
        StatusCode, content::Form, error::see_other, href, path_param, query_params,
        response::Response, route,
    },
    view::{Child, view},
};

path_param!(pub account: UserId, error = not_found);
path_param!(pub session: SessionId, error = not_found);

/// Why the dashboard changes no administrator's account.
const ADMINISTRATOR_TARGET: &str =
    "Administrator accounts can only be changed after revoking their rights.";
/// Why the dashboard changes no administrator's own rights.
const OWN_RIGHTS: &str = "You cannot change your own rights.";
/// How many of an account's events its page shows.
const RECENT_EVENTS: usize = 10;

impl TryFrom<&MessageUser> for Letter {
    type Error = AdminError;
    /// Reads the dashboard's message form.
    fn try_from(form: &MessageUser) -> Result<Self, Self::Error> {
        Self::new(&form.subject, &form.body)
    }
}

/// The query of [`search`].
#[query_params(error = bad_request)]
struct SearchQuery {
    /// What to search for.
    q: Option<String>,
    /// The page wanted, counting from 1.
    page: Option<u32>,
    /// Whether only the administrators are listed.
    administrators: Option<bool>,
}

/// `/users`: searches accounts by handle, display name, email or ID, among
/// every account or only those that administer Origin Auth.
#[route(GET "/users")]
pub(super) async fn search(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let query = query_params::<SearchQuery>(cx)?;
    let wanted = UserSearch {
        q: query.q.clone().unwrap_or_default(),
        page: query.page,
        administrators: query.administrators.unwrap_or_default(),
    };
    let action = href!(search).resolve(cx);
    let found = App::of(cx)
        .service
        .search_users(
            &admin.operator,
            &wanted.q,
            wanted.administrators,
            wanted.page,
        )
        .await?;
    let administrators = App::administrator_ids(cx, admin).await?;
    let listing = |administrators, page| {
        UserSearch {
            page,
            administrators,
            ..wanted.clone()
        }
        .on(&action)
    };
    let pager = Pager::of(found.paging, |page| {
        listing(wanted.administrators, Some(page))
    })?;
    let filters = [
        (UserFilter::All, listing(false, None)?),
        (UserFilter::Administrators, listing(true, None)?),
    ];
    let filters = &filters
        .each_ref()
        .map(|(filter, href)| (*filter, href.as_str()));
    let filter = if wanted.administrators {
        UserFilter::Administrators
    } else {
        UserFilter::All
    };
    let rows = App::user_rows(cx, &found.users, &administrators);
    let invite = href!(invitations::create).resolve(cx);
    let (q, rows, pager, invite) = (wanted.q.as_str(), &rows, &pager, invite.as_str());
    let page = view! { cx =>
        sourceorigin_ui::user_search(
            q: q,
            filter: filter,
            filters: filters,
            rows: rows,
            pages: pager,
            invite: invite,
        )
    };
    App::render(cx, StatusCode::OK, "Users", page).await
}

/// `/users/{account}`: everything about one account, and the changes the
/// dashboard may make to it, each from its own row. It only shows, so it asks
/// for no confirmation: a change asks when it is made.
#[route(GET "/users/{account}")]
pub(super) async fn detail(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let id = *path_param::<Account>(cx)?;
    Box::pin(App::account_page(
        cx,
        admin,
        id,
        None,
        AccountRows::default(),
        None,
    ))
    .await
}

/// The addresses an account's page links and posts to.
struct AccountUrls {
    /// Disabling, enabling or restoring it, by its status.
    status: Action,
    /// Scheduling its deletion.
    delete: Action,
    /// Ending every session.
    revoke_sessions: Action,
    /// Granting it administrator rights.
    grant_rights: Action,
    /// Revoking its administrator rights.
    revoke_rights: Action,
    /// Starting a recovery.
    recover: String,
    /// Undoing its recovery.
    undo_recovery: String,
    /// Giving it a new handle.
    handle: String,
    /// Giving it a new display name.
    display_name: String,
    /// Sending it a message.
    message: String,
    /// Its security history.
    history: String,
    /// Its inbox.
    notifications: String,
    /// All its events.
    all_events: String,
    /// Its profile picture.
    profile: String,
    /// Its passkeys and social sign-in.
    sign_in: String,
    /// Its email addresses.
    emails: String,
    /// The apps that keep access to it.
    apps: String,
}

impl AccountUrls {
    /// Those of the account `id`, in `status`, each short change `inline` when
    /// the dashboard is confirmed.
    fn of(cx: &Cx, id: UserId, status: AccountStatus, inline: bool) -> Result<Self> {
        let action = |href: String| Action { href, inline };
        let events = EventSearch {
            user: Some(id),
            ..EventSearch::default()
        };
        Ok(Self {
            status: action(match status {
                AccountStatus::Active => href!(disable, Account(id)).resolve(cx),
                AccountStatus::Disabled => href!(enable, Account(id)).resolve(cx),
                AccountStatus::Deleting => href!(restore, Account(id)).resolve(cx),
            }),
            delete: action(href!(delete, Account(id)).resolve(cx)),
            revoke_sessions: action(href!(revoke_sessions, Account(id)).resolve(cx)),
            grant_rights: action(href!(grant_rights, Account(id)).resolve(cx)),
            revoke_rights: action(href!(revoke_rights, Account(id)).resolve(cx)),
            recover: href!(recover, Account(id)).resolve(cx),
            undo_recovery: href!(undo_recovery, Account(id)).resolve(cx),
            handle: href!(settings::handle, Account(id)).resolve(cx),
            display_name: href!(settings::display_name, Account(id)).resolve(cx),
            message: href!(message, Account(id)).resolve(cx),
            history: href!(settings::history, Account(id)).resolve(cx),
            notifications: href!(settings::notifications, Account(id)).resolve(cx),
            all_events: events.on(&href!(lists::events).resolve(cx))?,
            profile: href!(settings::profile, Account(id)).resolve(cx),
            sign_in: href!(settings::sign_in, Account(id)).resolve(cx),
            emails: href!(settings::emails, Account(id)).resolve(cx),
            apps: href!(settings::apps, Account(id)).resolve(cx),
        })
    }

    /// The pages changing the account.
    fn pages(&self) -> AccountPages<'_> {
        AccountPages {
            status: &self.status,
            delete: &self.delete,
            revoke_sessions: &self.revoke_sessions,
            recover: &self.recover,
            undo_recovery: &self.undo_recovery,
            handle: &self.handle,
            display_name: &self.display_name,
        }
    }

    /// What the account's page offers about administrator rights: revoking an
    /// `administrator`'s, unless the account is the signed-in one, `own`, or
    /// granting them to an account that is `grantable`, active and not being
    /// recovered.
    const fn rights(&self, administrator: bool, own: bool, grantable: bool) -> Rights<'_> {
        match (administrator, own, grantable) {
            (true, true, _) => Rights::Refused(OWN_RIGHTS),
            (true, false, _) => Rights::Revoke(&self.revoke_rights),
            (false, _, true) => Rights::Grant(&self.grant_rights),
            (false, _, false) => Rights::Unavailable,
        }
    }

    /// Where the page leads, and where its sections post.
    fn links(&self) -> AccountLinks<'_> {
        AccountLinks {
            message: &self.message,
            history: &self.history,
            notifications: &self.notifications,
            all_events: &self.all_events,
            profile: &self.profile,
            sign_in: &self.sign_in,
            emails: &self.emails,
            apps: &self.apps,
        }
    }
}

/// `/users/{account}/disable`: disables the account, ending its sessions.
#[route([GET, POST] "/users/{account}/disable")]
pub(super) async fn disable(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::Disable.page(cx, form).await
}

/// `/users/{account}/enable`: reactivates a disabled account.
#[route([GET, POST] "/users/{account}/enable")]
pub(super) async fn enable(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::Enable.page(cx, form).await
}

/// `/users/{account}/delete`: schedules the active account's deletion. Purging
/// it at once is left to the terminal: it cannot be undone.
#[route([GET, POST] "/users/{account}/delete")]
pub(super) async fn delete(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::Delete.page(cx, form).await
}

/// `/users/{account}/restore`: restores an account scheduled for deletion.
#[route([GET, POST] "/users/{account}/restore")]
pub(super) async fn restore(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::Restore.page(cx, form).await
}

/// `/users/{account}/sessions/revoke`: ends every session of the account.
#[route([GET, POST] "/users/{account}/sessions/revoke")]
pub(super) async fn revoke_sessions(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::RevokeSessions.page(cx, form).await
}

/// `/users/{account}/rights/grant`: makes the account an administrator.
#[route([GET, POST] "/users/{account}/rights/grant")]
pub(super) async fn grant_rights(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::GrantRights.page(cx, form).await
}

/// `/users/{account}/rights/revoke`: removes another administrator's rights.
#[route([GET, POST] "/users/{account}/rights/revoke")]
pub(super) async fn revoke_rights(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::RevokeRights.page(cx, form).await
}

/// `/users/{account}/sessions/{session}/revoke`: ends one session of the account;
/// another account's is not found.
#[route([GET, POST] "/users/{account}/sessions/{session}/revoke")]
pub(super) async fn revoke_session(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    let session = *path_param::<Session>(cx)?;
    AccountChange::RevokeSession(session).page(cx, form).await
}

/// What a message's form asked for, once it was posted.
enum Composed {
    /// Its text again, to change it.
    Editing(MessageUser),
    /// Its email, as it will be sent.
    Previewing(MessageUser, Letter),
    /// Nothing more: it was sent.
    Sent,
}

/// `/users/{account}/message`: writes a message to the account, shows its email
/// as it will be sent, then sends it and goes on to the account's page. Writing
/// and previewing it need no confirmation, so a long text never outlasts one;
/// sending needs the dashboard's recent one. Sent without one, the message stays
/// on its page, as typed, while the administrator confirms in another tab, then
/// sends again. An administrator's account takes one too: a message changes
/// nothing about it.
#[route([GET, POST] "/users/{account}/message")]
pub(super) async fn message(cx: &Cx, form: Option<Form<MessageUser>>) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let app = App::of(cx);
    let id = *path_param::<Account>(cx)?;
    let account = app.service.view_user(&admin.operator, id).await?;
    let back = App::account(cx, id);
    let composed = App::change(cx, form, |input: MessageUser| async move {
        if input.intent == MessageIntent::Edit {
            return Ok(Composed::Editing(input));
        }
        let letter = Letter::try_from(&input)?;
        if input.intent == MessageIntent::Preview {
            return Ok(Composed::Previewing(input, letter));
        }
        app.service
            .message_user(&admin.operator, id, letter)
            .await?;
        Ok::<_, AdminError>(Composed::Sent)
    })
    .await?;
    let (typed, letter, refusal) = match composed {
        None => (MessageUser::default(), None, None),
        Some(Ok(Composed::Sent)) => return Err(see_other(back).into()),
        Some(Ok(Composed::Editing(typed))) => (typed, None, None),
        Some(Ok(Composed::Previewing(typed, letter))) => (typed, Some(letter), None),
        Some(Err(Refused { message, form })) => {
            (form.clone(), Letter::try_from(&form).ok(), Some(message))
        }
    };
    let email = letter.map(|letter| EmailSender::preview(&letter, &app.auth));
    let preview = email.as_ref().map(|email| MessagePreview {
        email,
        address: account
            .emails
            .iter()
            .find(|address| address.primary && address.verified_at.is_some())
            .map(|address| address.address.as_str()),
    });
    let (handle, typed) = (account.user.handle.as_str(), &typed);
    let target = App::target(cx).await;
    let page = Child::new(view! { cx =>
        sourceorigin_ui::message_page(
            handle: handle,
            back: back.as_str(),
            form: typed,
            target: target,
            preview: preview,
            refusal: refusal.as_deref(),
        )
    });
    App::render(cx, StatusCode::OK, "Send a message", page).await
}

/// `/users/{account}/recover`: the account's recent recoveries, then starts one,
/// whose link only its primary verified address is mailed, and goes on to the
/// account's page. An account that was in someone else's hands needs `user
/// recover --revoke`, at the terminal, and so does every account while email is
/// disabled.
#[route([GET, POST] "/users/{account}/recover")]
pub(super) async fn recover(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::Recover.page(cx, form).await
}

/// `/users/{account}/undo-recovery`: the account's recent recoveries, then undoes
/// the one that can still be undone, for an owner support has confirmed, and goes
/// on to the account's page: in probation, it removes its passkey, withdraws
/// every consent and ends every session; its link unused, it cancels the link.
#[route([GET, POST] "/users/{account}/undo-recovery")]
pub(super) async fn undo_recovery(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    AccountChange::UndoRecovery.page(cx, form).await
}

/// A change the dashboard makes to the account its path names, each on its own
/// page, for the reason the administrator gives.
#[derive(Clone, Copy)]
enum AccountChange {
    /// `user disable`.
    Disable,
    /// `user enable`.
    Enable,
    /// `user delete`, with a grace period.
    Delete,
    /// `user restore`.
    Restore,
    /// `account … sessions revoke-all`.
    RevokeSessions,
    /// `account … sessions revoke`, of this session.
    RevokeSession(SessionId),
    /// `user recover`, mailing the link.
    Recover,
    /// `user undo-recovery`.
    UndoRecovery,
    /// `admin grant`.
    GrantRights,
    /// `admin revoke`.
    RevokeRights,
}

impl AccountChange {
    /// What it does, in the dashboard's words, and its page's crumb.
    const fn change(self) -> (Change, &'static str) {
        match self {
            Self::Disable => (Change::Disable, "Disable"),
            Self::Enable => (Change::Enable, "Enable"),
            Self::Delete => (Change::Delete, "Delete"),
            Self::Restore => (Change::Restore, "Restore"),
            Self::RevokeSessions => (Change::RevokeSessions, "Revoke sessions"),
            Self::RevokeSession(_) => (Change::RevokeSession, "Revoke a session"),
            Self::Recover => (Change::Recover, "Recover"),
            Self::UndoRecovery => (Change::UndoRecovery, "Undo a recovery"),
            Self::GrantRights => (Change::GrantAdministrator, "Grant rights"),
            Self::RevokeRights => (Change::RevokeAdministrator, "Revoke rights"),
        }
    }

    /// Makes it to the account `id`, as `admin`, for `reason`: signing sessions out
    /// through the account service, as the owner's settings and the CLI's
    /// `account` command do, and the rest through the admin service.
    async fn make(
        self,
        app: &App,
        admin: &SignedInAdmin,
        id: UserId,
        reason: Reason,
    ) -> Result<(), Refusal> {
        let (service, operator) = (&app.service, &admin.operator);
        match self {
            Self::Disable => service.disable_user(operator, id, reason).await?,
            Self::Enable => service.enable_user(operator, id, reason).await?,
            Self::Delete => service.schedule_deletion(operator, id, reason).await?,
            Self::Restore => service.restore_user(operator, id, reason).await?,
            Self::RevokeSessions => {
                let subject = Subject::operator(id, operator.clone(), reason);
                app.account.revoke_other_sessions(&subject).await?;
            }
            Self::RevokeSession(session) => {
                let subject = Subject::operator(id, operator.clone(), reason);
                app.account.revoke_session(&subject, session).await?;
            }
            Self::Recover => {
                service
                    .recover_account(operator, id, reason, &app.links, None)
                    .await?;
            }
            Self::UndoRecovery => service.undo_recovery(operator, id, reason).await?,
            Self::GrantRights => service.grant_administrator(operator, id, reason).await?,
            Self::RevokeRights => service.revoke_administrator(operator, id, reason).await?,
        }
        Ok(())
    }

    /// Its page: a `GET` asks for the reason, and a `POST` makes it, then goes
    /// back to the account's page. It names the account the crumb names, or for
    /// one session, that session of it. A recovery's pages list the account's
    /// recent recoveries below the form.
    async fn page(self, cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
        let admin = App::confirmed(cx).await?;
        let app = App::of(cx);
        let id = *path_param::<Account>(cx)?;
        let back = App::account(cx, id);
        let refused = App::submit_reason(cx, form, back.clone(), async |(), reason| {
            self.make(app, admin, id, reason).await
        })
        .await?;
        let recent = if matches!(self, Self::Recover | Self::UndoRecovery) {
            let recent = app.service.recent_recoveries(&admin.operator, id).await?;
            Some(App::recovery_rows(&recent))
        } else {
            None
        };
        let (change, crumb) = self.change();
        let account = App::target(cx).await;
        let session = match self {
            Self::RevokeSession(session) => Some(session.to_string()),
            Self::Disable
            | Self::Enable
            | Self::Delete
            | Self::Restore
            | Self::RevokeSessions
            | Self::Recover
            | Self::UndoRecovery
            | Self::GrantRights
            | Self::RevokeRights => None,
        };
        let named = session
            .as_ref()
            .zip(account.as_ref())
            .map(|(_, account)| format!("{}, session", account.name));
        let target = match &session {
            Some(session) => named.as_deref().map(|name| Target {
                name,
                id: Some(session),
            }),
            None => account,
        };
        let page = ReasonPage {
            crumb,
            target,
            ..ReasonPage::new(change, &back)
        };
        let recoveries = view! { cx =>
            if let Some(rows) = &recent {
                sourceorigin_ui::recovery_list(rows: rows)
            }
        };
        App::reason_page(cx, page, refused, recoveries).await
    }
}

impl App {
    /// Answers with the page of the account `id`, as `admin` reads it: what it is
    /// and holds, with the changes the dashboard may make to it, or, for an
    /// administrator's account, the same to read only. A `section`'s address
    /// shows it with the row of `rows` its query opens, under the section's name,
    /// and with why the change just posted there was refused, its `refusal`.
    pub(super) async fn account_page(
        cx: &Cx,
        admin: &SignedInAdmin,
        id: UserId,
        section: Option<Tab>,
        rows: AccountRows,
        refusal: Option<&str>,
    ) -> Result<Response> {
        let app = Self::of(cx);
        let shown = app.service.view_user(&admin.operator, id).await?;
        let viewer = Viewer::operator(id, admin.operator.clone());
        let emails = app.account.emails(&viewer).await?;
        let apps = app.account.apps(&viewer).await?;
        let recovery = app
            .account
            .recovery_notice(&viewer)
            .await?
            .map(sourceorigin_ui::Recovery::from);
        let stored = app.account.picture(&viewer).await?.is_some();
        let filter = EventSearch {
            user: Some(id),
            ..EventSearch::default()
        };
        let mut recent = app.service.events(&admin.operator, filter).await?;
        recent.events.truncate(RECENT_EVENTS);
        let changeable = !shown.administrator;
        let inline = admin.operator.is_confirmed(super::FORM_TIME);
        let urls = AccountUrls::of(cx, id, shown.user.status, inline)?;
        let sessions: Vec<_> = shown
            .sessions
            .iter()
            .map(|session| SessionRow {
                session,
                revoke: changeable.then(|| Action {
                    href: href!(revoke_session, Account(id), Session(session.id)).resolve(cx),
                    inline,
                }),
            })
            .collect();
        let picture = App::picture(cx, shown.user.picture);
        let account = AccountView {
            detail: &shown,
            picture: picture.as_deref(),
            stored,
            recovery: recovery.as_ref(),
            emails: &emails.iter().map(EmailRow::from).collect::<Vec<_>>(),
            apps: &apps.iter().map(ConnectedAppRow::from).collect::<Vec<_>>(),
            sessions: &sessions,
            recent: &App::event_rows(cx, &recent.events),
        };
        let pages = if changeable {
            Ok(urls.pages())
        } else {
            Err(ADMINISTRATOR_TARGET)
        };
        let rows = &if changeable {
            rows
        } else {
            AccountRows::default()
        };
        let links = urls.links();
        let grantable = shown.user.status == AccountStatus::Active && recovery.is_none();
        let rights = urls.rights(shown.administrator, admin.user_id == id, grantable);
        let page = view! { cx =>
            sourceorigin_ui::user_page(
                account: account,
                links: links,
                pages: pages,
                rights: rights,
                rows: rows,
                refusal: refusal,
            )
        };
        let title = section.map_or(Crumb::Name(shown.user.handle.as_str()), |section| {
            Crumb::Label(section.label())
        });
        Box::pin(App::render(cx, StatusCode::OK, title, page)).await
    }

    /// `recent` recoveries as the recovery pages list them.
    fn recovery_rows(recent: &[Recovery]) -> Vec<RecoveryRow> {
        recent
            .iter()
            .map(|recovery| RecoveryRow {
                started_at: recovery.started_at,
                standing: recovery.standing(),
                passkey: recovery.passkey.as_ref().zip(recovery.completed_at).map(
                    |(passkey, enrolled_at)| RecoveryKey {
                        id: passkey.id,
                        enrolled_at,
                        active: passkey.active,
                    },
                ),
            })
            .collect()
    }

    /// The page of the account `id`.
    pub(super) fn account(cx: &Cx, id: UserId) -> String {
        href!(detail, Account(id)).resolve(cx)
    }

    /// Where auth serves the picture `id`, if any: the dashboard serves none.
    pub(super) fn picture(cx: &Cx, id: Option<PictureId>) -> Option<String> {
        id.map(|id| routes::pictures::url(&Self::of(cx).auth, id))
    }

    /// The accounts that administer Origin Auth, as `admin` reads them.
    pub(super) async fn administrator_ids(cx: &Cx, admin: &SignedInAdmin) -> Result<Vec<UserId>> {
        let administrators = Self::of(cx)
            .service
            .list_administrators(&admin.operator)
            .await?;
        Ok(administrators
            .into_iter()
            .map(|administrator| administrator.user_id)
            .collect())
    }

    /// `users` as a list shows them, those in `administrators` marked.
    pub(super) fn user_rows<'a>(
        cx: &Cx,
        users: &'a [User],
        administrators: &[UserId],
    ) -> Vec<UserRow<'a>> {
        users
            .iter()
            .map(|user| UserRow {
                user,
                administrator: administrators.contains(&user.id),
                href: Self::account(cx, user.id),
                picture: Self::picture(cx, user.picture),
            })
            .collect()
    }
}
