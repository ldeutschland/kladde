use super::{
    encrypted_files::FILE_PART_BYTES,
    file_reading::{FileReadError, parts_of},
    plain_parts::{PartKey, PlainPart, decrypted_part},
};

use crate::notebook::vault::Vault;
use tauri::{
    AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry,
    http::{HeaderValue, Method, Request, Response, StatusCode, header},
};

use uuid::Uuid;

pub const SCHEME: &str = "kladde-media";

const HOST: &str = "localhost";
const APP_WEBVIEW: &str = "main";
const TYPE_QUERY: &str = "type=";
const BYTES_UNIT: &str = "bytes=";
const PLAYABLE_TYPES: [&str; 9] = [
    "audio/mpeg",
    "audio/ogg",
    "audio/mp4",
    "audio/x-m4a",
    "audio/aac",
    "audio/wav",
    "audio/x-wav",
    "video/mp4",
    "video/quicktime",
];

struct Media {
    space: Uuid,
    doc: Uuid,
    id: Uuid,
    content_type: &'static str,
}

struct Span {
    start: usize,
    end: usize,
}

pub fn serve(
    context: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    let from_app = context.webview_label() == APP_WEBVIEW;
    let media = requested_media(&request).filter(|_| from_app);

    tauri::async_runtime::spawn(async move {
        let response = match media {
            Some(media) => answer(&app, &media, request.headers().get(header::RANGE)).await,
            None => status(StatusCode::BAD_REQUEST),
        };

        responder.respond(response);
    });
}

fn requested_media(request: &Request<Vec<u8>>) -> Option<Media> {
    let uri = request.uri();
    let addressed =
        uri.scheme_str() == Some(SCHEME) && uri.host() == Some(HOST) && uri.port().is_none();

    if request.method() != Method::GET || !addressed {
        return None;
    }

    let ids = uri.path().strip_prefix('/')?.split('/').map(str::parse);
    let ids: Vec<Uuid> = ids.collect::<Result<_, _>>().ok()?;
    let &[space, doc, id] = ids.as_slice() else {
        return None;
    };

    Some(Media {
        space,
        doc,
        id,
        content_type: playable_type(uri.query()?)?,
    })
}

fn playable_type(query: &str) -> Option<&'static str> {
    let wanted = query.strip_prefix(TYPE_QUERY)?;

    PLAYABLE_TYPES.into_iter().find(|known| *known == wanted)
}

async fn answer(app: &AppHandle, media: &Media, range: Option<&HeaderValue>) -> Response<Vec<u8>> {
    match served(app, media, range).await {
        Ok(response) => response,
        Err(FileReadError::Invalid) => status(StatusCode::NOT_FOUND),
        Err(FileReadError::Unavailable(_)) => status(StatusCode::SERVICE_UNAVAILABLE),
    }
}

async fn served(
    app: &AppHandle,
    media: &Media,
    range: Option<&HeaderValue>,
) -> Result<Response<Vec<u8>>, FileReadError> {
    let vault = app.state::<Vault>();
    let parts = parts_of(app, &vault, media.space, media.doc, media.id)?;
    let last = parts.len().checked_sub(1).ok_or(FileReadError::Invalid)?;
    let tail = media_part(app, &vault, media, parts[last]).await?;
    let size = last * FILE_PART_BYTES + tail.len();

    let Some(span) = requested_span(range, size) else {
        return Ok(not_satisfiable(size));
    };

    let index = (span.start / FILE_PART_BYTES).min(last);
    let bytes = if index == last {
        tail
    } else {
        full_part(app, &vault, media, parts[index]).await?
    };

    let offset = index * FILE_PART_BYTES;
    let end = span
        .end
        .min(offset + bytes.len() - 1)
        .min(span.start + FILE_PART_BYTES - 1);

    Ok(partial(
        media.content_type,
        &bytes[span.start - offset..=end - offset],
        span.start,
        size,
    ))
}

async fn full_part(
    app: &AppHandle,
    vault: &Vault,
    media: &Media,
    id: Uuid,
) -> Result<PlainPart, FileReadError> {
    let bytes = media_part(app, vault, media, id).await?;

    if bytes.len() != FILE_PART_BYTES {
        return Err(FileReadError::Invalid);
    }

    Ok(bytes)
}

async fn media_part(
    app: &AppHandle,
    vault: &Vault,
    media: &Media,
    id: Uuid,
) -> Result<PlainPart, FileReadError> {
    let key = PartKey {
        space: media.space,
        doc: media.doc,
        id,
    };

    decrypted_part(app, vault, key).await
}

fn requested_span(range: Option<&HeaderValue>, size: usize) -> Option<Span> {
    let last = size.checked_sub(1)?;

    let Some(range) = range else {
        return Some(Span {
            start: 0,
            end: last,
        });
    };

    let wanted = range.to_str().ok()?.strip_prefix(BYTES_UNIT)?;
    let span = match wanted.split_once('-')? {
        ("", suffix) => Span {
            start: size.saturating_sub(suffix.parse().ok()?),
            end: last,
        },
        (start, "") => Span {
            start: start.parse().ok()?,
            end: last,
        },
        (start, end) => Span {
            start: start.parse().ok()?,
            end: end.parse::<usize>().ok()?.min(last),
        },
    };

    (span.start <= span.end).then_some(span)
}

fn partial(
    content_type: &'static str,
    body: &[u8],
    start: usize,
    size: usize,
) -> Response<Vec<u8>> {
    let end = start + body.len() - 1;

    Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(body.to_vec())
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

fn not_satisfiable(size: usize) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::RANGE_NOT_SATISFIABLE)
        .header(header::CONTENT_RANGE, format!("bytes */{size}"))
        .body(Vec::new())
        .unwrap_or_else(|_| status(StatusCode::RANGE_NOT_SATISFIABLE))
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());

    *response.status_mut() = code;

    response
}
