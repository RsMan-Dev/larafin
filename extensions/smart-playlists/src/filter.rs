//! The selection without I/O: the items a list's rules keep, in its order, up to its limit.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::rules::{Def, Field, Kind, Matching, Op, Order, Rule, Sort};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Named {
    pub name: String,
}

#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    pub played: bool,
    pub play_count: f64,
    pub is_favorite: bool,
}

/// An item of the library as the rules read it, from Jellyfin's item JSON.
#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<Named>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub official_rating: Option<String>,
    pub production_year: Option<f64>,
    pub community_rating: Option<f64>,
    pub date_created: Option<String>,
    pub run_time_ticks: Option<f64>,
    pub user_data: UserData,
}

impl Candidate {
    fn number(&self, field: Field) -> Option<f64> {
        match field {
            Field::ProductionYear => self.production_year,
            Field::CommunityRating => self.community_rating,
            Field::PlayCount => Some(self.user_data.play_count),
            Field::RunTimeMinutes => self.run_time_ticks.map(|t| t / 600_000_000.0),
            Field::DateCreated => self.date_created.as_deref().and_then(day_of).map(|d| d as f64),
            _ => None,
        }
    }

    fn text(&self, field: Field) -> Option<&str> {
        match field {
            Field::Name => Some(&self.name),
            Field::OfficialRating => self.official_rating.as_deref(),
            Field::Album => self.album.as_deref(),
            _ => None,
        }
    }

    fn strings(&self, field: Field) -> Vec<&str> {
        let list = match field {
            Field::Genres => &self.genres,
            Field::Tags => &self.tags,
            Field::Artists => &self.artists,
            Field::Studios => return self.studios.iter().map(|s| s.name.as_str()).collect(),
            _ => return self.text(field).into_iter().collect(),
        };
        list.iter().map(String::as_str).collect()
    }

    fn flag(&self, field: Field) -> bool {
        match field {
            Field::IsPlayed => self.user_data.played,
            Field::IsFavorite => self.user_data.is_favorite,
            _ => false,
        }
    }
}

/// The day (days since 1970-01-01) of the `YYYY-MM-DD` that starts an ISO date.
pub fn day_of(iso: &str) -> Option<i64> {
    let mut parts = iso.get(..10)?.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// Howard Hinnant's count of days from the civil date, proleptic Gregorian.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Today, in days since 1970-01-01.
pub fn today() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86_400)
}

/// Whether one rule holds. A missing value fails every rule but the negative text and list ones.
fn holds(item: &Candidate, rule: &Rule, today: i64) -> bool {
    let field = rule.field;
    match field.kind() {
        Kind::Text | Kind::List => {
            let value = rule.value.to_lowercase();
            let values: Vec<String> = item.strings(field).iter().map(|s| s.to_lowercase()).collect();
            let any = |hit: &dyn Fn(&str) -> bool| values.iter().any(|s| hit(s.as_str()));
            match rule.op {
                Op::Equals => any(&|s| s == value),
                Op::NotEquals => !any(&|s| s == value),
                Op::Contains => any(&|s| s.contains(&value)),
                Op::NotContains => !any(&|s| s.contains(&value)),
                _ => false,
            }
        }
        Kind::Number => {
            let (Some(n), Ok(v)) = (item.number(field), rule.value.parse::<f64>()) else { return false };
            match rule.op {
                Op::Equals => n == v,
                Op::NotEquals => n != v,
                Op::Greater => n > v,
                Op::Less => n < v,
                _ => false,
            }
        }
        Kind::Flag => rule.op == Op::Equals && item.flag(field) == (rule.value == "true"),
        Kind::Date => match (item.number(field), rule.value.parse::<f64>()) {
            (Some(created), Ok(days)) => rule.op == Op::WithinDays && today as f64 - created <= days,
            _ => false,
        },
    }
}

