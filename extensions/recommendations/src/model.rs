//! The library as the user sees it, their taste profile, and the relevance of each unseen title.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Dto {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<Named>,
    pub people: Vec<Person>,
    pub production_year: Option<i32>,
    pub run_time_ticks: Option<i64>,
    pub date_created: Option<String>,
    pub community_rating: Option<f64>,
    pub provider_ids: HashMap<String, String>,
    pub user_data: Option<UserData>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Named {
    pub name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Person {
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    pub played: bool,
    pub is_favorite: bool,
    pub play_count: u32,
    pub playback_position_ticks: i64,
    pub played_percentage: Option<f64>,
    pub last_played_date: Option<String>,
}

/// A title reduced to what scoring reads.
pub struct Item {
    pub id: String,
    pub name: String,
    pub series: bool,
    pub tmdb: Option<String>,
    pub features: Vec<String>,
    pub minutes: f64,
    pub added_days: f64,
    pub rating: Option<f64>,
    /// How much the user's history says they liked it: positive watched, negative abandoned, 0 untouched.
    pub taste: f64,
    pub last_days: f64,
    /// Neither watched nor started: may be recommended.
    pub fresh: bool,
}

/// What each kind of trait weighs in the profile.
#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Weights {
    pub genre: f64,
    pub tag: f64,
    pub person: f64,
    pub studio: f64,
    pub decade: f64,
    pub affinity: f64,
    pub quality: f64,
    pub recency: f64,
    pub popularity: f64,
    pub fatigue: f64,
    pub half_life: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Weights { genre: 1.0, tag: 0.5, person: 0.7, studio: 0.3, decade: 0.3, affinity: 1.0, quality: 0.3, recency: 0.3, popularity: 0.4, fatigue: 0.3, half_life: 90.0 }
    }
}

impl Weights {
    fn of(&self, feature: &str) -> f64 {
        match feature.split_once(':').map(|(k, _)| k) {
            Some("g") => self.genre,
            Some("t") => self.tag,
            Some("p") => self.person,
            Some("s") => self.studio,
            _ => self.decade,
        }
    }
}

/// Days since an ISO date (`2024-05-01T…`), from `today` in days since 1970.
pub fn days_since(date: Option<&str>, today: f64) -> Option<f64> {
    let d = date?;
    let (y, m, day) = (d.get(0..4)?.parse::<i64>().ok()?, d.get(5..7)?.parse::<i64>().ok()?, d.get(8..10)?.parse::<i64>().ok()?);
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some((today - days as f64).max(0.0))
}

impl Item {
    pub fn from(dto: Dto, today: f64, hidden: &HashSet<String>) -> Item {
        let ud = dto.user_data.unwrap_or_default();
        let minutes = dto.run_time_ticks.unwrap_or(0) as f64 / 600_000_000.0;
        let progress = match ud.played_percentage {
            Some(p) => p / 100.0,
            None if minutes > 0.0 => ud.playback_position_ticks as f64 / 600_000_000.0 / minutes,
            None => 0.0,
        };
        let last_days = days_since(ud.last_played_date.as_deref(), today).unwrap_or(30.0);
        let mut taste = if ud.played {
            1.0 + 0.25 * f64::from(ud.play_count.saturating_sub(1).min(2))
        } else if progress >= 0.2 {
            progress
        } else if progress > 0.0 && last_days > 14.0 {
            -0.5
        } else {
            0.0
        };
        if ud.is_favorite {
            taste += 1.0;
        }
        if hidden.contains(&dto.id) {
            taste = -1.0;
        }
        let actors = dto.people.iter().filter(|p| p.kind == "Actor").take(6);
        let directors = dto.people.iter().filter(|p| p.kind == "Director");
        let people: Vec<String> = actors.chain(directors).map(|p| p.name.clone()).collect();
        let mut features: Vec<String> = dto.genres.iter().map(|g| format!("g:{g}")).collect();
        features.extend(dto.tags.iter().filter(|t| !technical(t)).take(10).map(|t| format!("t:{t}")));
        features.extend(people.iter().map(|p| format!("p:{p}")));
        features.extend(dto.studios.iter().take(2).map(|s| format!("s:{}", s.name)));
        features.extend(dto.production_year.map(|y| format!("d:{}", y / 10 * 10)));
        features.sort();
        features.dedup();
        Item {
            fresh: !ud.played && progress == 0.0 && !hidden.contains(&dto.id),
            tmdb: dto.provider_ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("tmdb")).map(|(_, v)| format!("{}{v}", if dto.kind == "Series" { 't' } else { 'm' })),
            series: dto.kind == "Series",
            added_days: days_since(dto.date_created.as_deref(), today).unwrap_or(365.0),
            rating: dto.community_rating,
            id: dto.id,
            name: dto.name,
            features,
            minutes,
            taste,
            last_days,
        }
    }
}

/// The user's taste: each trait's weight, rare traits counting more than common ones.
pub struct Profile {
    pub idf: HashMap<String, f64>,
    pub taste: HashMap<String, f64>,
    weights: Weights,
    /// Each item's traits as (trait number, weight), sorted by number, in the items' order.
    vectors: Vec<Vec<(u32, f64)>>,
    norms: Vec<f64>,
}

