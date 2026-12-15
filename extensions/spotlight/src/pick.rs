//! The titles the carousel features: movies and series with a backdrop, in the order asked for.

use serde_json::Value;

pub enum Order {
    /// Newest first, by DateCreated.
    Newest,
    /// The same shuffle of the titles for one seed.
    Seeded(u64),
    /// The order the server gave.
    Api,
}

pub fn pick(items: Vec<Value>, order: Order, count: usize, hide_played: bool) -> Vec<Value> {
    let mut items: Vec<Value> = items.into_iter().filter(|i| eligible(i, hide_played)).collect();
    match order {
        Order::Newest => items.sort_by(|a, b| text(b, "DateCreated").cmp(text(a, "DateCreated"))),
        Order::Seeded(seed) => {
            items.sort_by(|a, b| text(a, "Id").cmp(text(b, "Id")));
            shuffle(&mut items, seed);
        }
        Order::Api => {}
    }
    items.truncate(count);
    items
}

/// One seed per user and hour: the random pick changes with the hour, not with each visit.
pub fn hourly_seed(user: &str, now: u64) -> u64 {
    let hash = user.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    hash ^ (now / 3600).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

pub fn eligible(item: &Value, hide_played: bool) -> bool {
    matches!(text(item, "Type"), "Movie" | "Series")
        && item["BackdropImageTags"].as_array().is_some_and(|tags| !tags.is_empty())
        && !(hide_played && item["UserData"]["Played"].as_bool() == Some(true))
}

fn text<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or_default()
}

fn shuffle(items: &mut [Value], seed: u64) {
    let mut state = seed;
    for i in (1..items.len()).rev() {
        let j = (next(&mut state) % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

/// splitmix64.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(id: &str, kind: &str, created: &str, played: bool) -> Value {
        json!({"Id": id, "Type": kind, "DateCreated": created, "BackdropImageTags": ["tag"], "UserData": {"Played": played}})
    }

    fn ids(items: Vec<Value>) -> Vec<String> {
        items.into_iter().map(|i| i["Id"].as_str().unwrap_or_default().to_owned()).collect()
    }

    #[test]
    fn keeps_movies_and_series_with_a_backdrop() {
        let mut no_backdrop = item("c", "Movie", "", false);
        no_backdrop["BackdropImageTags"] = json!([]);
        let items = vec![item("a", "Movie", "", false), item("b", "Episode", "", false), no_backdrop, item("d", "Series", "", false)];
        assert_eq!(ids(pick(items, Order::Api, 10, false)), ["a", "d"]);
    }

    #[test]
    fn played_titles_leave_only_when_hidden() {
        let items = || vec![item("a", "Movie", "", true), item("b", "Movie", "", false)];
        assert_eq!(ids(pick(items(), Order::Api, 10, true)), ["b"]);
        assert_eq!(ids(pick(items(), Order::Api, 10, false)), ["a", "b"]);
    }

    #[test]
    fn newest_first_up_to_count() {
        let items = vec![item("a", "Movie", "2026-01-01", false), item("b", "Movie", "2026-03-01", false), item("c", "Series", "2026-02-01", false)];
        assert_eq!(ids(pick(items, Order::Newest, 2, false)), ["b", "c"]);
    }

    #[test]
    fn seeded_order_follows_the_hour() {
        let items = || (0..12).map(|n| item(&format!("{n:02}"), "Movie", "", false)).collect::<Vec<_>>();
        let at = |now| ids(pick(items(), Order::Seeded(hourly_seed("user", now)), 12, false));
        assert_eq!(at(3600 * 5), at(3600 * 5 + 3599));
        assert_ne!(at(3600 * 5), at(3600 * 6));
        assert_ne!(hourly_seed("user", 3600 * 5), hourly_seed("other", 3600 * 5));
    }
}
