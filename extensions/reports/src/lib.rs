//! Reports for administrators: the library as a sorted, filtered table and CSV, and the activity log as CSV.

mod activity;
mod csv;
mod rows;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::serde_json::{self, Value};
use larafin_sdk::{Extension, Request, Response, host};
use rows::Row;
use serde::Serialize;

const TYPES: [&str; 5] = ["Movie", "Series", "Episode", "Audio", "MusicAlbum"];
const MISSING: [&str; 4] = ["Overview", "Image", "ProviderIds", "Subtitles"];
/// The sortable columns, with the `SortBy` field each one orders by in Jellyfin.
const SORTS: [(&str, &str); 4] = [("Name", "SortName"), ("Year", "ProductionYear"), ("RunTime", "Runtime"), ("DateAdded", "DateCreated")];
const FIELDS: &str = "Path,MediaSources,ProviderIds,Overview,DateCreated";
const PAGE: usize = 500;
/// Rows of the CSV download at most: a whole library is too big for one response.
const CSV_ROWS: usize = 50_000;
/// Seconds the library index of each item stays in the store before it is read again.
const INDEX_TTL: u64 = 600;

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

/// The library of each item, by bare id, when no library is asked: the ids of every library, kept for `INDEX_TTL`.
fn library_names(filter: &Filter) -> Result<HashMap<String, String>, String> {
    if filter.parent.is_some() {
        return Ok(HashMap::new());
    }
    let key = format!("libraries:{}", filter.kinds);
    if let Some((at, names)) = host::get(&key).and_then(|b| serde_json::from_slice::<(u64, HashMap<String, String>)>(&b).ok()) {
        if now().saturating_sub(at) < INDEX_TTL {
            return Ok(names);
        }
    }
    let mut names = HashMap::new();
    for (id, name) in libraries()? {
        let mut start = 0;
        loop {
            let page = api(&format!("/Items?Recursive=true&IncludeItemTypes={}&ParentId={id}&StartIndex={start}&Limit={PAGE}", filter.kinds))?;
            let items = page["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
            names.extend(items.iter().map(|i| (bare(&text(i, "Id")), name.clone())));
            start += items.len();
            if items.is_empty() || start as u64 >= page["TotalRecordCount"].as_u64().unwrap_or(0) {
                break;
            }
        }
    }
    host::set(&key, &serde_json::to_vec(&(now(), &names)).unwrap_or_default());
    Ok(names)
}

/// The rows `start..start + limit` of the sorted query, with the total. A `missing` filter is applied here to every item,
/// so every item is read and the total is the count of matches; without it Jellyfin pages the rows and stops at the limit.
fn query_rows(filter: &Filter, start: usize, limit: usize) -> Result<(usize, Vec<Row>), String> {
    let names = library_names(filter)?;
    let (parent, default) = match &filter.parent {
        Some(id) => (format!("&ParentId={id}"), libraries()?.into_iter().find(|(i, _)| bare(i) == bare(id)).map(|(_, n)| n).unwrap_or_default()),
        None => (String::new(), String::new()),
    };
    let order = if filter.descending { "Descending" } else { "Ascending" };
    let paged = filter.missing.is_none();
    let (mut from, mut matched) = if paged { (start, start) } else { (0, 0) };
    let mut total;
    let mut out = Vec::new();
    loop {
        let page = api(&format!("/Items?Recursive=true&IncludeItemTypes={}{parent}&SortBy={}&SortOrder={order}&Fields={FIELDS}&StartIndex={from}&Limit={PAGE}", filter.kinds, filter.sort))?;
        let items = page["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
        total = page["TotalRecordCount"].as_u64().unwrap_or(0) as usize;
        for item in items {
            if filter.missing.as_deref().is_none_or(|m| rows::lacks(item, m)) {
                if matched >= start && out.len() < limit {
                    let library = names.get(&bare(&text(item, "Id"))).cloned().unwrap_or_else(|| default.clone());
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

fn download(name: &'static str, body: Vec<u8>) -> Response {
    let mut response = Response::new(200, "text/csv; charset=utf-8", body);
    response.headers.push(("content-disposition".into(), format!("attachment; filename=\"{name}\"")));
    response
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

fn is_admin(user: &str) -> Result<bool, String> {
    Ok(api(&format!("/Users/{user}"))?["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

struct Reports;

impl Extension for Reports {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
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
            ("GET", "/items.csv") => match filtered(&request, 0, CSV_ROWS) {
                Ok((_, items)) => download("items.csv", csv::document(&rows::HEADER, &items.iter().map(rows::cells).collect::<Vec<_>>())),
                Err(response) => response,
            },
            ("GET", "/activity.csv") => match activity::csv_of(period(&request), now()) {
                Ok(body) => download("activity.csv", body),
                Err(e) => Response::text(500, &e),
            },
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Reports);
