//! The settings page's picture upload while another holds the decode turn, through
//! the whole service, and importing a provider's picture into an account.

use super::{DecodeTurn, PictureError};
use crate::{
    account::{AccountError, AccountService},
    deliveries::OutboundClient,
    federation::ProviderPicture,
    routes::page::settings,
    security::RequestContext,
    tests::{Browser, MAX_RESPONSE_BYTES, OWN_PAGE, Replicas, TlsListener},
};
use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{Request, StatusCode, header},
    routing::get,
};
use sourceorigin_common::events::Actor;
use tower::ServiceExt;

/// While one upload holds the decode turn, the settings page's upload is refused
/// before any of its body is read, with a message to try again.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_upload_without_the_turn_is_refused_unread() {
    let replicas = Replicas::new().await;
    let owner = Browser::new_account(&Replicas::database().await).await;
    let _held = DecodeTurn::take().expect("a free turn");
    let mut page = Request::post(settings::PROFILE)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=unread");
    for (name, value) in OWN_PAGE {
        page = page.header(*name, *value);
    }
    page.headers_mut().expect("headers").extend(owner.headers());
    let unread = Body::from_stream(tokio_stream::iter(std::iter::from_fn(
        || -> Option<Result<Bytes, std::io::Error>> { panic!("the upload's body was read") },
    )));
    let request = page.body(unread).expect("request");
    let response = replicas.a.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = to_bytes(response.into_body(), MAX_RESPONSE_BYTES)
        .await
        .expect("body");
    let body = String::from_utf8(body.to_vec()).expect("UTF-8");
    assert!(
        body.contains("Another picture is being processed. Try again in a moment."),
        "{body}"
    );
}

/// A signup's provider picture becomes the account's first picture; a second
/// import leaves a picture the account already has; a picture that is not there
/// fails, changing nothing. While another upload holds the decode turn, an import
/// fails at once, fetching nothing, so the signup goes without its picture.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_provider_picture_is_imported_once() {
    let database = Replicas::database().await;
    let user = Browser::new_account(&database).await.user_id;
    let png = |side| {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(side, side)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("PNG");
        png.into_inner()
    };
    let (first, second) = (png(40), png(80));
    let provider = Router::new()
        .route("/first", get(move || std::future::ready(first.clone())))
        .route("/second", get(move || std::future::ready(second.clone())));
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind provider");
    let origin = format!(
        "https://localhost:{}",
        tcp.local_addr().expect("address").port()
    );
    let client = OutboundClient::local(TlsListener::serve(tcp, provider));
    let account = AccountService::new(database.clone());
    let context = RequestContext::TEST.actor(Actor::User {
        user_id: user,
        session_id: None,
    });
    let import = async |path: &str| {
        let url = ProviderPicture::local(&format!("{origin}{path}"));
        account.import_picture(&client, user, &context, &url).await
    };
    let current = async || database.pictures().find(user).await.expect("read");

    import("/first").await.expect("imported");
    let imported = current().await.expect("a picture");
    import("/second").await.expect("kept");
    assert_eq!(current().await, Some(imported), "an existing picture stays");

    database.pictures().remove(user).await.expect("remove");
    assert!(matches!(
        import("/missing").await,
        Err(AccountError::Picture(PictureError::Fetch(_)))
    ));
    assert_eq!(current().await, None);

    let held = DecodeTurn::take().expect("a free turn");
    assert!(matches!(
        import("/missing").await,
        Err(AccountError::Picture(PictureError::Busy(_)))
    ));
    drop(held);
    assert_eq!(current().await, None);
}
