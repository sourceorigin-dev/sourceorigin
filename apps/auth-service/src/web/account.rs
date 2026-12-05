//! The signed-in account's pages, its settings and its developer console alike:
//! the frame they share, and the one way each shows itself and makes its changes.
//!
//! Each is an [`AccountPage`]. Its `GET` finds who acts and renders the page with
//! the rows its query opens. Its `POST` decodes the change its form names and makes
//! it, then answers `303` to the page with a notice, or on to where the change
//! leads, so reloading it posts nothing again. A change that makes a secret renders
//! the page with it at `200` instead, so the secret is in no URL. A change that
//! fails renders the page again, with the change's row still open and why above
//! it, or beside the setting it refused.

use super::{Failure, Reach, WebApplication};
use crate::{
    account::{AccountError, Owner, Viewer},
    clients::OwnedClientError,
    deletion::{AccountDeleted, AccountExport},
    federation::FlowCookie,
    notifications::NotificationError,
    resources::OwnedResourceError,
    routes::{self, page},
    security::{ApiError, BrowserCookie, SessionError},
    web::settings::TABS,
};
use serde::{Deserialize, de::DeserializeOwned};
use sourceorigin_common::ErrorChain;
use sourceorigin_telemetry::HttpTelemetry;
use sourceorigin_ui::{
    AccountNav, Alert, AppLink, Crumb, FieldError, LoginQuery, Messages, Notice, PasskeySignal,
    Query, QueryError, Recovery, Section, Tab, Who,
};
use topcoat::{
    Error,
    context::{Cx, app_context},
    router::{
        Body, Method, RouteHandlerFn, StatusCode,
        content::Form,
        error::{ContentTooLargeError, see_other},
        parse_query_params,
        request::{FromRequest, headers, method, uri},
        response::{IntoResponse, Response},
    },
    view::{Child, view},
};
use url::Url;

/// A page of the signed-in account: its section and path, the change its form
/// posts, its query, what a change does, and how the page renders.
/// [`WebApplication::show`] and [`WebApplication::submit`] serve it.
pub(super) trait AccountPage: 'static {
    /// Its section: its frame, and what it asks a browser that is not signed in.
    const SECTION: Section;
    /// Its route; `{id}` names an app, a resource or a notification.
    const PATH: &'static str;
    /// Its title in the browser when it cannot render, or the browser is not
    /// signed in.
    const TITLE: &'static str;
    /// What its form posts, named by the form's hidden `action` field.
    type Change: DeserializeOwned + Send;
    /// Its query: which of its rows is open, and what only the answer to a change
    /// shows, such as what was typed into a change that failed.
    type Row: Query + DeserializeOwned + Default + Send + Sync;

    /// The row a failed `change` shows open again, with what was typed into it.
    fn reopened(change: &Self::Change) -> Self::Row;

    /// The change the page's form posted, or why it was refused, as
    /// [`WebApplication::change`] says, which reads forms, which post text, unless
    /// the page reads its own, as an upload's.
    fn decode(cx: &Cx, body: Body) -> impl Future<Output = Result<Self::Change, ApiError>> + Send {
        WebApplication::change(cx, body)
    }

    /// Makes `change` as `owner`, on the page `cx` requests, whose path may name
    /// an app or a resource.
    fn apply(
        web: &WebApplication,
        cx: &Cx,
        owner: Owner,
        change: Self::Change,
    ) -> impl Future<Output = Result<Applied<Self::Row>, AccountError>> + Send;

    /// Renders the page for `reader`, with `row` open, at the status and with the
    /// messages of `outcome`.
    fn render(
        web: &WebApplication,
        cx: &Cx,
        reader: &Reader,
        row: Self::Row,
        outcome: (StatusCode, Messages<'_>),
    ) -> impl Future<Output = Result<Response, Failure>> + Send;
}

/// What a page without a form posts: nothing decodes as it, so a post says the page
/// was out of date.
#[derive(Deserialize)]
pub(super) enum NoChange {}

impl NoChange {
    /// Anything at all, since there is no change to make it of.
    pub(super) const fn absurd<T>(&self) -> T {
        match *self {}
    }
}

