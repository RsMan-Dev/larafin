//! The latest yt-dlp release, kept under the transcode dir: YouTube changes often and the copy in the image ages. A failed
//! update keeps what is installed, or the configured binary when nothing is.

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const DAY: Duration = Duration::from_secs(86_400);

/// The yt-dlp to run: the configured path when the admin set one, else the release kept in `dir`.
pub async fn binary(configured: &str, dir: &Path) -> String {
    if configured != "yt-dlp" {
        return configured.to_owned();
    }
    let Some((zip, exe)) = asset() else { return configured.to_owned() };
    if let Err(error) = update(zip, exe, dir).await {
        tracing::warn!(%error, "yt-dlp update failed");
    }
    let current = dir.join("current").join("yt-dlp");
    if tokio::fs::metadata(&current).await.is_ok() { current.to_string_lossy().into_owned() } else { configured.to_owned() }
}

/// The release archive for this machine and the executable it holds.
fn asset() -> Option<(&'static str, &'static str)> {
    match std::env::consts::ARCH {
        "x86_64" => Some(("yt-dlp_linux.zip", "yt-dlp_linux")),
        "aarch64" => Some(("yt-dlp_linux_aarch64.zip", "yt-dlp_linux_aarch64")),
        _ => None,
    }
}

/// Checked at most once a day, failed or not: a network outage must not stall every download on GitHub.
async fn update(zip: &'static str, exe: &'static str, dir: &Path) -> Result<(), String> {
    let checked = dir.join("checked");
    if tokio::fs::metadata(&checked).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < DAY)) {
        return Ok(());
    }
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    let result = install(zip, exe, dir).await;
    drop(tokio::fs::write(&checked, b"").await);
    result
}

async fn install(zip: &'static str, exe: &'static str, dir: &Path) -> Result<(), String> {
    let sums = fetch(&format!("{RELEASES}/SHA2-256SUMS"), Duration::from_secs(60)).await?;
    let wanted = sum_of(&String::from_utf8_lossy(&sums), zip).ok_or(format!("{zip} is not in SHA2-256SUMS"))?;
    let installed = tokio::fs::read_to_string(dir.join("installed.sha256")).await.unwrap_or_default();
    if installed.trim() == wanted && tokio::fs::metadata(dir.join("current").join("yt-dlp")).await.is_ok() {
        return Ok(());
    }
    let bytes = fetch(&format!("{RELEASES}/{zip}"), Duration::from_secs(300)).await?;
    let (unpack_dir, exe, expected) = (dir.to_owned(), exe, wanted.clone());
    laravel::task::spawn_blocking(move || unpack(bytes, &unpack_dir, exe, &expected)).await.map_err(|e| e.to_string())??;
    let current = dir.join("current");
    drop(tokio::fs::remove_dir_all(&current).await);
    tokio::fs::rename(dir.join("new"), &current).await.map_err(|e| e.to_string())?;
    tokio::fs::write(dir.join("installed.sha256"), &wanted).await.map_err(|e| e.to_string())
}

async fn fetch(url: &str, limit: Duration) -> Result<Vec<u8>, String> {
    let answer = laravel::http::client::get(url).timeout(limit).await.map_err(|e| e.to_string())?;
    if !answer.successful() {
        return Err(format!("{url} answered {}", answer.status()));
    }
    Ok(answer.bytes().to_vec())
}

/// The sha256 of `asset` in a `sha256sum` listing (`<hex>  <name>` per line).
fn sum_of(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (hash, name) = (parts.next()?, parts.next()?);
        (name.trim_start_matches('*') == asset).then(|| hash.to_owned())
    })
}

/// Checks the archive against `expected`, then unpacks it into `dir/new` with its executable named `yt-dlp`.
fn unpack(bytes: Vec<u8>, dir: &Path, exe: &str, expected: &str) -> Result<(), String> {
    if hex::encode(Sha256::digest(&bytes)) != expected {
        return Err("yt-dlp archive does not match its sha256".to_owned());
    }
    let new = dir.join("new");
    drop(std::fs::remove_dir_all(&new));
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = file.enclosed_name() else { return Err("unsafe path in yt-dlp archive".to_owned()) };
        let path = new.join(name);
        if file.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::io::copy(&mut file, &mut std::fs::File::create(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    let binary: PathBuf = new.join("yt-dlp");
    std::fs::rename(new.join(exe), &binary).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use std::os::unix::fs::PermissionsExt;

    use sha2::{Digest, Sha256};

    #[test]
    fn each_asset_finds_its_own_sum() {
        let sums = "1111  yt-dlp.tar.gz\n2222  yt-dlp_linux.zip\n3333  yt-dlp_linux_aarch64.zip\n4444 *yt-dlp.exe\n";
        assert_eq!(super::sum_of(sums, "yt-dlp_linux.zip").as_deref(), Some("2222"));
        assert_eq!(super::sum_of(sums, "yt-dlp_linux_aarch64.zip").as_deref(), Some("3333"));
        assert_eq!(super::sum_of(sums, "yt-dlp.exe").as_deref(), Some("4444"));
        assert_eq!(super::sum_of(sums, "yt-dlp_macos.zip"), None);
    }

    #[test]
    fn an_archive_unpacks_an_executable_yt_dlp() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("yt-dlp_linux", options).unwrap();
        writer.write_all(b"ELF").unwrap();
        writer.start_file("_internal/x", options).unwrap();
        writer.write_all(b"X").unwrap();
        let bytes = writer.finish().unwrap().into_inner();
        let expected = hex::encode(Sha256::digest(&bytes));
        let dir = std::env::temp_dir().join(format!("ytdlp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        super::unpack(bytes, &dir, "yt-dlp_linux", &expected).unwrap();
        let mode = std::fs::metadata(dir.join("new/yt-dlp")).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o755);
        assert!(dir.join("new/_internal/x").exists());
        assert!(super::unpack(vec![], &dir, "yt-dlp_linux", "00").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_listing_line_without_a_name_is_skipped() {
        assert_eq!(super::sum_of("2222\n3333  yt-dlp_linux_aarch64.zip\n", "yt-dlp_linux_aarch64.zip").as_deref(), Some("3333"));
    }

    #[test]
    fn an_empty_listing_has_no_sum() {
        assert_eq!(super::sum_of("", "yt-dlp_linux.zip"), None);
    }

    #[test]
    fn bytes_that_are_not_a_zip_are_refused_even_with_the_right_sum() {
        let bytes = b"not an archive".to_vec();
        let expected = hex::encode(Sha256::digest(&bytes));
        let dir = std::env::temp_dir().join(format!("ytdlp-test-bad-{}", std::process::id()));
        assert!(super::unpack(bytes, &dir, "yt-dlp_linux", &expected).is_err());
        assert!(!dir.join("new").exists());
    }

    #[test]
    fn an_archive_without_its_executable_is_refused() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("README", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"text").unwrap();
        let bytes = writer.finish().unwrap().into_inner();
        let expected = hex::encode(Sha256::digest(&bytes));
        let dir = std::env::temp_dir().join(format!("ytdlp-test-no-exe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(super::unpack(bytes, &dir, "yt-dlp_linux", &expected).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
