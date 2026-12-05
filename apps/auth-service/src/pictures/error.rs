//! Picture failures and their single mapping to responses.

use super::MAX_UPLOAD_BYTES;
use crate::{deliveries::DeliveryError, security::ApiError};
use sourceorigin_repository::DatabaseError;
use std::time::Duration;
use thiserror::Error;

/// When an upload refused because another holds the
/// [`DecodeTurn`](super::DecodeTurn) may try again.
const BUSY_RETRY: Duration = Duration::from_secs(5);

/// Why a picture could not be set, removed or served.
#[derive(Debug, Error)]
pub(crate) enum PictureError {
    /// The upload is over [`MAX_UPLOAD_BYTES`].
    #[error("the upload is over {MAX_UPLOAD_BYTES} bytes")]
    TooLarge,
    /// The upload is not a PNG, JPEG or GIF.
    #[error("the upload is not a PNG, JPEG or GIF image")]
    Unsupported,
    /// The square to keep names only some of its left edge, top edge and side.
    #[error("the crop names only some of x, y and size")]
    PartialCrop,
    /// The upload declares more pixels, or a longer side, than may be decoded.
    #[error("the image's dimensions are over the limits")]
    Dimensions,
    /// The upload is in a known format, but damaged.
    #[error("the image could not be decoded")]
    Unreadable(#[source] image::ImageError),
    /// Even the lowest quality is over the stored size: almost only noise is.
    #[error("the image does not fit the stored size at any quality")]
    TooDetailed,
    /// Encoding the stored JPEG failed.
    #[error("the picture could not be encoded")]
    Encoding(#[source] image::ImageError),
    /// Another upload holds the [`DecodeTurn`](super::DecodeTurn).
    #[error("another upload holds the decode turn")]
    Busy(#[from] tokio::sync::TryAcquireError),
    /// The decoding task panicked or was cancelled.
    #[error("the decoding task failed")]
    Task(#[from] tokio::task::JoinError),
    /// A provider's picture could not be fetched.
    #[error("the provider's picture could not be fetched")]
    Fetch(#[source] DeliveryError),
    /// The account has no picture to remove.
    #[error("the account has no profile picture")]
    Missing,
    /// Persistence failed.
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl From<PictureError> for ApiError {
    /// Says what to choose instead. Failures of auth's own are internal.
    fn from(error: PictureError) -> Self {
        let size = MAX_UPLOAD_BYTES / (1024 * 1024);
        match error {
            PictureError::TooLarge => {
                Self::bad_request(format!("Choose an image of at most {size} MB."))
            }
            PictureError::Unsupported => Self::bad_request("Choose a PNG, JPEG or GIF image."),
            PictureError::PartialCrop => {
                Self::bad_request("Give the square to keep as all of x, y and size, or none.")
            }
            PictureError::Dimensions => Self::bad_request(
                "This image is too large to process. Choose one under 24 megapixels.",
            ),
            PictureError::Unreadable(_) => {
                Self::bad_request("This image could not be read. It may be damaged.")
            }
            PictureError::TooDetailed => Self::bad_request(
                "This image has too much fine detail to store. Choose another one.",
            ),
            PictureError::Busy(_) => Self::busy(
                "Another picture is being processed. Try again in a moment.",
                BUSY_RETRY,
            ),
            PictureError::Missing => Self::not_found("The account has no profile picture."),
            PictureError::Database(error) => error.into(),
            error
            @ (PictureError::Encoding(_) | PictureError::Fetch(_) | PictureError::Task(_)) => {
                Self::internal(error)
            }
        }
    }
}