/// The change of an [`AccountPage`] without a form, written in its `impl`: its
/// `Change` is [`NoChange`], so nothing reopens a row or makes a change.
macro_rules! no_change {
    () => {
        type Change = $crate::web::account::NoChange;

        fn reopened(change: &Self::Change) -> Self::Row {
            change.absurd()
        }

        fn apply(
            _: &$crate::web::WebApplication,
            _: &::topcoat::context::Cx,
            _: $crate::account::Owner,
            change: Self::Change,
        ) -> impl Future<
            Output = Result<
                $crate::web::account::Applied<Self::Row>,
                $crate::account::AccountError,
            >,
        > + Send {
            std::future::ready(change.absurd())
        }
    };
}
pub(super) use no_change;

/// What a change did, which its page answers.
pub(super) enum Applied<R> {
    /// The page says the notice, which a cookie carries, so a link can never claim
    /// a change that was not made.
    Done(Notice),
    /// Another of the account's pages says the notice, such as the apps once one
    /// is deleted.
    Moved {
        /// The page.
        to: String,
        /// What it says.
        notice: Notice,
    },
    /// The page shows the query `R`, such as what a report left to undo.
    Opened(R),
    /// The page renders again with `R`, whose skipped fields hold what only this
    /// answer may show, such as a new client secret: with no redirect, it is in no
    /// URL, history entry or cookie.
    Revealed(R),
    /// The browser saves the account's records, as a file.
    Download(Box<AccountExport>),
    /// The account was scheduled for deletion, which signed the browser out: the
    /// answer says when it is purged, and deletes the session cookie.
    Deleted(AccountDeleted),
    /// The browser goes on to the provider at `to`, with the cookie binding the
    /// flow to it.
    Elsewhere {
        /// Where.
        to: Url,
        /// The cookie binding the flow to the browser.
        cookie: FlowCookie,
    },
}

impl<R: Query> Applied<R> {
    /// Answers the change `owner` made on the page `P`: a `303` to where it leads,
    /// or the page with what it revealed.
    async fn answer<P: AccountPage<Row = R>>(
        self,
        web: &WebApplication,
        cx: &Cx,
        owner: Owner,
    ) -> Result<Response, Failure> {
        let here = uri(cx).path();
        match self {
            Self::Revealed(row) => {
                let outcome = (StatusCode::OK, Messages::default());
                let reader = Reader::new(web, owner).await?;
                web.rendered::<P>(cx, &reader, row, outcome).await
            }
            Self::Done(notice) => WebApplication::notify(cx, here, notice),
            Self::Moved { to, notice } => WebApplication::notify(cx, &to, notice),
            Self::Opened(row) => Ok(see_other(row.on(here)?).into_response(cx)?),
            Self::Download(export) => WebApplication::download(cx, *export),
            Self::Deleted(deleted) => web.deleted(cx, &deleted).await,
            Self::Elsewhere { to, cookie } => {
                let mut response = see_other(to).into_response(cx)?;
                cookie.set_on(&mut response).map_err(Error::from)?;
                Ok(response)
            }
        }
    }
}

/// Whether a session can make the changes that need a recent passkey confirmation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirmation {
    /// It confirmed with a passkey recently enough.
    Recent,
    /// It did not, or the change just posted was refused for want of one.
    Stale,
}

/// The account a page shows, whether its session can make the changes that need
/// a recent passkey confirmation, and the account's recovery that can still be
/// undone, which every page asks about.
pub(super) struct Reader {
    /// Who reads.
    owner: Owner,
    /// Whether their session was confirmed recently enough.
    confirmation: Confirmation,
    /// The account's recovery that can still be undone, if any.
    recovery: Option<Recovery>,
}

impl Reader {
    /// `owner`, as their session is now, with their account's recovery, as
    /// `web` reads it once for the whole page: only a page that renders reads it.
    async fn new(web: &WebApplication, owner: Owner) -> Result<Self, Failure> {
        Ok(Self {
            confirmation: if owner.is_confirmed() {
                Confirmation::Recent
            } else {
                Confirmation::Stale
            },
            recovery: web.recovery(&owner).await?,
            owner,
        })
    }

    /// The owner, for the reads only they may make, such as their apps'.
    pub(super) const fn owner(&self) -> &Owner {
        &self.owner
    }

    /// The owner as the settings' reads take them.
    pub(super) fn viewer(&self) -> Viewer {
        Viewer::from(&self.owner)
    }

    /// Whether the session needs no passkey confirmation now. A form whose change
    /// always needs one asks for one otherwise.
    pub(super) fn is_recent(&self) -> bool {
        self.confirmation == Confirmation::Recent
    }

