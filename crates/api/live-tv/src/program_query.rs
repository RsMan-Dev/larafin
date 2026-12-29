//! The filters of the programme queries, in the GET form and the POST body, and the programmes they match.

use laravel::db;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_defaults::defaults;
use larafin_db::{Item, Program, SeriesTimer, Timer};
use larafin_ids::csv_ids;

/// The body of `POST /live_tv/programs`: the same filters, in Jellyfin's PascalCase, with the channel ids as an array.
// Not merged with `ProgramQuery`: the query extractor needs `QueryInput`, `Validate` rejects `deserialize_with`, and `Newtype` needs a DB-bindable inner type.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct ProgramSearch {
    channel_ids: Vec<String>,
    min_start_date: Option<String>,
    max_start_date: Option<String>,
    min_end_date: Option<String>,
    max_end_date: Option<String>,
    has_aired: Option<bool>,
    is_airing: Option<bool>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    is_news: Option<bool>,
    is_sports: Option<bool>,
    is_kids: Option<bool>,
    #[schemars(extend("default" = 0))]
    start_index: Option<u64>,
    limit: Option<u64>,
    fields: Vec<String>,
    genres: Vec<String>,
    series_timer_id: Option<String>,
    library_series_id: Option<String>,
    sort_by: Vec<String>,
    sort_order: Vec<String>,
    #[serde(default = "defaults::yes")]
    enable_total_record_count: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProgramQuery {
    pub(crate) channel_ids: Option<String>,
    pub(crate) min_start_date: Option<String>,
    pub(crate) max_start_date: Option<String>,
    pub(crate) min_end_date: Option<String>,
    pub(crate) max_end_date: Option<String>,
    pub(crate) has_aired: Option<bool>,
    pub(crate) is_airing: Option<bool>,
    pub(crate) is_movie: Option<bool>,
    pub(crate) is_series: Option<bool>,
    pub(crate) is_news: Option<bool>,
    pub(crate) is_sports: Option<bool>,
    pub(crate) is_kids: Option<bool>,
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
    #[serde(default)]
    pub(crate) fields: String,
    #[serde(default)]
    pub(crate) genres: String,
    pub(crate) series_timer_id: Option<String>,
    pub(crate) library_series_id: Option<String>,
    #[serde(default)]
    pub(crate) sort_by: String,
    #[serde(default)]
    pub(crate) sort_order: String,
    #[serde(default = "defaults::yes")]
    pub(crate) enable_total_record_count: bool,
}

impl From<ProgramSearch> for ProgramQuery {
    fn from(s: ProgramSearch) -> Self {
        let channel_ids = (!s.channel_ids.is_empty()).then(|| s.channel_ids.join(","));
        // Jellyfin's `Genres` is a JSON array here, the GET form is pipe-delimited: both reach `list` as `|`.
        ProgramQuery { channel_ids, min_start_date: s.min_start_date, max_start_date: s.max_start_date, min_end_date: s.min_end_date, max_end_date: s.max_end_date, has_aired: s.has_aired, is_airing: s.is_airing, is_movie: s.is_movie, is_series: s.is_series, is_news: s.is_news, is_sports: s.is_sports, is_kids: s.is_kids, start_index: s.start_index.unwrap_or(0), limit: s.limit, fields: s.fields.join(","),
            genres: s.genres.join("|"), series_timer_id: s.series_timer_id, library_series_id: s.library_series_id, sort_by: s.sort_by.join(","),
            sort_order: s.sort_order.join(","), enable_total_record_count: s.enable_total_record_count }
    }
}

/// The programmes a query of the guide matches, before its order and page.
pub(crate) fn matching(q: &ProgramQuery) -> laravel::Result<db::Builder<Program>> {
    let now = laravel::now().timestamp();
    let mut base = Program::query();
    if let Some(ids) = &q.channel_ids {
        let ids: Vec<Uuid> = csv_ids(ids);
        base = base.filter(Program::channel_id.is_in(&ids));
    }
    if let Some(at) = when(&q.min_start_date)? {
        base = base.filter(Program::start_date.ge(at));
    }
    if let Some(at) = when(&q.max_start_date)? {
        base = base.filter(Program::start_date.le(at));
    }
    if let Some(at) = when(&q.min_end_date)? {
        base = base.filter(Program::end_date.ge(at));
    }
    if let Some(at) = when(&q.max_end_date)? {
        base = base.filter(Program::end_date.le(at));
    }
    match q.has_aired {
        Some(true) => base = base.filter(Program::end_date.le(now)),
        Some(false) => base = base.filter(Program::end_date.gt(now)),
        None => {}
    }
    match q.is_airing {
        Some(true) => base = base.filter(Program::start_date.le(now) & Program::end_date.gt(now)),
        Some(false) => base = base.filter(Program::start_date.gt(now) | Program::end_date.le(now)),
        None => {}
    }
    for (flag, is) in [(q.is_movie, Program::is_movie), (q.is_series, Program::is_series), (q.is_news, Program::is_news), (q.is_sports, Program::is_sports), (q.is_kids, Program::is_kids)] {
        if let Some(value) = flag {
            base = base.filter(is.eq(value));
        }
    }
    // Genres are the JSON array of categories: a substring match on the quoted name is exact for plain names.
    let genres = q.genres.split('|').map(str::trim).filter(|g| !g.is_empty()).map(|g| db::col("categories").contains(format!("\"{g}\"")));
    if let Some(any) = genres.reduce(|a, b| a | b) {
        base = base.filter(any);
    }
    if let Some(id) = &q.series_timer_id {
        // A programme belongs to a series timer by its title, or by a booked timer of that series.
        let id = larafin_ids::parse_id(id).unwrap_or_default();
        let named = Program::title.is_in(SeriesTimer::query().filter(SeriesTimer::id.eq(id)).select_column(SeriesTimer::name));
        let booked = Program::id.is_in(Timer::query().filter(Timer::series_timer_id.eq(id) & Timer::status.ne("Cancelled")).select_column(Timer::program_id));
        base = base.filter(named | booked);
    }
    if let Some(id) = &q.library_series_id {
        // Jellyfin matches a library series to the programmes by its name.
        let id = larafin_ids::parse_id(id).unwrap_or_default();
        base = base.filter(Program::title.is_in(Item::query().filter(Item::id.eq(id)).select_column(Item::name)));
    }
    Ok(base)
}

/// A query time as the client wrote it; an unreadable one is a bad request.
fn when(text: &Option<String>) -> laravel::Result<Option<Timestamp>> {
    text.as_deref().map(|t| t.parse::<Timestamp>().map_err(|_| laravel::abort(400))).transpose()
}
