//! An account's settings, which an administrator changes on its owner's behalf
//! from the account's page, with the owner's own sections and operations and
//! the reason they give, and its security history and inbox, as the owner sees
//! them, on pages of their own.
//!
//! A section has an address under the account's: its `GET` shows the account's
//! page with the row its query opens, and its `POST` makes the row's change.
//! Reads take a [`Viewer`] and changes a [`Subject`] of the administrator, so the
//! service checks their rights and refuses an administrator's account. Nothing
//! here adds a way in or an address: those are the owner's alone.

use super::{AdminApplication as App, Administered, Refusal, Refused, users::Account};
use crate::{
    Reason,
    account::{Subject, Viewer},
    admin::SignedInAdmin,
    handles::HandlesError,
    security::ApiError,
    web::{
        account::AccountPage,
        settings::{Addresses, ConnectedApps, HeldRows, SignInMethods},
    },
};
use serde::{Deserialize, de::DeserializeOwned};
use sourceorigin_common::{EventId, Handle, MAX_NAME_CHARS, UserId};
use sourceorigin_ui::{
    AccountRows, Audience, Change, Checkbox, ConnectedAppChange, EmailChange, HistoryPage,
    HistoryState, InboxPage, InboxRow, InboxState, ProfileChange, ProfileDialog, ProfileState,
    Recovery, SignInChange, Tab,
};
use topcoat::{
    Result,
    context::Cx,
    router::{
        Body, Method, StatusCode,
        content::Form,
        error::see_other,
        parse_query_params, path_param,
        request::{FromRequest, method, uri},
        response::Response,
        route,
    },
    view::{Child, View, view},
};

/// The form giving an account a new handle.
#[derive(Clone, Deserialize)]
struct NewHandle {
    /// The handle.
    handle: String,
    /// Whether a reserved handle, or one that looks like another, is allowed.
    #[serde(default)]
    allow_reserved: Checkbox,
}

/// The form giving an account a new display name.
#[derive(Clone, Deserialize)]
struct NewDisplayName {
    /// The name.
    display_name: String,
}

/// The query of [`history`]: the entry the page starts after, if not the newest.
#[derive(Default, Deserialize)]
struct HistoryQuery {
    /// The entry the page starts after.
    before: Option<EventId>,
}

/// `/users/{account}/sign-in`: the account's page with a row of its passkeys and
/// linked identities open, to rename or remove a passkey, or unlink a provider.
#[route([GET, POST] "/users/{account}/sign-in")]
pub(super) async fn sign_in(cx: &Cx, body: Body) -> Result<Response> {
    let (admin, user) = App::section(cx).await?;
    let form = App::posted::<Administered<SignInChange>>(cx, body).await?;
    let done = App::account(cx, user);
    let refused = App::submit_reason(cx, form, done, |change, reason| async move {
        let subject = App::subject(user, admin, reason);
        let account = &App::of(cx).account;
        match change {
            SignInChange::Rename { id, friendly_name } => {
                Ok(account.rename_passkey(&subject, id, friendly_name).await?)
            }
            SignInChange::Remove { id } => Ok(account.revoke_passkey(&subject, id).await?),
            SignInChange::Unlink { provider } => {
                Ok(account.unlink_identity(&subject, provider).await?)
            }
            SignInChange::Link { .. } | SignInChange::Enrolled {} => Err(App::owners()),
        }
    })
    .await?;
    let (sign_in, reason) = App::reopened::<SignInMethods>(cx, refused.as_ref());
    let rows = AccountRows {
        sign_in,
        reason: reason.to_owned(),
        ..AccountRows::default()
    };
    let refusal = refused.as_deref();
    Box::pin(App::account_page(
        cx,
        admin,
        user,
        Some(Tab::SignIn),
        rows,
        refusal,
    ))
    .await
}

