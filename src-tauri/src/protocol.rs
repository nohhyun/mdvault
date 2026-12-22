//! Serves images in notes at `vault://localhost/<vault>/<path>`. Read-only, images only.

use crate::state::AppState;
use mdvault_storage::{FileKind, RelPath};
use tauri::http::{Response, StatusCode};

fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

fn mime(path: &RelPath) -> &'static str {
    match path
        .extension()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        _ => "image/bmp",
    }
}

fn load(state: &AppState, url_path: &str) -> Option<(&'static str, Vec<u8>)> {
    let (id, path) = url_path.trim_start_matches('/').split_once('/')?;
    // Decoding comes first, so `%2e%2e` is refused like `..`.
    let path = RelPath::new(decode(path)?).ok()?;
    if FileKind::of(&path) != FileKind::Image {
        return None;
    }
    let bytes = state.get(id.parse().ok()?)?.vault.read_file(&path).ok()?;
    Some((mime(&path), bytes))
}

pub fn respond(state: &AppState, url_path: &str) -> Response<Vec<u8>> {
    let (status, mime, body) = match load(state, url_path) {
        Some((mime, body)) => (StatusCode::OK, mime, body),
        None => (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    };
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-cache")
        // Lets the app's own page draw an image again for an export.
        .header("Access-Control-Allow-Origin", "tauri://localhost")
        // For an SVG opened on its own. Inside <img> it can't run scripts anyway.
        .header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; sandbox",
        )
        .body(body)
        .expect("fixed headers are valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_paths() {
        assert_eq!(decode("a%20b/%EC%97%AC.png").as_deref(), Some("a b/여.png"));
        assert_eq!(decode("a%2"), None);
        assert!(RelPath::new(decode("%2e%2e/x.png").unwrap()).is_err());
    }
}