fn keeps(item: &Candidate, def: &Def, today: i64) -> bool {
    if def.rules.is_empty() {
        return true;
    }
    let mut hits = def.rules.iter().map(|r| holds(item, r, today));
    match def.matching {
        Matching::All => hits.all(|h| h),
        Matching::Any => hits.any(|h| h),
    }
}

/// Missing values go last in either order; present ones compare with `cmp`, reversed when `desc`.
fn ordered<T>(a: Option<T>, b: Option<T>, desc: bool, cmp: impl Fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => if desc { cmp(&y, &x) } else { cmp(&x, &y) },
        (x, y) => x.is_none().cmp(&y.is_none()),
    }
}

fn order(a: &Candidate, b: &Candidate, sort: &Sort) -> Ordering {
    let desc = sort.order == Order::Desc;
    match sort.field.kind() {
        Kind::Text => ordered(a.text(sort.field).map(str::to_lowercase), b.text(sort.field).map(str::to_lowercase), desc, String::cmp),
        _ => ordered(a.number(sort.field), b.number(sort.field), desc, f64::total_cmp),
    }
}

/// The ids the list holds: kept by its rules, sorted, each once, at most its limit.
pub fn select(items: Vec<Candidate>, def: &Def, today: i64) -> Vec<String> {
    let mut kept: Vec<Candidate> = items.into_iter().filter(|c| keeps(c, def, today)).collect();
    kept.sort_by(|a, b| order(a, b, &def.sort).then_with(|| a.id.cmp(&b.id)));
    let mut seen = HashSet::new();
    kept.into_iter().map(|c| c.id).filter(|id| seen.insert(id.clone())).take(def.limit.unwrap_or(usize::MAX)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Media, Sort};

    fn item(json: &str) -> Candidate {
        serde_json::from_str(json).unwrap()
    }

    fn rule(field: Field, op: Op, value: &str) -> Rule {
        Rule { field, op, value: value.into() }
    }

    fn def(rules: Vec<Rule>, matching: Matching) -> Def {
        Def { id: "d".into(), name: "d".into(), media: Media::Movie, rules, matching, sort: Sort { field: Field::Name, order: Order::Asc }, limit: None }
    }

    fn keep(item: &Candidate, rule: Rule) -> bool {
        keeps(item, &def(vec![rule], Matching::All), 0)
    }

    const FILM: &str = r#"{"Id":"a","Name":"Alien","Genres":["Horror","Sci-Fi"],"Studios":[{"Name":"Fox"}],"ProductionYear":1979,"CommunityRating":8.1,"OfficialRating":"R","Album":"OST","RunTimeTicks":7200000000,"UserData":{"Played":true,"PlayCount":3,"IsFavorite":false}}"#;

    #[test]
    fn text_fields_match_by_equality_or_substring_without_case() {
        let f = item(FILM);
        assert!(keep(&f, rule(Field::Name, Op::Equals, "alien")));
        assert!(!keep(&f, rule(Field::Name, Op::NotEquals, "ALIEN")));
        assert!(keep(&f, rule(Field::Name, Op::Contains, "lie")));
        assert!(keep(&f, rule(Field::Name, Op::NotContains, "zzz")));
        assert!(keep(&f, rule(Field::OfficialRating, Op::Equals, "r")));
        assert!(!keep(&item("{}"), rule(Field::Album, Op::Equals, "x")));
        assert!(keep(&item("{}"), rule(Field::Album, Op::NotEquals, "x")));
    }

    #[test]
    fn list_fields_match_any_element() {
        let f = item(FILM);
        assert!(keep(&f, rule(Field::Genres, Op::Equals, "sci-fi")));
        assert!(!keep(&f, rule(Field::Genres, Op::Equals, "sci")));
        assert!(keep(&f, rule(Field::Genres, Op::Contains, "sci")));
        assert!(keep(&f, rule(Field::Studios, Op::Equals, "FOX")));
        assert!(keep(&f, rule(Field::Tags, Op::NotContains, "x")));
        assert!(!keep(&f, rule(Field::Genres, Op::NotContains, "horr")));
    }

    #[test]
    fn numbers_compare_and_a_missing_number_fails() {
        let f = item(FILM);
        assert!(keep(&f, rule(Field::ProductionYear, Op::Equals, "1979")));
        assert!(keep(&f, rule(Field::ProductionYear, Op::NotEquals, "1980")));
        assert!(keep(&f, rule(Field::CommunityRating, Op::Greater, "8")));
        assert!(!keep(&f, rule(Field::CommunityRating, Op::Less, "8")));
        assert!(keep(&f, rule(Field::RunTimeMinutes, Op::Equals, "12")));
        assert!(keep(&f, rule(Field::PlayCount, Op::Greater, "2")));
        assert!(!keep(&item("{}"), rule(Field::ProductionYear, Op::NotEquals, "1")));
    }

    #[test]
    fn flags_follow_user_data() {
        let f = item(FILM);
        assert!(keep(&f, rule(Field::IsPlayed, Op::Equals, "true")));
        assert!(keep(&f, rule(Field::IsFavorite, Op::Equals, "false")));
        assert!(!keep(&f, rule(Field::IsFavorite, Op::Equals, "true")));
    }

    #[test]
    fn within_days_counts_from_the_creation_day() {
        let f = item(r#"{"DateCreated":"2026-12-10T08:00:00.0000000Z"}"#);
        let today = day_of("2026-12-15").unwrap();
        let within = |days: &str| keeps(&f, &def(vec![rule(Field::DateCreated, Op::WithinDays, days)], Matching::All), today);
        assert!(within("5"));
        assert!(!within("4"));
        assert!(!keeps(&item("{}"), &def(vec![rule(Field::DateCreated, Op::WithinDays, "9")], Matching::All), today));
    }

    #[test]
    fn all_needs_every_rule_and_any_one() {
        let f = item(FILM);
        let rules = vec![rule(Field::Genres, Op::Equals, "Horror"), rule(Field::Name, Op::Equals, "Heat")];
        assert!(!keeps(&f, &def(rules.clone(), Matching::All), 0));
        assert!(keeps(&f, &def(rules, Matching::Any), 0));
        assert!(keeps(&f, &def(vec![], Matching::Any), 0));
    }

    #[test]
    fn sort_and_limit_pick_the_list() {
        let library = || {
            vec![
                item(r#"{"Id":"1","Name":"b","ProductionYear":2000}"#),
                item(r#"{"Id":"2","Name":"A","ProductionYear":1990}"#),
                item(r#"{"Id":"3","Name":"c","ProductionYear":2000}"#),
                item(r#"{"Id":"4","Name":"d"}"#),
            ]
        };
        let mut d = def(vec![], Matching::All);
        d.sort = Sort { field: Field::ProductionYear, order: Order::Desc };
        d.limit = Some(3);
        assert_eq!(select(library(), &d, 0), ["1", "3", "2"]);
        d.sort = Sort { field: Field::Name, order: Order::Asc };
        d.limit = None;
        assert_eq!(select(library(), &d, 0), ["2", "1", "3", "4"]);
    }

    #[test]
    fn missing_values_sort_last_in_both_orders() {
        let library = || vec![item(r#"{"Id":"1","Name":"x","ProductionYear":2000}"#), item(r#"{"Id":"2","Name":"x"}"#), item(r#"{"Id":"3","Name":"x","ProductionYear":1990}"#)];
        let mut d = def(vec![], Matching::All);
        d.sort = Sort { field: Field::ProductionYear, order: Order::Asc };
        assert_eq!(select(library(), &d, 0), ["3", "1", "2"]);
        d.sort = Sort { field: Field::ProductionYear, order: Order::Desc };
        assert_eq!(select(library(), &d, 0), ["1", "3", "2"]);
    }

    #[test]
    fn days_come_from_the_civil_date() {
        assert_eq!(day_of("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(day_of("2000-03-01"), Some(11_017));
        assert_eq!(day_of("2026-13-01"), None);
        assert_eq!(day_of("nope"), None);
    }
}