    /// The account's recovery that can still be undone, if any: no passkey but
    /// its own can be removed meanwhile.
    pub(super) const fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }
}

/// An account page as [`WebApplication::account_page`] frames it. Its views are
/// boxed, as they are large, before any page awaits with them.
pub(super) struct Framed<'a> {
    /// The section it belongs to.
    pub(super) section: Section,
    /// The settings tab it is, if it is one, which the sidebar marks.
    pub(super) tab: Option<Tab>,
    /// The pages it is under, named and linked in the crumb: an app's page is
    /// under the app.
    pub(super) trail: &'a [(Crumb<'a>, &'a str)],
    /// Its title in the browser and its name in the crumb.
    pub(super) title: Crumb<'a>,
    /// What opens it, above its messages, such as an app's header.
    pub(super) head: Child<'a>,
    /// The page.
    pub(super) page: Child<'a>,
}

impl From<AccountError> for Failure {
    /// An app, resource or notification the account does not have is missing. Any other
    /// failure to read the account is internal.
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Client(OwnedClientError::NotFound)
            | AccountError::Resource(OwnedResourceError::NotFound)
            | AccountError::Notification(NotificationError::NotFound) => Self::Missing,
            error @ (AccountError::Passkey(..)
            | AccountError::Identity(..)
            | AccountError::Email(..)
            | AccountError::Session(..)
            | AccountError::Grant(..)
            | AccountError::Handle(..)
            | AccountError::Picture(..)
            | AccountError::History(..)
            | AccountError::Client(..)
            | AccountError::Resource(..)
            | AccountError::Recovery(..)
            | AccountError::Deletion(..)
            | AccountError::Owner(..)
            | AccountError::Operator(..)
            | AccountError::Database(..)) => Self::Internal(Error::from(error)),
        }
    }
}

impl WebApplication {
    /// The account page `P`'s entry in [`WebApplication::pages`].
    pub(super) fn entry<P: AccountPage>() -> (&'static str, RouteHandlerFn, RouteHandlerFn) {
        page!(P::PATH, P::TITLE, Self::show::<P>, Self::submit::<P>)
    }

    /// `GET` of the account page `P`: the page with the rows its query opens and,
    /// once, the notice of the change just made, or sign-in. A query that does not
    /// parse, from an edited or old link, opens nothing.
    async fn show<P: AccountPage>(cx: &Cx) -> Result<Response, Failure> {
        let web = app_context::<Self>(cx);
        let Some(owner) = web.owner(cx).await? else {
            return web
                .signed_out(cx, P::SECTION, P::TITLE, StatusCode::OK)
                .await;
        };
        let notice = BrowserCookie::read_notice(headers(cx));
        let messages = Messages {
            notice,
            alert: None,
        };
        let row = parse_query_params(cx).unwrap_or_default();
        let outcome = (StatusCode::OK, messages);
        let reader = Reader::new(web, owner).await?;
        let mut response = web.rendered::<P>(cx, &reader, row, outcome).await?;
        if notice.is_some() {
            BrowserCookie::Notice
                .clear_on(&mut response)
                .map_err(Error::from)?;
        }
        Ok(response)
    }

