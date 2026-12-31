use crate::{auth, error, state::AppState};
use axum::extract::State;
use axum::http::{header, Uri};
use axum::Json;
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Embed)]
#[folder = "web/dist/"]
struct Assets;
pub(super) async fn static_handler(State(state): State<Arc<AppState>>, uri: Uri) -> axum::response::Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("admin/v1/") || path.starts_with("user/v1/") {
        return axum::response::Response::builder()
            .status(404)
            .body(axum::body::Body::empty())
            .unwrap();
    }
    serve_embedded_file(&state, path)
}

fn html_no_cache(html: String) -> axum::response::Response {
    axum::response::Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        // Prevent caching of HTML so the browser always loads the latest SPA
        .header(header::CACHE_CONTROL, "no-cache, no-store, must-revalidate")
        .body(axum::body::Body::from(html))
        .unwrap()
}

/// Inject configured branding (favicon + site title) into index.html at serve time so
/// the browser tab shows the right icon/title on first paint — no flash of the default.
fn apply_branding_html(state: &AppState, html: &str) -> String {
    let data_dir = std::path::Path::new(&state.runtime.config.database.path)
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let branding_dir = data_dir.join("branding");
    let mut out = html.to_string();

    // Favicon: point the tag at the branding endpoint if a custom favicon exists.
    let favicon_exists = branding_dir.join("favicon.png").is_file();
    if favicon_exists {
        out = out.replace("href=\"/favicon.png\"", "href=\"/branding/favicon\"");
    }

    // Site title: replace the static <title> with the configured one (HTML-escaped).
    if let Ok(bytes) = std::fs::read(branding_dir.join("theme.json")) {
        if let Ok(theme) = serde_json::from_slice::<BrandingTheme>(&bytes) {
            if let Some(title) = theme.site_title {
                let title = title.trim();
                if !title.is_empty() {
                    let esc = title
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    out = out.replace(
                        "<title>TokReef</title>",
                        &format!("<title>{}</title>", esc),
                    );
                }
            }
        }
    }

    out
}

fn serve_embedded_file(state: &AppState, path: &str) -> axum::response::Response {
    match Assets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream().to_string();
            if mime.starts_with("text/html") {
                let html = apply_branding_html(state, &String::from_utf8_lossy(&content.data));
                return html_no_cache(html);
            }
            axum::response::Response::builder()
                .header(header::CONTENT_TYPE, mime)
                .body(axum::body::Body::from(content.data.to_vec()))
                .unwrap()
        }
        None => {
            // SPA fallback: serve index.html for any unknown path
            match Assets::get("index.html") {
                Some(content) => {
                    let html = apply_branding_html(state, &String::from_utf8_lossy(&content.data));
                    html_no_cache(html)
                }
                None => axum::response::Response::builder()
                    .status(axum::http::StatusCode::NOT_FOUND)
                    .body(axum::body::Body::from("Not Found"))
                    .unwrap(),
            }
        }
    }
}
// ─── Branding Logo ───

pub(super) async fn branding_logo_handler(State(state): State<Arc<AppState>>) -> axum::response::Response {
    use axum::response::IntoResponse;
    let path = image_path(&state, "logo.png");
    if !path.is_symlink() {
        if let Ok(bytes) = std::fs::read(path) {
            if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return ([(header::CONTENT_TYPE, "image/png")], bytes).into_response();
            }
        }
    }
    axum::http::StatusCode::NOT_FOUND.into_response()
}
pub(super) async fn upload_branding_logo_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
    multipart: axum::extract::Multipart,
) -> Result<Json<serde_json::Value>, error::AppError> {
    save_image(&state, "logo.png", multipart).await
}
pub(super) async fn delete_branding_logo_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
) -> Result<Json<serde_json::Value>, error::AppError> {
    match std::fs::remove_file(image_path(&state, "logo.png")) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(error::AppError::Internal("Image removal failed".into())),
    }
    Ok(Json(serde_json::json!({"ok":true})))
}

// ─── Branding Theme ───

#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct BrandingTheme {
    #[serde(rename = "colorPrimary", skip_serializing_if = "Option::is_none", default)]
    color_primary: Option<String>,
    #[serde(rename = "siteTitle", skip_serializing_if = "Option::is_none", default)]
    site_title: Option<String>,
}

fn branding_theme_path(state: &AppState) -> std::path::PathBuf {
    let data_dir = std::path::Path::new(&state.runtime.config.database.path)
        .parent()
        .unwrap_or(std::path::Path::new("."));
    data_dir.join("branding").join("theme.json")
}

pub(super) async fn branding_theme_handler(State(state): State<Arc<AppState>>) -> axum::response::Response {
    let path = branding_theme_path(&state);
    if let Ok(bytes) = std::fs::read(&path) {
        return axum::response::Response::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(axum::body::Body::from(bytes))
            .unwrap();
    }

    axum::response::Response::builder()
        .status(axum::http::StatusCode::NOT_FOUND)
        .body(axum::body::Body::from("No custom theme"))
        .unwrap()
}