/// `/users/{account}/profile`: the account's page with the dialog removing its
/// profile picture open, such as one that impersonates someone or offends. Only
/// the owner sets one.
#[route([GET, POST] "/users/{account}/profile")]
pub(super) async fn profile(cx: &Cx, body: Body) -> Result<Response> {
    let (admin, user) = App::section(cx).await?;
    let form = App::posted::<Administered<ProfileChange>>(cx, body).await?;
    let done = App::account(cx, user);
    let refused = App::submit_reason(cx, form, done, |change, reason| async move {
        let subject = App::subject(user, admin, reason);
        match change {
            ProfileChange::Remove => Ok(App::of(cx).account.remove_picture(&subject).await?),
            ProfileChange::Upload
            | ProfileChange::DisplayName { .. }
            | ProfileChange::Handle { .. } => Err(App::owners()),
        }
    })
    .await?;
    let rows = AccountRows {
        profile: match &refused {
            Some(_) => ProfileState {
                open: Some(ProfileDialog::Remove),
                ..ProfileState::default()
            },
            None => parse_query_params(cx).unwrap_or_default(),
        },
        reason: refused
            .as_ref()
            .map_or_default(|refused| refused.reason().to_owned()),
        ..AccountRows::default()
    };
    let refusal = refused.as_deref();
    Box::pin(App::account_page(
        cx,
        admin,
        user,
        Some(Tab::Profile),
        rows,
        refusal,
    ))
    .await
}

/// `/users/{account}/emails`: the account's page with a row of its addresses
/// open, to make a verified one primary, or remove one.
#[route([GET, POST] "/users/{account}/emails")]
pub(super) async fn emails(cx: &Cx, body: Body) -> Result<Response> {
    let (admin, user) = App::section(cx).await?;
    let form = App::posted::<Administered<EmailChange>>(cx, body).await?;
    let done = App::account(cx, user);
    let refused = App::submit_reason(cx, form, done, |change, reason| async move {
        let subject = App::subject(user, admin, reason);
        let account = &App::of(cx).account;
        match change {
            EmailChange::Primary { id } => Ok(account.make_primary_email(&subject, id).await?),
            EmailChange::Remove { id } => Ok(account.remove_email(&subject, id).await?),
            EmailChange::Add { .. } => Err(App::owners()),
        }
    })
    .await?;
    let (emails, reason) = App::reopened::<Addresses>(cx, refused.as_ref());
    let rows = AccountRows {
        emails,
        reason: reason.to_owned(),
        ..AccountRows::default()
    };
    let refusal = refused.as_deref();
    Box::pin(App::account_page(
        cx,
        admin,
        user,
        Some(Tab::Emails),
        rows,
        refusal,
    ))
    .await
}

/// `/users/{account}/apps`: the account's page with one of the apps that keep
/// access to it open, to remove its access.
#[route([GET, POST] "/users/{account}/apps")]
pub(super) async fn apps(cx: &Cx, body: Body) -> Result<Response> {
    let (admin, user) = App::section(cx).await?;
    let form = App::posted::<Administered<ConnectedAppChange>>(cx, body).await?;
    let done = App::account(cx, user);
    let refused = App::submit_reason(cx, form, done, |change, reason| async move {
        let subject = App::subject(user, admin, reason);
        let ConnectedAppChange::Remove { client_id } = change;
        let account = &App::of(cx).account;
        account
            .remove_app(&subject, &client_id)
            .await
            .map_err(Refusal::from)
    })
    .await?;
    let (apps, reason) = App::reopened::<ConnectedApps>(cx, refused.as_ref());
    let rows = AccountRows {
        apps,
        reason: reason.to_owned(),
        ..AccountRows::default()
    };
    let refusal = refused.as_deref();
    Box::pin(App::account_page(
        cx,
        admin,
        user,
        Some(Tab::Apps),
        rows,
        refusal,
    ))
    .await
}