    /// `POST` of the account page `P`: makes the change its form names, then
    /// answers as [`Applied`] says, or renders the page again with why it failed.
    /// A form from an older page that does not decode, or one larger than a page
    /// reads, changes nothing.
    async fn submit<P: AccountPage>(cx: &Cx, body: Body) -> Result<Response, Failure> {
        let web = app_context::<Self>(cx);
        let Some(owner) = web.owner(cx).await? else {
            return web
                .signed_out(cx, P::SECTION, P::TITLE, StatusCode::UNAUTHORIZED)
                .await;
        };
        let change = match P::decode(cx, body).await {
            Ok(change) => change,
            Err(refused) => {
                let (status, message) = refused.public();
                let outcome = (status, Messages::alert(Alert::Page(message)));
                let reader = Reader::new(web, owner).await?;
                return web
                    .rendered::<P>(cx, &reader, P::Row::default(), outcome)
                    .await;
            }
        };
        let row = P::reopened(&change);
        let error = match P::apply(web, cx, owner.clone(), change).await {
            Ok(applied) => return applied.answer::<P>(web, cx, owner).await,
            Err(error) => error,
        };
        let stale = matches!(
            error,
            AccountError::Owner(SessionError::StepUpRequired { .. })
        );
        let (status, message, field) = match error {
            AccountError::Client(OwnedClientError::InvalidSetting(invalid)) => (
                StatusCode::BAD_REQUEST,
                invalid.reason().to_string(),
                Some(invalid.field().clone()),
            ),
            error @ (AccountError::Passkey(..)
            | AccountError::Identity(..)
            | AccountError::Email(..)
            | AccountError::Session(..)
            | AccountError::Grant(..)
            | AccountError::Handle(..)
            | AccountError::Picture(..)
            | AccountError::History(..)
            | AccountError::Notification(..)
            | AccountError::Client(..)
            | AccountError::Resource(..)
            | AccountError::Recovery(..)
            | AccountError::Deletion(..)
            | AccountError::Owner(..)
            | AccountError::Operator(..)
            | AccountError::Database(..)) => {
                let error = ApiError::from(error);
                let (status, message) = error.public();
                (status, message.to_owned(), None)
            }
        };
        let mut reader = Reader::new(web, owner).await?;
        if stale {
            reader.confirmation = Confirmation::Stale;
        }
        let alert = match &field {
            Some(field) => Alert::Field(FieldError {
                field,
                message: &message,
            }),
            None => Alert::Page(&message),
        };
        web.rendered::<P>(cx, &reader, row, (status, Messages::alert(alert)))
            .await
    }

