//! Profile pictures: setting one, which only the owner may do, and viewing and
//! removing one, which administrators share; and serving each at its URL, which
//! the `picture` claim carries.
//!
//! A picture's URL names its [`PictureId`], new on every upload, so the image at a
//! URL never changes: browsers keep it for a year without asking again. The path
//! has no file extension, so the edge, which caches static files by extension,
//! keeps no copy of its own, and a removed picture stops being served at once to
//! everyone but the browsers that already hold it.

/// Turning an upload into the stored JPEG.
mod encoding;
/// Picture failures and their response mapping.
mod error;
#[cfg(test)]
mod tests;

pub(crate) use encoding::{Crop, CropFields, DecodeTurn, MAX_UPLOAD_BYTES, SIDE};
pub(crate) use error::PictureError;

use crate::{
    account::{AccountError, AccountService, Owner, Subject, Viewer},
    deliveries::OutboundClient,
    federation::ProviderPicture,
    routes,
    security::{ApiError, CacheClass, Cached},
};
use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use encoding::Jpeg;
use serde::Serialize;
use sourceorigin_common::{
    PictureId, UserId,
    events::{DomainEvent, EventContext, ProfileEvent},
};
use sourceorigin_database::{Database, DatabaseError, DatabaseTransaction, StoredPicture};

/// The account's picture, as the CLI shows it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct PictureView {
    /// Its ID.
    pub(crate) id: PictureId,
    /// Its path on auth's origin; the `picture` claim is its absolute URL.
    pub(crate) url: String,
    /// When it was uploaded.
    pub(crate) created_at: DateTime<Utc>,
}

impl From<StoredPicture> for PictureView {
    /// The picture, at its path.
    fn from(picture: StoredPicture) -> Self {
        Self {
            id: picture.id,
            url: routes::pictures::of(picture.id),
            created_at: picture.created_at,
        }
    }
}

impl AccountService {
    /// Makes `upload`, read in `turn`, the owner's picture, replacing any other,
    /// once encoded, keeping its `crop`, or its centred square. The encoding runs
    /// before the transaction, which holds no lock meanwhile. A picture grants
    /// nothing, so the session is enough.
    pub(crate) async fn set_picture(
        &self,
        owner: &Owner,
        (turn, upload): (DecodeTurn, Vec<u8>),
        crop: Option<Crop>,
    ) -> Result<PictureView, AccountError> {
        let jpeg = Jpeg::encode(turn, upload, crop).await?;
        let mut tx = self.database.begin().await?;
        owner.lock(&mut tx).await?;
        let picture = Self::store_picture(&mut tx, &owner.context(), owner.user(), &jpeg).await?;
        tx.commit().await?;
        Ok(picture.into())
    }

    /// Imports the picture at `url`, one a provider reported, as the picture of
    /// the account `user`, which `context` names, unless it has one already: the
    /// first picture of an account a social signup created. The image is fetched
    /// with `client`, which reaches only public addresses and follows no
    /// redirect, before the transaction, and only once it holds the
    /// [`DecodeTurn`]: while another upload holds it, it fails with
    /// [`PictureError::Busy`] and fetches nothing.
    pub(crate) async fn import_picture(
        &self,
        client: &OutboundClient,
        user: UserId,
        context: &EventContext,
        url: &ProviderPicture,
    ) -> Result<(), AccountError> {
        let turn = DecodeTurn::take()?;
        let upload = client
            .get(
                url.as_str(),
                sourceorigin_common::PICTURE_TYPES,
                MAX_UPLOAD_BYTES + 1,
            )
            .await
            .map_err(PictureError::Fetch)?;
        let jpeg = Jpeg::encode(turn, upload, None).await?;
        let mut tx = self.database.begin().await?;
        if tx
            .users()
            .find_active_by_id_for_update(user)
            .await?
            .is_none()
            || tx.pictures().find(user).await?.is_some()
        {
            return Ok(());
        }
        Self::store_picture(&mut tx, context, user, &jpeg).await?;
        Ok(tx.commit().await?)
    }

    /// Makes `jpeg` the picture of `user`, whom `tx` locked, under a new ID, and
    /// records the change as `context`'s: the step setting and importing a
    /// picture share.
    async fn store_picture(
        tx: &mut DatabaseTransaction<'_>,
        context: &EventContext,
        user: UserId,
        jpeg: &Jpeg,
    ) -> Result<StoredPicture, DatabaseError> {
        let id = PictureId::new();
        let picture = tx.pictures().set(user, id, jpeg.as_bytes()).await?;
        let changed = DomainEvent::Profile(ProfileEvent::PictureChanged { picture_id: id });
        tx.record(context, Some(user), changed).await?;
        Ok(picture)
    }

    /// The account's picture, if it has one.
    pub(crate) async fn picture(
        &self,
        viewer: &Viewer,
    ) -> Result<Option<PictureView>, AccountError> {
        viewer.authorize(&self.database).await?;
        let picture = self.database.pictures().find(viewer.user()).await?;
        Ok(picture.map(PictureView::from))
    }

    /// Removes the account's picture: the owner's, or an administrator's
    /// moderation, with their reason.
    pub(crate) async fn remove_picture(&self, subject: &Subject) -> Result<(), AccountError> {
        let mut tx = self.database.begin().await?;
        subject.lock(&mut tx).await?;
        if !tx.pictures().remove(subject.user()).await? {
            return Err(PictureError::Missing.into());
        }
        tx.record(
            &subject.context(),
            Some(subject.user()),
            DomainEvent::Profile(ProfileEvent::PictureRemoved {}),
        )
        .await?;
        subject.commit(tx).await
    }
}

/// Serves pictures at their URLs. Setting, viewing and removing the account's
/// picture are settings, which [`AccountService`] serves.
#[derive(Clone)]
pub(crate) struct PictureApplication {
    /// Accounts and their pictures.
    database: Database,
}

impl PictureApplication {
    /// Serves the pictures in `database`.
    pub(crate) const fn new(database: Database) -> Self {
        Self { database }
    }

    /// Returns the picture route, with this application as state.
    pub(crate) fn routes(self) -> Router {
        Router::new()
            .route(routes::pictures::IMAGE, get(Self::serve))
            .with_state(self)
    }

    /// The picture the path names, as a JPEG any origin may load and any cache keep
    /// for good, or `404` once it is no longer its active account's picture. An ID
    /// that does not parse names none.
    async fn serve(State(app): State<Self>, Path(id): Path<String>) -> Result<Response, ApiError> {
        let missing = || ApiError::not_found("There is no such picture.");
        #[cfg_attr(
            dylint_lib = "standard_lints",
            expect(
                map_err_ignore,
                reason = "A path that is no picture ID is answered as a missing picture, as an unknown ID is"
            )
        )]
        let id: PictureId = id.parse().map_err(|_| missing())?;
        let image = app
            .database
            .pictures()
            .image(id)
            .await?
            .ok_or_else(missing)?;
        let jpeg = [(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"))];
        Ok(Cached(CacheClass::Immutable, (jpeg, image)).into_response())
    }
}
