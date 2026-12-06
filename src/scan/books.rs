//! Scans the book libraries: each book file becomes a Book, without its cover.

use std::collections::HashSet;

use laravel::model::create;
use laravel::storage;
use laravel::str::Uuid;

use super::Counts;
use crate::models::{Item, Library};

const EXTENSIONS: [&str; 6] = ["epub", "pdf", "cbz", "cbr", "cb7", "cbt"];

/// Adds the books of a book library that have no item yet, then removes the books whose files are gone.
pub async fn scan_books(library: &Library, found: &[(&str, String)], items: &[Item]) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| i.kind == "Book").filter_map(|i| i.path.clone()).collect();
    let disk = storage::disk("media")?;
    for (_, file) in found.iter().filter(|(_, f)| is_book(f) && !known.contains(f.as_str())) {
        let size = disk.size(file).await? as i64;
        let name = super::stem_of(file).to_owned();
        let book = create!(Item { library_id: library.id, kind: "Book", name: name.clone(), sort_name: Item::sort_key(&name), path: file.clone(), size: size }).await?;
        counts.added += 1;
        counts.added_ids.push(book.id);
    }

    // An unmounted share lists nothing: only roots that listed a file may lose books.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| i.kind == "Book" && i.path.as_deref().is_some_and(|p| !listed.contains(p) && live.iter().any(|root| p.starts_with(&format!("{root}/")))))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        counts.removed = Item::destroy(gone.clone()).await?;
        counts.removed_ids = gone;
    }
    Ok(counts)
}

fn is_book(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}