impl Profile {
    pub fn new(items: &[Item], weights: &Weights) -> Profile {
        let mut df: HashMap<&str, f64> = HashMap::new();
        for f in items.iter().flat_map(|i| &i.features) {
            *df.entry(f).or_default() += 1.0;
        }
        let n = items.len() as f64;
        let idf: HashMap<String, f64> = df.into_iter().map(|(f, c)| (f.to_owned(), (1.0 + n / c).ln())).collect();
        let mut taste: HashMap<String, f64> = HashMap::new();
        for item in items.iter().filter(|i| i.taste != 0.0) {
            let decay = 0.5f64.powf(item.last_days / weights.half_life.max(1.0));
            for f in &item.features {
                *taste.entry(f.clone()).or_default() += item.taste * decay * weights.of(f) * idf[f];
            }
        }
        let norm = taste.values().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
        taste.values_mut().for_each(|v| *v /= norm);
        let mut profile = Profile { idf, taste, weights: weights.clone(), vectors: Vec::new(), norms: Vec::new() };
        let mut numbers: HashMap<&str, u32> = HashMap::new();
        for item in items {
            let mut vector: Vec<(u32, f64)> = item.features.iter().map(|f| {
                let next = numbers.len() as u32;
                (*numbers.entry(f).or_insert(next), profile.weight(f))
            }).collect();
            vector.sort_unstable_by_key(|v| v.0);
            profile.norms.push(vector.iter().map(|v| v.1 * v.1).sum::<f64>().sqrt().max(1e-9));
            profile.vectors.push(vector);
        }
        profile
    }

    fn weight(&self, feature: &str) -> f64 {
        self.weights.of(feature) * self.idf.get(feature).copied().unwrap_or(0.0)
    }

    /// Cosine of the item against the profile, -1 to 1; 0 without history.
    pub fn affinity(&self, item: &Item) -> f64 {
        let vector = item.features.iter().map(|f| (self.taste.get(f).copied().unwrap_or(0.0), self.weights.of(f) * self.idf[f]));
        let (dot, norm) = vector.fold((0.0, 0.0), |(d, n), (t, w)| (d + t * w, n + w * w));
        dot / norm.sqrt().max(1e-9)
    }

    /// Cosine between the items at `a` and `b` of the list the profile was made from, for "because you
    /// watched" and diversity: one merge of two sorted number lists.
    pub fn similarity(&self, a: usize, b: usize) -> f64 {
        let (u, v) = (&self.vectors[a], &self.vectors[b]);
        let (mut x, mut y, mut dot) = (0, 0, 0.0);
        while x < u.len() && y < v.len() {
            match u[x].0.cmp(&v[y].0) {
                std::cmp::Ordering::Less => x += 1,
                std::cmp::Ordering::Greater => y += 1,
                std::cmp::Ordering::Equal => {
                    dot += u[x].1 * v[y].1;
                    (x, y) = (x + 1, y + 1);
                }
            }
        }
        dot / (self.norms[a] * self.norms[b])
    }

    /// The traits of one kind (`g:`, `p:`) the user likes most, strongest first.
    pub fn top(&self, prefix: &str) -> Vec<(String, f64)> {
        let mut found: Vec<(String, f64)> = self.taste.iter().filter(|(f, v)| f.starts_with(prefix) && **v > 0.0).map(|(f, v)| (f[prefix.len()..].to_owned(), *v)).collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        found
    }

    /// The relevance of an unseen title: taste, quality, newness, outside popularity, minus how often it was ignored.
    pub fn score(&self, item: &Item, popularity: f64, shown: u32) -> f64 {
        let w = &self.weights;
        let quality = item.rating.map_or(0.0, |r| ((r - 6.0) / 4.0).clamp(-1.0, 1.0));
        let recency = (-item.added_days / 30.0).exp();
        let fatigue = f64::from(shown.min(10)) / 10.0;
        w.affinity * self.affinity(item) + w.quality * quality + w.recency * recency + w.popularity * popularity - w.fatigue * fatigue
    }
}

/// TMDB keywords about the file, not the story (`aftercreditsstinger`, `post-credits scene`...): no shelf is about them.
fn technical(tag: &str) -> bool {
    let key: String = tag.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    ["stinger", "creditsscene", "postcredit", "midcredit"].iter().any(|word| key.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_scenes_are_technical_tags() {
        assert!(technical("aftercreditsstinger"));
        assert!(technical("Post-Credits Scene"));
        assert!(!technical("heist"));
    }

    fn item(id: &str, genres: &[&str], taste: f64) -> Item {
        let dto = Dto { id: id.into(), name: id.into(), kind: "Movie".into(), genres: genres.iter().map(|g| g.to_string()).collect(), ..Dto::default() };
        Item { taste, ..Item::from(dto, 20_000.0, &HashSet::new()) }
    }

    #[test]
    fn dates_count_days() {
        assert_eq!(days_since(Some("1970-01-11T00:00:00Z"), 10.0), Some(0.0));
        assert_eq!(days_since(Some("2000-03-01"), 11_018.0), Some(1.0));
        assert_eq!(days_since(Some("bad"), 1.0), None);
    }

    #[test]
    fn liked_traits_raise_alike_titles() {
        let items = vec![item("a", &["Horreur"], 1.0), item("b", &["Horreur"], 0.0), item("c", &["Comédie"], 0.0), item("d", &["Comédie"], -0.5)];
        let profile = Profile::new(&items, &Weights::default());
        assert!(profile.affinity(&items[1]) > 0.5 && profile.affinity(&items[2]) < 0.0);
        assert_eq!(profile.top("g:")[0].0, "Horreur");
        assert!(profile.similarity(0, 1) > 0.99 && profile.similarity(0, 2) == 0.0);
    }
}
