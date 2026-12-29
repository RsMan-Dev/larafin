//! The `Environment` routes the dashboard calls for its path fields: the drives, the default folder, the parent of a path, and whether a path exists.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;
use serde::Serialize;

use larafin_accounts::open;
use larafin_json::Json;
use larafin_openapi::UseApi;

use crate::browser::{Browse, Entry};

/// `GET /Environment/Drives`: the mounted file systems .NET's `DriveInfo` lists on Linux, as Jellyfin's `GetDrives`.
pub async fn drives(request: Request) -> laravel::Result<Json<Vec<Entry>>> {
    open(&request).await?;
    Ok(Json(laravel::task::spawn_blocking(mounts).await??))
}

/// The mount points of `/proc/self/mounts`, minus pseudo, optical and RAM file systems, each once.
pub(crate) fn mounts() -> std::io::Result<Vec<Entry>> {
    const SKIPPED: &[&str] = &["proc", "sysfs", "tmpfs", "devtmpfs", "devpts", "overlay", "squashfs", "securityfs", "debugfs", "tracefs", "pstore", "bpf", "mqueue", "hugetlbfs", "autofs", "fusectl", "configfs", "nsfs", "binfmt_misc", "ramfs", "efivarfs", "iso9660", "udf"];
    let mut entries: Vec<Entry> = Vec::new();
    for line in std::fs::read_to_string("/proc/self/mounts")?.lines() {
        let mut fields = line.split_whitespace();
        let (Some(_), Some(point), Some(kind)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let point = unescape(point);
        if SKIPPED.contains(&kind) || kind.starts_with("cgroup") || entries.iter().any(|e| e.path == point) || !std::path::Path::new(&point).exists() {
            continue;
        }
        entries.push(Entry { name: point.clone(), path: point, kind: "Directory" });
    }
    Ok(entries)
}

/// The octal escapes `/proc/self/mounts` writes for spaces, tabs, newlines and backslashes.
pub(crate) fn unescape(field: &str) -> String {
    let mut out = String::new();
    let mut rest = field;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        match rest.get(at + 1..at + 4).and_then(|oct| u8::from_str_radix(oct, 8).ok()) {
            Some(byte) => {
                out.push(byte as char);
                rest = &rest[at + 4..];
            }
            None => {
                out.push('\\');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Browser {
    path: Option<String>,
}

/// `GET /Environment/DefaultDirectoryBrowser`: Jellyfin names no default folder.
pub async fn default_browser(request: Request) -> laravel::Result<Json<Browser>> {
    open(&request).await?;
    Ok(Json(Browser { path: None }))
}

/// `GET /Environment/ParentPath?path=`: Jellyfin's `Path.GetDirectoryName` with its UNC fallback; null at the top.
pub async fn parent(Query(q): Query<Browse>, request: Request) -> laravel::Result<Json<Option<String>>> {
    open(&request).await?;
    Ok(Json(parent_of(&q.path.or_abort(400)?)))
}

pub(crate) fn parent_of(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => Some("/".to_owned()),
        Some((head, _)) => Some(head.to_owned()),
        None if path.starts_with('\\') => {
            let parent = &path[..path.rfind('\\')?];
            (!parent.trim_start_matches('\\').trim().is_empty()).then(|| parent.to_owned())
        }
        None => None,
    }
}

/// `POST /Environment/ValidatePath` with `{Path, IsFile, ValidateWritable}`: 404 when it is missing, 500 when it can't be written.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ValidatePath {
    path: Option<String>,
    is_file: Option<bool>,
    #[serde(default)]
    validate_writable: bool,
}

impl ValidatesRequest for ValidatePath {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        open(request).await?;
        Ok(true)
    }
}

pub async fn validate(Valid(body): Valid<ValidatePath>) -> laravel::Result<UseApi<StatusCode, NoContent>> {
    let found = laravel::task::spawn_blocking(move || exists(body.path.as_deref(), body.is_file, body.validate_writable)).await??;
    Ok((if found { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }).into())
}

/// Whether `path` is the kind of entry asked for; with `writable`, a probe file must be creatable in it.
pub(crate) fn exists(path: Option<&str>, is_file: Option<bool>, writable: bool) -> std::io::Result<bool> {
    let Some(path) = path.map(std::path::Path::new) else { return Ok(false) };
    let found = match is_file {
        Some(true) => path.is_file(),
        Some(false) => path.is_dir(),
        None => path.is_file() || path.is_dir(),
    };
    if found && is_file.is_none() && writable {
        let probe = path.join(laravel::str::uuid().simple().to_string());
        std::fs::write(&probe, "")?;
        std::fs::remove_file(&probe)?;
    }
    Ok(found)
}