/// `/users/{account}/history`: the account's security history, as its owner
/// sees it, a page at a time. It changes nothing, so it needs no confirmation:
/// reporting an entry is the owner's alone.
#[route(GET "/users/{account}/history")]
pub(super) async fn history(cx: &Cx) -> Result<Response> {
    let user = *path_param::<Account>(cx)?;
    let admin = App::admin(cx).await?;
    let before = parse_query_params::<HistoryQuery>(cx)
        .unwrap_or_default()
        .before;
    let viewer = App::viewer(user, admin);
    let account = &App::of(cx).account;
    let history = account.history(&viewer, before).await?;
    let holdings = account.holdings(&viewer).await?;
    let recovery = account.recovery_notice(&viewer).await?.map(Recovery::from);
    let held = HeldRows::from(&holdings);
    let rows = history.rows();
    let holds = held.holds(recovery.as_ref());
    let links = [App::here(cx), App::account(cx, user)];
    let page = HistoryPage {
        page: &links[0],
        sign_in: &links[1],
        emails: &links[1],
        shown: HistoryState {
            before,
            ..HistoryState::default()
        },
        next: history.next,
        reported: None,
        audience: Audience::Administrator { reason: "" },
    };
    let rows = &rows;
    let tip = page.tip();
    let section = view! { cx => sourceorigin_ui::history(rows: rows, holds: holds, page: page) };
    Box::pin(App::reading(cx, Tab::History, Some(tip), section)).await
}

/// `/users/{account}/notifications`: the account's inbox, as its owner sees
/// it, a page at a time, with each notification's text. Reading it marks nothing
/// read, and it changes nothing, so it needs no confirmation.
#[route(GET "/users/{account}/notifications")]
pub(super) async fn notifications(cx: &Cx) -> Result<Response> {
    let user = *path_param::<Account>(cx)?;
    let admin = App::admin(cx).await?;
    let shown = parse_query_params::<InboxState>(cx).unwrap_or_default();
    let viewer = App::viewer(user, admin);
    let account = &App::of(cx).account;
    let inbox = account.inbox(&viewer, shown.before).await?;
    let rows: Vec<_> = inbox
        .page
        .notifications
        .iter()
        .map(InboxRow::from)
        .collect();
    let here = App::here(cx);
    let page = InboxPage {
        page: &here,
        item: None,
        shown,
        next: inbox.page.next,
        unread: inbox.unread,
        audience: Audience::Administrator { reason: "" },
        preferences: &inbox.preferences,
        alert: None,
    };
    let rows = &rows;
    let section = view! { cx => sourceorigin_ui::inbox(rows: rows, page: page) };
    Box::pin(App::reading(cx, Tab::Notifications, None, section)).await
}

/// `/users/{account}/handle`: gives the account a new handle, such as one that
/// impersonates another account, without the settings' cooldown, and a reserved
/// one only when the form allows it. It leads back to the account's page, which
/// shows the handle.
#[route([GET, POST] "/users/{account}/handle")]
pub(super) async fn handle(
    cx: &Cx,
    form: Option<Form<Administered<NewHandle>>>,
) -> Result<Response> {
    let (admin, user) = App::settings(cx).await?;
    let back = App::account(cx, user);
    let refused = App::submit(cx, form, back.clone(), |input| async move {
        let handle = Handle::parse(&input.change.handle).map_err(HandlesError::from)?;
        let reason = Reason::parse(input.reason)?;
        App::of(cx)
            .service
            .rename_handle(
                &admin.operator,
                user,
                handle,
                reason,
                input.change.allow_reserved.0,
            )
            .await
    })
    .await?;
    let (typed, reason, allow_reserved) = refused.as_ref().map_or(("", "", false), |refused| {
        (
            refused.form.change.handle.as_str(),
            refused.reason(),
            refused.form.change.allow_reserved.0,
        )
    });
    let refused = refused.as_deref();
    let target = App::target(cx).await;
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::ChangeHandle,
            target: target,
            back: back.as_str(),
            refusal: refused,
            reason: reason,
            <label>
                "New handle"
                <input name="handle" required="" maxlength=(sourceorigin_common::handle::MAX_LENGTH.to_string()) autocomplete="off" value=(typed)>
            </label>
            sourceorigin_ui::reserved_handle_choice(checked: allow_reserved)
        )
    };
    App::render(cx, StatusCode::OK, "Change handle", page).await
}