pub(super) async fn set_branding_theme_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
    Json(patch): Json<BrandingTheme>,
) -> Result<Json<serde_json::Value>, error::AppError> {
    // Validate hex color if provided: #RGB or #RRGGBB
    if let Some(c) = patch.color_primary.as_deref() {
        let c = c.trim();
        let valid = c.starts_with('#')
            && (c.len() == 4 || c.len() == 7)
            && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
        if !valid {
            return Err(error::AppError::BadRequest(format!("Invalid color: {}", c)));
        }
    }

    let path = branding_theme_path(&state);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| error::AppError::Internal(format!("Failed to create branding dir: {}", e)))?;
    }

    // Merge patch into the existing config so setting one field doesn't clear the other.
    let mut theme: BrandingTheme = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let Some(c) = patch.color_primary {
        theme.color_primary = Some(c.trim().to_string());
    }
    if let Some(t) = patch.site_title {
        let t = t.trim().to_string();
        theme.site_title = if t.is_empty() { None } else { Some(t) };
    }

    let json = serde_json::to_vec_pretty(&theme)
        .map_err(|e| error::AppError::Internal(format!("Failed to serialize theme: {}", e)))?;
    crate::infrastructure::settings::atomic_write(&path, &json)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub(super) async fn delete_branding_theme_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
) -> Result<Json<serde_json::Value>, error::AppError> {
    let path = branding_theme_path(&state);
    let _ = std::fs::remove_file(&path);
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ─── Branding Favicon ───

pub(super) async fn branding_favicon_handler(State(state): State<Arc<AppState>>) -> axum::response::Response {
    use axum::response::IntoResponse;
    let path = image_path(&state, "favicon.png");
    if !path.is_symlink() {
        if let Ok(bytes) = std::fs::read(path) {
            if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return ([(header::CONTENT_TYPE, "image/png")], bytes).into_response();
            }
        }
    }
    axum::http::StatusCode::NOT_FOUND.into_response()
}
pub(super) async fn upload_branding_favicon_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
    multipart: axum::extract::Multipart,
) -> Result<Json<serde_json::Value>, error::AppError> {
    save_image(&state, "favicon.png", multipart).await
}
pub(super) async fn delete_branding_favicon_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
) -> Result<Json<serde_json::Value>, error::AppError> {
    match std::fs::remove_file(image_path(&state, "favicon.png")) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(error::AppError::Internal("Image removal failed".into())),
    }
    Ok(Json(serde_json::json!({"ok":true})))
}

fn image_path(state: &AppState, name: &str) -> std::path::PathBuf {
    branding_theme_path(state).with_file_name(name)
}
fn normalized_png(bytes: &[u8], extension: &str) -> Result<Vec<u8>, error::AppError> {
    use image::{ImageFormat, ImageReader, Limits};
    use std::io::Cursor;
    let invalid =
        || error::AppError::BadRequest("Expected PNG, JPEG or WebP up to 1 MiB and 2048 x 2048".into());
    if bytes.len() > 1024 * 1024 {
        return Err(invalid());
    }
    let format = image::guess_format(bytes).map_err(|_| invalid())?;
    if !matches!(
        (format, extension),
        (ImageFormat::Png, "png") | (ImageFormat::Jpeg, "jpg" | "jpeg") | (ImageFormat::WebP, "webp")
    ) {
        return Err(invalid());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(48 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| invalid())?;
    let mut output = Cursor::new(Vec::new());
    img.write_to(&mut output, ImageFormat::Png)
        .map_err(|_| invalid())?;
    Ok(output.into_inner())
}
async fn save_image(
    state: &AppState,
    name: &str,
    mut multipart: axum::extract::Multipart,
) -> Result<Json<serde_json::Value>, error::AppError> {
    let _permit = state
        .runtime
        .limits
        .images
        .try_acquire()
        .map_err(|_| error::AppError::PolicyUnavailable)?;
    let invalid = || error::AppError::BadRequest("Expected one image".into());
    let field = multipart
        .next_field()
        .await
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    if field.name() != Some("file") {
        return Err(invalid());
    }
    let ext = std::path::Path::new(field.file_name().unwrap_or_default())
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let bytes = field.bytes().await.map_err(|_| invalid())?;
    if multipart.next_field().await.map_err(|_| invalid())?.is_some() {
        return Err(invalid());
    }
    let data = tokio::task::spawn_blocking(move || normalized_png(&bytes, &ext))
        .await
        .map_err(|_| error::AppError::Internal("Image decoding failed".into()))??;
    let path = image_path(state, name);
    std::fs::create_dir_all(path.parent().unwrap())
        .map_err(|_| error::AppError::Internal("Image directory unavailable".into()))?;
    crate::infrastructure::settings::atomic_write(&path, &data)?;
    Ok(Json(serde_json::json!({"ok":true})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images_are_decoded_with_limits_and_matched_to_their_type() {
        for size in [1, 2049] {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(size, 1)
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            assert_eq!(normalized_png(out.get_ref(), "png").is_ok(), size == 1);
            assert!(normalized_png(out.get_ref(), "jpg").is_err())
        }
        assert!(normalized_png(&[0; 12], "png").is_err());
    }
}
