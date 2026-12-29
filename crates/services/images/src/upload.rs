use base64::Engine;

use larafin_db::Image;

use crate::stored::store_bytes;

/// Decodes a base64 picture, as jellyfin-web sends it, onto `local`; returns its image entry.
pub async fn store(body: &[u8], kind: &str, name: &str) -> laravel::Result<Image> {
    let text: Vec<u8> = body.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| laravel::abort(400))?;
    store_bytes(bytes, kind, name).await
}
