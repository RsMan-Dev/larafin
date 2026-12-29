//! The folder browser of the dashboard: the folders, and the files if asked, that `Environment/DirectoryContents` lists.

use laravel::prelude::*;
use serde::Serialize;

use larafin_accounts::open;
use larafin_json::Json;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Browse {
    pub(crate) path: Option<String>,
    #[serde(default)]
    include_files: bool,
    #[serde(default)]
    include_directories: bool,
}

/// `GET /Environment/DirectoryContents?path=`: the folders (and files, if asked) of any folder, as Jellyfin lists them.
pub async fn contents(Query(q): Query<Browse>, request: Request) -> laravel::Result<Json<Vec<Entry>>> {
    open(&request).await?;
    let dir = q.path.or_abort(400)?;
    // Jellyfin lists nothing for a bare `\\server` share path.
    if dir.starts_with(r"\\") && dir.rfind('\\') == Some(1) {
        return Ok(Json(Vec::new()));
    }
    Ok(Json(laravel::task::spawn_blocking(move || list(&dir, q.include_directories, q.include_files)).await??))
}

/// The folders of `dir` and, if asked, its files, sorted by full path.
pub(crate) fn list(dir: &str, directories: bool, files: bool) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let is_dir = path.is_dir();
        if (is_dir && directories) || (!is_dir && files) {
            entries.push(Entry { name: entry.file_name().to_string_lossy().into_owned(), path: path.to_string_lossy().into_owned(), kind: if is_dir { "Directory" } else { "File" } });
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// A folder or file under `/media` as the folder browser lists it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    pub(crate) name: String,
    pub(crate) path: String,
    #[serde(rename = "Type")]
    pub(crate) kind: &'static str,
}
