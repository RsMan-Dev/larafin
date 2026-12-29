//! The programmes of the guide: the pages and searches a client lists, the recommended ones, and one programme.

use std::cmp::Ordering;
use std::collections::HashMap;

use laravel::db;
use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, ChannelRating, Program, User};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_live_tv::{ProgramResource, ProgramView, favorites, one_program, uuid};
use larafin_openapi::UseApi;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::program_query::{ProgramQuery, ProgramSearch, matching};

/// `GET /live_tv/programs`: the programmes matching the filters, by start.
pub async fn programs(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(q): Query<ProgramQuery>) -> laravel::Result<Scoped<ProgramView, Page<ProgramResource>>> {
    who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(q, server_id()).await
}

/// `POST /live_tv/programs`: the same filters as the body, in Jellyfin's PascalCase; a list is read as a comma-separated one.
pub async fn search_programs(Authenticated(me): Authenticated<User>, Valid(body): Valid<ProgramSearch>) -> laravel::Result<Scoped<ProgramView, Page<ProgramResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(body.into(), server_id()).await
}

async fn list(q: ProgramQuery, server_id: &str) -> laravel::Result<Scoped<ProgramView, Page<ProgramResource>>> {
    let base = matching(&q)?;
    let counted = base.clone();
    let start_index = q.start_index;
    // As Jellyfin's `GetOrderBy`: the n-th order goes with the n-th field, the others take the first one.
    let orders = larafin_media_source::csv(&q.sort_order);
    let fields: Vec<(String, bool)> = larafin_media_source::csv(&q.sort_by).into_iter().enumerate().map(|(i, f)| (f, orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending"))).collect();
    let mut ordered = base;
    if fields.is_empty() {
        ordered = ordered.order_by(Program::start_date.asc());
    }
    // A field with no column on a programme (premiere date, ratings, date created) leaves the order as it is, as Jellyfin does.
    for (field, desc) in &fields {
        ordered = match field.as_str() {
            "Name" | "SortName" => ordered.order_by(if *desc { Program::title.desc() } else { Program::title.asc() }),
            "StartDate" => ordered.order_by(if *desc { Program::start_date.desc() } else { Program::start_date.asc() }),
            "ProductionYear" => ordered.order_by(if *desc { Program::production_year.desc() } else { Program::production_year.asc() }),
            "ParentIndexNumber" => ordered.order_by(if *desc { Program::season_number.desc() } else { Program::season_number.asc() }),
            "IndexNumber" => ordered.order_by(if *desc { Program::episode_number.desc() } else { Program::episode_number.asc() }),
            "Random" => ordered.order_by(db::random()),
            _ => ordered,
        };
    }
    // The title breaks the ties of the start, so equal starts keep a stable order.
    let programs = if fields.iter().any(|(field, _)| field == "Runtime") {
        // The end minus the start is not a column, and each database subtracts timestamps differently: sort here.
        let mut all = ordered.order_by(Program::title).get().await?;
        all.sort_by(|a, b| fields.iter().fold(Ordering::Equal, |acc, (field, desc)| acc.then_with(|| if *desc { compare_programs(field, b, a) } else { compare_programs(field, a, b) })));
        all.into_iter().skip(start_index as usize).take(q.limit.map_or(usize::MAX, |l| l as usize)).collect()
    } else {
        let found = ordered.order_by(Program::title).offset(start_index);
        match q.limit {
            Some(limit) => found.limit(limit),
            None => found,
        }
        .get()
        .await?
    };
    let total_record_count = if !q.enable_total_record_count { start_index + programs.len() as u64 } else { larafin_item_resources::total(&counted, start_index, q.limit, programs.len()).await? };
    let hide_genres = !larafin_media_source::csv(&q.fields).iter().any(|f| f.eq_ignore_ascii_case("Genres"));
    let view = ProgramView::of(server_id, &programs, hide_genres).await?;
    Ok(Scoped(view, Page { items: programs.into_iter().map(ProgramResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// Two programmes in the order of one sort field, as the ones the database sorts; a field with no value here keeps them equal.
fn compare_programs(field: &str, a: &Program, b: &Program) -> Ordering {
    match field {
        "Name" | "SortName" => a.title.cmp(&b.title),
        "StartDate" => a.start_date.cmp(&b.start_date),
        "Runtime" => (a.end_date.as_second() - a.start_date.as_second()).cmp(&(b.end_date.as_second() - b.start_date.as_second())),
        "ProductionYear" => a.production_year.cmp(&b.production_year),
        "ParentIndexNumber" => a.season_number.cmp(&b.season_number),
        "IndexNumber" => a.episode_number.cmp(&b.episode_number),
        _ => Ordering::Equal,
    }
}

/// `GET /live_tv/programs/recommended`: the programmes on now or coming up, by start.
pub async fn recommended(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(q): Query<ProgramQuery>) -> laravel::Result<Scoped<ProgramView, Page<ProgramResource>>> {
    let user = who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    if q.is_airing != Some(true) {
        return list(q, server_id()).await;
    }
    // As Jellyfin's GetRecommendedProgramsInternal: the first times four the limit (200 at least) by start, the best scored first within each day, then the limit; startIndex is not applied.
    let limit = q.limit.filter(|l| *l > 0);
    let mut found = matching(&q)?.order_by(Program::start_date.asc());
    if let Some(limit) = limit {
        found = found.limit((limit * 4).max(200));
    }
    let mut programs = found.get().await?;
    let total_record_count = programs.len() as u64;
    let favorites = favorites(&user).await?;
    let likes: HashMap<String, bool> = ChannelRating::query().filter(ChannelRating::user_id.eq(user.id)).get().await?.into_iter().map(|r| (r.channel_id, r.likes)).collect();
    let score = |p: &Program| {
        let channel = p.channel_id.simple().to_string();
        let liked = match likes.get(&channel) { Some(true) => 2, Some(false) => -2, None => 0 };
        (p.is_live as i64) + (p.is_series && !p.is_repeat) as i64 + liked + if favorites.contains(&channel) { 3 } else { 0 }
    };
    let day = |p: &Program| p.start_date.as_second().div_euclid(86_400);
    programs.sort_by(|a, b| day(a).cmp(&day(b)).then_with(|| score(b).cmp(&score(a))));
    if let Some(limit) = limit {
        programs.truncate(limit as usize);
    }
    let hide_genres = !larafin_media_source::csv(&q.fields).iter().any(|f| f.eq_ignore_ascii_case("Genres"));
    let view = ProgramView::of(server_id(), &programs, hide_genres).await?;
    Ok(Scoped(view, Page { items: programs.into_iter().map(ProgramResource).collect(), total_record_count, start_index: q.start_index, owner_id: None }))
}

/// `GET /live_tv/programs/{id}`: a programme, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn program(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<ProgramResource>>> {
    let user = who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(program) = Program::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(larafin_item_detail::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await?.into_inner()).into());
    };
    Ok(one_program(program, &user, server_id()).await?.into_response().into())
}
