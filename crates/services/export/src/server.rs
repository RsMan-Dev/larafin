//! What only a running Jellyfin can take back: its settings, libraries, scan, collections and playlists.

use std::time::Duration;

use laravel::db::{self, col};
use laravel::http::client;
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;
use serde::Serialize;

use larafin_db::{Item, Library, PlaylistEntry, PlaylistUser};

use crate::jellyfin::Jellyfin;
use crate::key::KEY_NAME;

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Playlist {
    name: String,
    ids: Vec<Uuid>,
    user_id: Option<Uuid>,
    users: Vec<PlaylistUser>,
    is_public: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct AddLibrary {
    library_options: larafin_configuration::LibraryOptions,
}

/// The `collectionType` Jellyfin takes for a kind: photos are home videos to it, and a mixed library takes none.
fn collection_type(kind: &str) -> Option<&str> {
    match kind {
        "photos" => Some("homevideos"),
        "mixed" => None,
        kind => Some(kind),
    }
}

/// The running step; `server` is Jellyfin's base URL, its database is still the `jellyfin` connection.
pub(crate) async fn run(server: &str) -> laravel::Result<()> {
    let keys: Vec<String> = db::table("ApiKeys").connection("jellyfin").filter(col("Name").eq(KEY_NAME)).pluck("AccessToken").await?;
    let key = keys.into_iter().next().ok_or_else(|| laravel::Error::msg("no export key: run jellyfin:export with Jellyfin stopped first"))?;
    let jf = Jellyfin { server: server.to_owned(), key };
    settings(&jf).await?;
    for library in Library::query().filter(Library::kind.ne("boxsets")).get().await? {
        let paths: Vec<String> = library.paths.iter().map(|p| larafin_libraries::shown(p)).collect();
        let options = larafin_libraries::reported(&library, &paths)?;
        let mut query = vec![("name", library.name.as_str()), ("refreshLibrary", "false")];
        query.extend(collection_type(&library.kind).map(|kind| ("collectionType", kind)));
        let body = AddLibrary { library_options: options };
        jf.send(client::post(jf.url("/Library/VirtualFolders")).query(query).json(body), &format!("library {}", library.name)).await?;
    }
    jf.send(client::post(jf.url("/Library/Refresh")), "the scan").await?;
    scanned(&jf).await?;
    for set in Item::query().filter(Item::kind.eq("BoxSet")).get().await? {
        let ids: Vec<String> = set.members().get().await?.iter().map(|i| i.id.simple().to_string()).collect();
        let query = [("name", set.name.clone()), ("ids", ids.join(","))];
        jf.send(client::post(jf.url("/Collections")).query(query), &format!("collection {}", set.name)).await?;
    }
    for list in Item::query().filter(Item::kind.eq("Playlist")).get().await? {
        let ids = PlaylistEntry::query().filter(PlaylistEntry::playlist_id.eq(list.id)).order_by(PlaylistEntry::position).pluck(PlaylistEntry::item_id).await?;
        let users = PlaylistUser::query().filter(PlaylistUser::playlist_id.eq(list.id)).get().await?;
        let owner = users.iter().find(|u| u.is_owner).map(|u| u.user_id);
        let users = users.into_iter().filter(|u| !u.is_owner).collect();
        let body = Playlist { name: list.name.clone(), ids, user_id: owner, users, is_public: list.open_access };
        jf.send(client::post(jf.url("/Playlists")).json(body), &format!("playlist {}", list.name)).await?;
    }
    jf.send(client::post(jf.url("/Startup/Complete")), "the end of the setup wizard").await?;
    jf.send(client::delete(jf.url(&format!("/Auth/Keys/{}", jf.key))), "removing the export key").await?;
    Ok(())
}

/// Each dashboard section we keep, through the endpoint that writes its XML file.
async fn settings(jf: &Jellyfin) -> laravel::Result<()> {
    let disk = laravel::storage::disk("local")?;
    let files: Vec<String> = disk.files("jellyfin/configuration").try_collect().await.unwrap_or_default();
    for file in files {
        let Some(key) = file.rsplit('/').next().and_then(|f| f.strip_suffix(".json")) else { continue };
        let body = laravel::resolve::<larafin_preferences::Preferences>().await?.section(key).await?;
        let path = if key == "system" { "/System/Configuration".to_owned() } else { format!("/System/Configuration/{key}") };
        // Some sections are larafin's own (tasks keeps its scheduler state): Jellyfin answers 500 to a key it has no store for.
        if !jf.at(client::get(jf.url(&path))).await?.successful() {
            continue;
        }
        jf.send(client::post(jf.url(&path)).json(body), &format!("settings {key}")).await?;
    }
    Ok(())
}

/// Waits for the library scan Jellyfin queued to start, then to end (an hour at most).
async fn scanned(jf: &Jellyfin) -> laravel::Result<()> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Task {
        key: String,
        state: String,
    }
    let mut started = false;
    for tick in 0..3600 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let tasks: Vec<Task> = jf.send(client::get(jf.url("/ScheduledTasks")), "the task list").await?.json()?;
        let running = tasks.iter().any(|t| t.key == "RefreshLibrary" && t.state != "Idle");
        started |= running;
        // A small library can be scanned before the first look: ten idle seconds count as done.
        if !running && (started || tick >= 10) {
            return Ok(());
        }
    }
    Err(laravel::Error::msg("the Jellyfin scan did not end within an hour"))
}

#[cfg(test)]
mod tests {
    use super::collection_type;

    #[test]
    fn kinds_export_as_jellyfin_names_them() {
        assert_eq!(collection_type("photos"), Some("homevideos"));
        assert_eq!(collection_type("mixed"), None);
        assert_eq!(collection_type("musicvideos"), Some("musicvideos"));
        assert_eq!(collection_type("movies"), Some("movies"));
    }
}