/// `/users/{account}/name`: gives the account a new display name, with the
/// owner's own operation. It leads back to the account's page, which shows the
/// name.
#[route([GET, POST] "/users/{account}/name")]
pub(super) async fn display_name(
    cx: &Cx,
    form: Option<Form<Administered<NewDisplayName>>>,
) -> Result<Response> {
    let (admin, user) = App::settings(cx).await?;
    let back = App::account(cx, user);
    let refused = App::submit_reason(cx, form, back.clone(), |new, reason| async move {
        let subject = App::subject(user, admin, reason);
        App::of(cx)
            .account
            .change_display_name(&subject, new.display_name)
            .await
            .map_err(Refusal::from)
    })
    .await?;
    let (typed, reason) = refused.as_ref().map_or(("", ""), |refused| {
        (refused.form.change.display_name.as_str(), refused.reason())
    });
    let refused = refused.as_deref();
    let target = App::target(cx).await;
    let page = view! { cx =>
        sourceorigin_ui::dashboard_change(
            change: Change::ChangeDisplayName,
            target: target,
            back: back.as_str(),
            refusal: refused,
            reason: reason,
            <label>
                "New display name"
                <input name="display_name" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" value=(typed) autofocus="">
            </label>
        )
    };
    App::render(cx, StatusCode::OK, "Change display name", page).await
}

impl App {
    /// The administrator and the account a change's own page names, once the
    /// dashboard's passkey confirmation is recent enough for the change.
    async fn settings(cx: &Cx) -> Result<(&SignedInAdmin, UserId)> {
        let user = *path_param::<Account>(cx)?;
        let admin = Self::confirmed(cx).await?;
        Ok((admin, user))
    }

    /// The administrator and the account of a section of the account's page. A
    /// `GET` only opens the row its query names, so it asks for no confirmation,
    /// and without a query it goes to the account's page itself; a `POST` makes
    /// the row's change, which needs the dashboard's recent passkey confirmation.
    async fn section(cx: &Cx) -> Result<(&SignedInAdmin, UserId)> {
        let user = *path_param::<Account>(cx)?;
        let admin = Self::admin(cx).await?;
        if method(cx) == Method::POST {
            Self::confirm(cx, admin).await?;
        } else if uri(cx).query().is_none_or(str::is_empty) {
            return Err(see_other(Self::account(cx, user)).into());
        }
        Ok((admin, user))
    }

    /// The form a `POST` sends, or none for a `GET`, whose query only opens a row:
    /// a link never changes anything.
    async fn posted<T: DeserializeOwned + Send>(cx: &Cx, body: Body) -> Result<Option<Form<T>>> {
        if method(cx) == Method::POST {
            Ok(Some(Form::from_request(cx, body).await?))
        } else {
            Ok(None)
        }
    }

    /// The page's own path, which its forms post to and its changes go back to.
    fn here(cx: &Cx) -> String {
        uri(cx).path().to_owned()
    }

    /// The row `P`'s section opens, and the reason its form shows: after a
    /// refusal, the refused change's own row, as posted, so nothing typed is lost;
    /// otherwise the row the page's query opens, if it parses, and no reason yet.
    fn reopened<'a, P: AccountPage>(
        cx: &Cx,
        refused: Option<&'a Refused<Administered<P::Change>>>,
    ) -> (P::Row, &'a str) {
        match refused {
            Some(refused) => (P::reopened(&refused.form.change), refused.reason()),
            None => (parse_query_params(cx).unwrap_or_default(), ""),
        }
    }

    /// `admin` reading `user`'s settings.
    fn viewer(user: UserId, admin: &SignedInAdmin) -> Viewer {
        Viewer::operator(user, admin.operator.clone())
    }

    /// `admin` changing `user`'s settings, for `reason`.
    fn subject(user: UserId, admin: &SignedInAdmin, reason: Reason) -> Subject {
        Subject::operator(user, admin.operator.clone(), reason)
    }

    /// Why a change only the owner makes, such as adding a way in, is refused.
    fn owners() -> Refusal {
        Refusal::Form(ApiError::bad_request(
            "Only the account's owner can make this change.",
        ))
    }

    /// Answers with a page of its own under the account the path names, which
    /// only reads: its security history or its inbox, `tab`, showing `section`,
    /// with the `tip` saying what it shows, if it says.
    async fn reading(cx: &Cx, tab: Tab, tip: Option<&str>, section: impl View) -> Result<Response> {
        let section = Child::new(section);
        let account = App::target(cx).await;
        let page = view! { cx =>
            sourceorigin_ui::account_settings(account: account, title: tab.label(), tip: tip, (section))
        };
        Self::render(cx, StatusCode::OK, tab.label(), page).await
    }
}
