//! `/settings/data`: downloading the account's data, its part in usage
//! statistics, and deleting the account.

use crate::{
    account::{AccountError, Owner},
    deletion::{AccountDeleted, AccountExport, GRACE_PERIOD_DAYS},
    routes::page::{self, settings},
    web::{
        Failure, WebApplication,
        account::{AccountPage, Applied, Reader},
    },
};
use sourceorigin_ui::{DataChange, DataState, Messages, Section, Tab, Title};
use topcoat::{
    Error,
    context::Cx,
    router::{
        Body, StatusCode,
        header::{self, HeaderValue},
        response::{IntoResponse, Response},
    },
    view::{Child, view},
};

/// The data page.
pub(in crate::web) struct AccountData;

impl AccountData {
    /// Its tab.
    const TAB: Tab = Tab::Data;
}

impl AccountPage for AccountData {
    const SECTION: Section = Section::Account;
    const PATH: &'static str = settings::DATA;
    const TITLE: &'static str = Self::TAB.label();
    type Change = DataChange;
    type Row = DataState;

    fn reopened(change: &DataChange) -> DataState {
        DataState {
            deleting: matches!(change, DataChange::Delete { .. }),
        }
    }

    async fn apply(
        web: &WebApplication,
        _: &Cx,
        owner: Owner,
        change: DataChange,
    ) -> Result<Applied<DataState>, AccountError> {
        Ok(match change {
            DataChange::Export => Applied::Download(Box::new(web.account.export(&owner).await?)),
            DataChange::Statistics { included } => {
                web.account.set_usage_statistics(&owner, included.0).await?;
                Applied::Opened(DataState::default())
            }
            DataChange::Delete { handle } => {
                Applied::Deleted(web.account.delete_account(&owner, handle.trim()).await?)
            }
        })
    }

    async fn render(
        web: &WebApplication,
        cx: &Cx,
        reader: &Reader,
        state: DataState,
        (status, messages): (StatusCode, Messages<'_>),
    ) -> Result<Response, Failure> {
        let viewer = reader.viewer();
        let profile = web.account.profile(&viewer).await?;
        let statistics = web.account.usage_statistics(&viewer).await?;
        let (alert, messages) = messages.into_dialog(state.deleting);
        let page = Child::new(view! { cx =>
            sourceorigin_ui::account_data(
                page: settings::DATA,
                handle: profile.handle.as_str(),
                statistics: statistics,
                grace_days: GRACE_PERIOD_DAYS,
                state: state,
                confirmed: reader.is_recent(),
                alert: alert,
            )
        });
        web.settings_page(cx, Self::TAB, reader, (status, messages), &[], page)
            .await
    }
}

impl WebApplication {
    /// Answers with `export` as a JSON file the browser saves, streamed as it
    /// is read. It holds personal data, and like every page's answer, the
    /// security layer marks it `no-store, no-transform`.
    pub(in crate::web) fn download(cx: &Cx, export: AccountExport) -> Result<Response, Failure> {
        let disposition = format!("attachment; filename=\"{}\"", export.file_name());
        let body = Body::new(axum::body::Body::from_stream(export.stream()));
        Ok((
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                ),
                (
                    header::CONTENT_DISPOSITION,
                    HeaderValue::try_from(disposition).map_err(Error::from)?,
                ),
            ],
            body,
        )
            .into_response(cx)?)
    }

    /// Answers the deletion just scheduled: says when the account is purged, and
    /// how to restore it, and deletes the session cookie it ended.
    pub(in crate::web) async fn deleted(
        &self,
        cx: &Cx,
        deleted: &AccountDeleted,
    ) -> Result<Response, Failure> {
        let page = view! { cx =>
            sourceorigin_ui::account_deleted(purge_after: deleted.purge_after, sign_in: page::LOGIN)
        };
        let title = Title::AccountDeleted.as_str();
        let mut response = self.render(cx, StatusCode::OK, title, &[], page).await?;
        deleted.clear_on(&mut response).map_err(Error::from)?;
        Ok(response)
    }
}