    /// Renders the account page `P` for `reader`, with `row` open, at the status
    /// and with the messages of `outcome`. When the account has no app, resource
    /// or notification by the ID its path names, the page says so instead, at `404`;
    /// a developer page links back to the apps, and the crumb leads back from a
    /// settings page.
    async fn rendered<P: AccountPage>(
        &self,
        cx: &Cx,
        reader: &Reader,
        row: P::Row,
        outcome: (StatusCode, Messages<'_>),
    ) -> Result<Response, Failure> {
        match Box::pin(P::render(self, cx, reader, row, outcome)).await {
            Err(Failure::Missing) => {
                let head = match P::SECTION {
                    Section::Developers => Child::new(
                        view! { cx => sourceorigin_ui::back_to_apps(home: page::developers::HOME) },
                    ),
                    Section::Account => Child::default(),
                };
                let framed = Framed {
                    section: P::SECTION,
                    tab: None,
                    trail: &[],
                    title: P::TITLE.into(),
                    head,
                    page: Child::default(),
                };
                let missing = Messages::alert(Alert::Page(sourceorigin_ui::MISSING));
                self.account_page(cx, reader, (StatusCode::NOT_FOUND, missing), &[], framed)
                    .await
            }
            rendered => rendered,
        }
    }

    /// The change a page's form posted, as `T`, or why it was not read: it is
    /// larger than a page reads (`413`), or it does not decode, as a form from an
    /// older page does (`400`). Why is logged at debug level, as the client caused
    /// it.
    pub(super) async fn change<T: DeserializeOwned + Send>(
        cx: &Cx,
        body: Body,
    ) -> Result<T, ApiError> {
        match Form::from_request(cx, body).await {
            Ok(Form(change)) => Ok(change),
            Err(error) => {
                tracing::debug!(error = %ErrorChain(&*error), "page form rejected");
                Err(Self::unread(&error))
            }
        }
    }

    /// Why a page's form that failed to read with `error` was refused: too large,
    /// or out of date.
    pub(super) fn unread(error: &Error) -> ApiError {
        if error.is::<ContentTooLargeError>() {
            ApiError::too_large(sourceorigin_ui::TOO_LARGE)
        } else {
            ApiError::bad_request(sourceorigin_ui::OUT_OF_DATE)
        }
    }

    /// The owner of the request's browser session, if it has one.
    pub(super) async fn owner(&self, cx: &Cx) -> Result<Option<Owner>, Failure> {
        Ok(self.account.owner(Self::context(cx)?, headers(cx)).await?)
    }

    /// Sends the browser to the page `to`, which says `notice` once. A cookie
    /// carries it, so a link can never claim a change that was not made.
    pub(super) fn notify(cx: &Cx, to: &str, notice: Notice) -> Result<Response, Failure> {
        let mut response = see_other(to).into_response(cx)?;
        BrowserCookie::set_notice_on(&mut response, notice).map_err(Error::from)?;
        Ok(response)
    }

    /// Answers with the account page `framed`, at the status and with the messages
    /// of `outcome`, in the account's shell: the sidebar of its sections, then
    /// what the account's recovery that can still be undone asks, if any. The top
    /// bar's bell counts the unread notifications. Its forms may redirect to
    /// `targets`.
    pub(super) async fn account_page(
        &self,
        cx: &Cx,
        reader: &Reader,
        (status, messages): (StatusCode, Messages<'_>),
        targets: &[Url],
        framed: Framed<'_>,
    ) -> Result<Response, Failure> {
        let Framed {
            section,
            tab,
            trail,
            title,
            head,
            page,
        } = framed;
        let viewer = reader.viewer();
        let profile = match self.account.profile(&viewer).await {
            Ok(profile) => profile,
            Err(AccountError::Owner(SessionError::Missing)) => {
                return self
                    .signed_out(cx, section, title.as_str(), StatusCode::UNAUTHORIZED)
                    .await;
            }
            Err(error) => return Err(error.into()),
        };
        let administrator = self.account.is_administrator(&viewer).await?;
        let accepted = self.account.accepted_passkeys(reader.owner()).await?;
        let unread = self.account.unread_notifications(&viewer).await?;
        let clients = self.account.clients(reader.owner()).await?;
        let apps: Vec<_> = clients.iter().map(AppLink::from).collect();
        let session = reader.owner().session_id();
        let confirmed = reader.owner().was_passkey_confirmed();
        let section_home = match section {
            Section::Account => page::settings::HOME,
            Section::Developers => page::developers::HOME,
        };
        let here = if method(cx) == Method::POST {
            section_home
        } else {
            uri(cx)
                .path_and_query()
                .map_or(page::settings::HOME, |path| path.as_str())
        };
        let picture = profile.picture.map(routes::pictures::of);
        let who = Who {
            name: &profile.display_name,
            handle: profile.handle.as_str(),
            picture: picture.as_deref(),
            administrator,
        };
        let dashboard = self
            .dashboard
            .as_ref()
            .filter(|_| administrator)
            .map(|sign_in| sign_in.dashboard().serialized());
        let nav = AccountNav {
            section,
            tabs: &TABS,
            current: tab,
            developers: page::developers::HOME,
            register: page::developers::NEW,
            apps: &apps,
            dashboard: dashboard.as_deref(),
            unread,
        };
        let page = view! { cx =>
            sourceorigin_ui::account(
                nav: nav,
                who: who,
                signal: PasskeySignal {
                    user: reader.owner().user(),
                    credentials: &accepted,
                },
                trail: trail,
                title: title,
                home: page::settings::HOME,
                sign_out: page::LOGOUT,
                preferences: BrowserCookie::read_preferences(headers(cx)),
                preferences_action: page::PREFERENCES,
                here: here,
                policies: self.policies.links(),
                reference: HttpTelemetry::trace_id(status),
                recovery: view! {
                    if let Some(recovery) = reader.recovery() {
                        sourceorigin_ui::recovery_banner(
                            recovery: recovery,
                            session: session,
                            confirmed: confirmed,
                            undo: page::RECOVER_UNDO,
                        )
                    }
                },
                head: head,
                messages: messages,
                (page)
            )
        };
        Ok(self
            .render_document(cx, status, title.as_str(), targets, Reach::Private, page)
            .await?)
    }

    /// Answers with the page titled `title` of `section` for a browser that is not
    /// signed in, at `status`: a link to sign in, which comes back to the page as
    /// requested.
    async fn signed_out(
        &self,
        cx: &Cx,
        section: Section,
        title: &str,
        status: StatusCode,
    ) -> Result<Response, Failure> {
        let here = uri(cx)
            .path_and_query()
            .map_or(page::settings::HOME, |path| path.as_str());
        let sign_in = Self::sign_in_returning_to(here.to_owned())?;
        let page = view! { cx => sourceorigin_ui::signed_out(section: section, sign_in: &sign_in) };
        Ok(self.render(cx, status, title, &[], page).await?)
    }

    /// The sign-in page's link that comes back to `here`, a path on auth, once
    /// the browser is signed in.
    pub(in crate::web) fn sign_in_returning_to(here: String) -> Result<String, QueryError> {
        LoginQuery {
            return_to: Some(here),
            ..LoginQuery::default()
        }
        .on(page::LOGIN)
    }
}
