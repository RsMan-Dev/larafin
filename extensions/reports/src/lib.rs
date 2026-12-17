//! Reports for administrators: the library as a sorted, filtered table and CSV, and the activity log as CSV.

mod activity;
mod csv;
mod rows;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::serde_json::Value;
use larafin_sdk::{Extension, LogLevel, Request, Response, cached_json, host};
use rows::Row;
use serde::{Deserialize, Serialize};

const TYPES: [&str; 5] = ["Movie", "Series", "Episode", "Audio", "MusicAlbum"];
const MISSING: [&str; 4] = ["Overview", "Image", "ProviderIds", "Subtitles"];
/// The sortable columns, with the `SortBy` field each one orders by in Jellyfin.
const SORTS: [(&str, &str); 4] = [("Name", "SortName"), ("Year", "ProductionYear"), ("RunTime", "Runtime"), ("DateAdded", "DateCreated")];
const FIELDS: &str = "Path,MediaSources,ProviderIds,Overview,DateCreated";
const PAGE: usize = 500;
/// Seconds the library index of each item stays in the cache before it is read again.
const INDEX_TTL: u32 = 600;
/// Seconds the rows of a `missing` filter are kept: each page of the report is cut from them.
const MISSING_TTL: u32 = 300;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn api(path: &str) -> Result<Value, String> {
    host::api(&Request::get(path))?.parse()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// Ids compare without dashes, as the API and the links spell them differently.
fn bare(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// The libraries as (id, name).
fn libraries() -> Result<Vec<(String, String)>, String> {
    let folders = api("/Library/VirtualFolders")?;
    Ok(folders.as_array().into_iter().flatten().map(|f| (text(f, "ItemId"), text(f, "Name"))).collect())
}

struct Filter {
    kinds: String,
    parent: Option<String>,
    missing: Option<String>,
    sort: &'static str,
    descending: bool,
}

fn filter(request: &Request) -> Result<Filter, String> {
    let kind = request.param("type").unwrap_or_default();
    if !kind.is_empty() && !TYPES.contains(&kind.as_str()) {
        return Err(format!("unknown type `{kind}`"));
    }
    let parent = request.param("parent").filter(|p| !p.is_empty());
    if parent.as_deref().is_some_and(|p| !p.chars().all(|c| c.is_ascii_hexdigit() || c == '-')) {
        return Err("the library is an id".into());
    }
    let missing = request.param("missing").filter(|m| !m.is_empty());
    if missing.as_deref().is_some_and(|m| !MISSING.contains(&m)) {
        return Err(format!("missing takes {}", MISSING.join(", ")));
    }
    let column = request.param("sort").filter(|s| !s.is_empty()).unwrap_or_else(|| "Name".into());
    let sort = SORTS.iter().find(|(c, _)| *c == column).map(|(_, by)| *by).ok_or_else(|| format!("sort takes {}", SORTS.map(|(c, _)| c).join(", ")))?;
    let descending = match request.param("order").as_deref() {
        None | Some("") | Some("asc") => false,
        Some("desc") => true,
        Some(_) => return Err("order takes asc or desc".into()),
    };
    let kinds = if kind.is_empty() { TYPES.join(",") } else { kind };
    Ok(Filter { kinds, parent, missing, sort, descending })
}

/// Each library's name once, and the position of an item's library among them, by bare id.
#[derive(Serialize, Deserialize, Default)]
struct Index {
    libraries: Vec<String>,
    of: HashMap<String, usize>,
}

impl Index {
    fn library(&self, id: &str) -> Option<&str> {
        self.of.get(&bare(id)).and_then(|&n| self.libraries.get(n)).map(String::as_str)
    }
}

/// The library of each item, when no library is asked: the ids of every library, cached for `INDEX_TTL`.
fn library_index(filter: &Filter) -> Result<Index, String> {
    if filter.parent.is_some() {
        return Ok(Index::default());
    }
    cached_json(&format!("libraries:{}", filter.kinds), INDEX_TTL, || {
        let mut index = Index::default();
        for (id, name) in libraries()? {
            let position = index.libraries.len();
            index.libraries.push(name);
            let mut start = 0;
            loop {
                let page = api(&format!("/Items?Recursive=true&IncludeItemTypes={}&ParentId={id}&StartIndex={start}&Limit={PAGE}", filter.kinds))?;
                let items = page["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
                index.of.extend(items.iter().map(|i| (bare(&text(i, "Id")), position)));
                start += items.len();
                if items.is_empty() || start as u64 >= page["TotalRecordCount"].as_u64().unwrap_or(0) {
                    break;
                }
            }
        }
        Ok(index)
    })
}

/// The rows `start..start + limit` of the sorted query, with the total. A `missing` filter is applied to every item,
/// so its rows are worked out once and kept for `MISSING_TTL`, then cut into pages; without it Jellyfin pages the rows.
fn query_rows(filter: &Filter, start: usize, limit: usize) -> Result<(usize, Vec<Row>), String> {
    if filter.missing.is_none() {
        return scan(filter, start, limit);
    }
    let key = format!(
        "missing:{}:{}:{}:{}:{}",
        filter.kinds,
        filter.parent.as_deref().unwrap_or_default(),
        filter.missing.as_deref().unwrap_or_default(),
        filter.sort,
        filter.descending
    );
    let rows: Vec<Row> = cached_json(&key, MISSING_TTL, || scan(filter, 0, usize::MAX).map(|(_, rows)| rows))?;
    let total = rows.len();
    Ok((total, rows.into_iter().skip(start).take(limit).collect()))
}

/// The rows `start..start + limit` of the sorted query, read from Jellyfin page by page, with the total.
fn scan(filter: &Filter, start: usize, limit: usize) -> Result<(usize, Vec<Row>), String> {
    let index = library_index(filter)?;
    let (parent, default) = match &filter.parent {
        Some(id) => (format!("&ParentId={id}"), libraries()?.into_iter().find(|(i, _)| bare(i) == bare(id)).map(|(_, n)| n).unwrap_or_default()),
        None => (String::new(), String::new()),
    };
    let order = if filter.descending { "Descending" } else { "Ascending" };
    let paged = filter.missing.is_none();
    let (mut from, mut matched) = if paged { (start, start) } else { (0, 0) };
    let mut total;
    let mut out = Vec::new();
    // A paged read asks for just the page: each item carries its media sources, the costly field.
    let size = if paged { limit.min(PAGE) } else { PAGE };
    loop {
        let page = api(&format!("/Items?Recursive=true&IncludeItemTypes={}{parent}&SortBy={}&SortOrder={order}&Fields={FIELDS}&StartIndex={from}&Limit={size}", filter.kinds, filter.sort))?;
        let items = page["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
        total = page["TotalRecordCount"].as_u64().unwrap_or(0) as usize;
        for item in items {
            if filter.missing.as_deref().is_none_or(|m| rows::lacks(item, m)) {
                if matched >= start && out.len() < limit {
                    let library = index.library(&text(item, "Id")).map_or_else(|| default.clone(), str::to_owned);
                    out.push(rows::row(item, &library));
                }
                matched += 1;
            }
        }
        from += items.len();
        if items.is_empty() || from >= total || (paged && out.len() >= limit) {
            break;
        }
    }
    Ok((if paged { total } else { matched }, out))
}

/// The rows of the request's filter: 400 for a bad filter, 500 when Jellyfin fails.
fn filtered(request: &Request, start: usize, limit: usize) -> Result<(usize, Vec<Row>), Response> {
    let filter = filter(request).map_err(|e| Response::text(400, &e))?;
    query_rows(&filter, start, limit).map_err(|e| Response::text(500, &e))
}

fn period(request: &Request) -> u64 {
    request.param("days").and_then(|d| d.parse().ok()).unwrap_or(30).clamp(1, 3650)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Listing<'a> {
    total_record_count: usize,
    items: &'a [Row],
}

struct Reports;

impl Extension for Reports {
    fn handle(request: Request) -> Response {
        if request.user.is_none() {
            return Response::text(401, "sign in");
        }
        if !host::authenticated_user().is_some_and(|account| account.is_admin) {
            return Response::text(403, "administrators only");
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/items") => {
                let page = request.param("page").and_then(|p| p.parse::<usize>().ok()).unwrap_or(1).max(1);
                let limit = request.param("limit").and_then(|l| l.parse::<usize>().ok()).unwrap_or(100).clamp(1, 1000);
                match filtered(&request, (page - 1).saturating_mul(limit), limit) {
                    Ok((total_record_count, items)) => Response::json(&Listing { total_record_count, items: &items }),
                    Err(response) => response,
                }
            }
            ("GET", "/items.csv") => match filter(&request) {
                Err(e) => Response::text(400, &e),
                Ok(filter) => match query_rows(&filter, 0, PAGE) {
                    Ok((total, first)) => Response::stream_with(
                        &[("content-type", "text/csv; charset=utf-8"), ("content-disposition", "attachment; filename=\"items.csv\"")],
                        move |w| {
                            if w.write(csv::head(&rows::HEADER).as_bytes()).is_err() {
                                return;
                            }
                            let (mut batch, mut start) = (first, 0);
                            loop {
                                for row in &batch {
                                    if w.write(csv::record(&rows::cells(row)).as_bytes()).is_err() {
                                        return;
                                    }
                                }
                                start += batch.len();
                                if batch.is_empty() || start >= total {
                                    break;
                                }
                                batch = match query_rows(&filter, start, PAGE) {
                                    Ok((_, next)) => next,
                                    Err(e) => {
                                        host::log(LogLevel::Warn, &format!("items export stopped: {e}"));
                                        break;
                                    }
                                };
                            }
                        },
                    ),
                    Err(e) => Response::text(500, &e),
                },
            },
            ("GET", "/activity.csv") => match activity::csv_of(period(&request), now()) {
                Ok(response) => response,
                Err(e) => Response::text(500, &e),
            },
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Reports);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_found_in_its_library_by_bare_id() {
        let index = Index { libraries: vec!["Films".into(), "Séries".into()], of: HashMap::from([("0123456789abcdef0123456789abcdef".to_owned(), 1)]) };
        assert_eq!(index.library("01234567-89AB-CDEF-0123-456789ABCDEF"), Some("Séries"));
        assert_eq!(index.library("ffffffffffffffffffffffffffffffff"), None);
    }
}
