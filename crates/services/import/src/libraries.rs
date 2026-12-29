//! Libraries, from the folders of Jellyfin's data directory.

use std::path::Path;

use laravel::db::{self, Values, values};
use laravel::str::Uuid;

use crate::convert::{media_rel, now};
use crate::items::Base;
use larafin_configuration::LibraryOptions;

pub(crate) struct Library {
    pub(crate) id: Uuid,
    name: String,
    pub(crate) kind: &'static str,
    pub(crate) paths: Vec<String>,
    options: Option<LibraryOptions>,
}

pub(crate) async fn libraries(config_dir: &Path, base: &[Base]) -> laravel::Result<Vec<Library>> {
    let mut libraries = Vec::new();
    for b in base.iter().filter(|b| b.r#Type.ends_with("Entities.CollectionFolder")) {
        let name = b.Name.clone().unwrap_or_default();
        let file = config_dir.join("root/default").join(&name).join("options.xml");
        let xml = match tokio::fs::read_to_string(&file).await {
            Ok(xml) => xml,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let paths = xml_paths(&xml);
        let boxsets = xml.contains("%AppDataPath%/collections");
        let kind = if boxsets { "boxsets" } else { collection_type(&config_dir.join("root/default").join(&name)).await? };
        let defaults = serde_json::to_value(LibraryOptions::default())?;
        let options = larafin_xml::tree(&xml).map(|root| crate::sections::xml_value(&root, Some(&defaults)));
        // Paths are the library's own column, as `POST /Library/VirtualFolders` keeps them.
        let options = options.map(|mut o| { if let Some(o) = o.as_object_mut() { o.remove("PathInfos"); } serde_json::from_value::<LibraryOptions>(o) }).transpose()?;
        if !paths.is_empty() || boxsets {
            libraries.push(Library { id: b.Id, name, kind, paths, options });
        }
    }
    Ok(libraries)
}

/// `<Path>` values under `JELLYFIN_MEDIA_ROOT`, without that prefix.
fn xml_paths(xml: &str) -> Vec<String> {
    xml.split("<Path>").skip(1).filter_map(|s| media_rel(s.split_once("</Path>")?.0)).map(str::to_owned).collect()
}

/// The library's kind, named by its `<type>.collection` file; a library with none is mixed.
async fn collection_type(dir: &Path) -> laravel::Result<&'static str> {
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(e) = entries.next_entry().await? {
        let name = e.file_name();
        match name.to_str().and_then(|n| n.strip_suffix(".collection")) {
            Some("tvshows") => return Ok("tvshows"),
            Some("music") => return Ok("music"),
            Some("books") => return Ok("books"),
            Some("homevideos") => return Ok("photos"),
            Some("boxsets") => return Ok("boxsets"),
            Some("musicvideos") => return Ok("musicvideos"),
            Some("movies") => return Ok("movies"),
            _ => {}
        }
    }
    Ok("mixed")
}

pub(crate) fn library(l: &Library) -> Values {
    values! {
        id: l.id,
        name: l.name.clone(),
        kind: l.kind,
        paths: db::Json(l.paths.clone()),
        options: l.options.clone().map(db::Json),
        created_at: now(),
        updated_at: now(),
    }
}
