//! The media disk's folders as clients name them: Jellyfin's own root, and the paths of a library turned both ways.

use laravel::prelude::*;

/// The media disk as clients see it: Jellyfin's own folder for it, so paths read the same after a move.
fn root() -> String {
    larafin_db::name_id::media_root()
}

/// `{root}/a/b` as `a/b`; anything outside the media disk is refused.
pub fn relative(path: &str) -> laravel::Result<String> {
    let path = path.trim_end_matches('/');
    let root = root();
    let rest = if path == root { "" } else { path.strip_prefix(&root).and_then(|p| p.strip_prefix('/')).or_abort(400)? };
    if rest.split('/').any(|s| s == "..") {
        return Err(laravel::abort(400));
    }
    Ok(rest.to_owned())
}

pub fn shown(path: &str) -> String {
    if path.is_empty() { root() } else { format!("{}/{path}", root()) }
}
