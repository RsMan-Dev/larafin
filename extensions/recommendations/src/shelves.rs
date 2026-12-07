//! The home's shelves: each line of the admin's list makes some, filled by weighted sampling that stays the
//! same all day, kept diverse, then ordered by relevance with the library's own shelves and cut into pages.

use std::collections::{HashMap, HashSet};

use crate::model::{Item, Profile};
use crate::tmdb::{Source, Tmdb, fuse};

const SIZE: usize = 20;
const MIN: usize = 6;
const POOL: usize = 60;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Shelf {
    pub key: String,
    pub title: String,
    /// Item ids; empty for a shelf of the app itself, which the client draws.
    pub items: Vec<String>,
    #[serde(skip)]
    pub picked: Vec<usize>,
    #[serde(skip)]
    pub score: f64,
}

/// One line of the shelf list: `kind args… | title`.
pub struct Line {
    pub kind: String,
    pub args: Vec<String>,
    pub title: Option<String>,
}

pub fn lines(text: &str) -> Vec<Line> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (spec, title) = l.split_once('|').map_or((l, None), |(s, t)| (s, Some(t.trim().to_owned())));
            let mut words = spec.split_whitespace().map(str::to_owned);
            Line { kind: words.next().unwrap_or_default().to_lowercase(), args: words.collect(), title: title.filter(|t| !t.is_empty()) }
        })
        .collect()
}

/// SplitMix64: the same seed gives the same shelves all day.
pub struct Rng(pub u64);

impl Rng {
    pub fn seeded(text: &str) -> Rng {
        Rng(text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)))
    }

    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn gumbel(&mut self) -> f64 {
        -(-self.unit().max(1e-12).ln()).ln()
    }
}

pub struct Builder<'a> {
    pub items: &'a [Item],
    pub profile: &'a Profile,
    pub tmdb: &'a Tmdb,
    /// Each item's relevance, seen ones included (for the library's own shelves).
    pub scores: Vec<f64>,
    pub rng: Rng,
    pub temperature: f64,
    pub diversity: f64,
}

impl Builder<'_> {
    fn fresh(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.items.len()).filter(|&i| self.items[i].fresh)
    }

    /// Up to 20 of the pool: sampled by value with Gumbel noise, each pick kept away from the ones before (MMR).
    fn pick(&mut self, mut pool: Vec<(usize, f64)>) -> Vec<usize> {
        pool.sort_by(|a, b| b.1.total_cmp(&a.1));
        pool.truncate(POOL);
        let mut noisy: Vec<(usize, f64)> = pool.into_iter().map(|(i, v)| (i, v + self.temperature * self.rng.gumbel())).collect();
        let mut chosen: Vec<usize> = Vec::new();
        while chosen.len() < SIZE && !noisy.is_empty() {
            let gain = |&(i, v): &(usize, f64)| {
                let near = chosen.iter().map(|&c| self.profile.similarity(&self.items[i], &self.items[c])).fold(0.0, f64::max);
                v - self.diversity * near
            };
            let best = (0..noisy.len()).max_by(|&a, &b| gain(&noisy[a]).total_cmp(&gain(&noisy[b]))).unwrap_or(0);
            chosen.push(noisy.swap_remove(best).0);
        }
        chosen
    }

    fn shelf(&mut self, key: String, title: String, pool: Vec<(usize, f64)>) -> Option<Shelf> {
        let picked = self.pick(pool);
        (picked.len() >= MIN).then(|| Shelf { key, title, items: Vec::new(), picked, score: 0.0 })
    }

    fn scored(&self, keep: impl Fn(&Item) -> bool) -> Vec<(usize, f64)> {
        self.fresh().filter(|&i| keep(&self.items[i])).map(|i| (i, self.scores[i])).collect()
    }

    /// The shelves one line makes; `count` how many for lines about a subject (genres, people, watched titles).
    pub fn line(&mut self, line: &Line) -> Vec<Shelf> {
        let count = line.args.first().and_then(|a| a.parse::<usize>().ok()).unwrap_or(match line.kind.as_str() {
            "because" => 3,
            "genre" => 2,
            _ => 1,
        });
        let titled = |default: String, subject: &str| line.title.as_ref().map_or(default, |t| t.replace("{}", subject));
        let simple = |b: &mut Self, key: &str, title: &str, keep: &dyn Fn(&Item) -> bool| {
            let pool = b.scored(keep);
            b.shelf(key.into(), titled(title.into(), ""), pool).into_iter().collect()
        };
        match line.kind.as_str() {
            "for-you" => simple(self, "for-you", "Recommandé pour vous", &|_| true),
            "gems" => simple(self, "gems", "Pépites oubliées", &|i| i.rating.is_some_and(|r| r >= 7.0) && i.added_days > 180.0),
            "short" => simple(self, "short", "Moins de 1 h 40", &|i| !i.series && i.minutes > 0.0 && i.minutes <= 100.0),
            "start" => simple(self, "start", "Séries à commencer", &|i| i.series),
            "movies" => simple(self, "movies", "Films pour vous", &|i| !i.series),
            "new" => simple(self, "new", "Nouveautés pour vous", &|i| i.added_days <= 30.0),
            "genre" | "person" => {
                let (prefix, default) = if line.kind == "genre" { ("g:", "Parce que vous aimez : {}") } else { ("p:", "Avec {}") };
                let mut out = Vec::new();
                for (subject, _) in self.profile.top(prefix) {
                    if out.len() == count {
                        break;
                    }
                    let feature = format!("{prefix}{subject}");
                    let pool = self.scored(|i| i.features.contains(&feature));
                    let title = titled(default.replace("{}", &subject), &subject);
                    out.extend(self.shelf(format!("{}:{subject}", line.kind), title, pool));
                }
                out
            }
            "because" => {
                let items = self.items;
                let mut anchors: Vec<usize> = (0..items.len()).filter(|&i| items[i].taste > 0.0).collect();
                anchors.sort_by(|&a, &b| items[a].last_days.total_cmp(&items[b].last_days));
                let mut out = Vec::new();
                for &a in anchors.iter().take(count) {
                    let anchor = &items[a];
                    let recs = anchor.tmdb.as_deref().map(|t| self.tmdb.recommended(t)).unwrap_or_default();
                    let rank: HashMap<&str, usize> = recs.iter().enumerate().map(|(r, id)| (id.as_str(), r)).collect();
                    let pool = self
                        .fresh()
                        .map(|i| {
                            let it = &items[i];
                            let rec = it.tmdb.as_deref().and_then(|t| rank.get(t)).map_or(0.0, |&r| 1.0 / (1.0 + r as f64 / 10.0));
                            (i, self.profile.similarity(anchor, it) + 0.8 * rec + 0.2 * self.scores[i])
                        })
                        .collect();
                    let title = titled(format!("Parce que vous avez regardé {}", anchor.name), &anchor.name);
                    out.extend(self.shelf(format!("because:{}", anchor.id), title, pool));
                }
                out
            }
            "popular" => {
                let sources: Vec<Source> = if line.args.is_empty() { vec![Source::parse("trending")] } else { line.args.iter().map(|a| Source::parse(a)).collect() };
                let fused = fuse(&sources.iter().map(|s| (self.tmdb.ranked(s), s.weight)).collect::<Vec<_>>());
                let pool = self.fresh().filter_map(|i| Some((i, fused.get(self.items[i].tmdb.as_deref()?)? + 0.3 * self.scores[i]))).collect();
                let services = ["trending", "popular", "top"];
                let names: Vec<String> = sources.iter().map(Source::label).collect();
                let default = if sources.iter().all(|s| !services.contains(&s.name.as_str())) { format!("Populaire sur {}", join(&names)) } else { names.join(" · ") };
                self.shelf(format!("popular:{}", line.args.join(",")), titled(default, ""), pool).into_iter().collect()
            }
            other => {
                larafin_sdk::host::log(larafin_sdk::LogLevel::Warn, &format!("unknown shelf kind {other}"));
                Vec::new()
            }
        }
    }

    /// Relevance of a shelf: the mean of its five best, plus noise so the order changes from day to day.
    pub fn rank(&mut self, picked: &[usize]) -> f64 {
        let mut best: Vec<f64> = picked.iter().map(|&i| self.scores[i]).collect();
        best.sort_by(|a, b| b.total_cmp(a));
        let top = &best[..best.len().min(5)];
        top.iter().sum::<f64>() / top.len().max(1) as f64 + 0.5 * self.temperature * self.rng.gumbel()
    }
}

fn join(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} et {last}", rest.join(", ")),
    }
}

/// Orders the shelves by relevance and cuts them into pages of `per_page`, a title shown once per page.
pub fn pages(mut shelves: Vec<Shelf>, items: &[Item], per_page: usize) -> Vec<Vec<Shelf>> {
    shelves.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut pages: Vec<Vec<Shelf>> = Vec::new();
    let mut used: HashSet<usize> = HashSet::new();
    for mut shelf in shelves {
        if pages.last().is_none_or(|p| p.len() >= per_page.max(1)) {
            pages.push(Vec::new());
            used.clear();
        }
        if !shelf.picked.is_empty() {
            shelf.picked.retain(|i| used.insert(*i));
            if shelf.picked.len() < MIN {
                continue;
            }
            shelf.items = shelf.picked.iter().map(|&i| items[i].id.clone()).collect();
        }
        if let Some(page) = pages.last_mut() {
            page.push(shelf);
        }
    }
    pages.retain(|p| !p.is_empty());
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_read_kind_count_and_title() {
        let l = lines("# comment\n\ngenre 3 | Envie de {} ?\npopular netflix prime*2\n");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].kind.as_str(), l[0].args.clone(), l[0].title.as_deref()), ("genre", vec!["3".to_owned()], Some("Envie de {} ?")));
        assert_eq!(l[1].args, vec!["netflix", "prime*2"]);
        assert_eq!(join(&["A".into(), "B".into(), "C".into()]), "A, B et C");
    }

    #[test]
    fn the_same_seed_draws_the_same_numbers() {
        let (mut a, mut b) = (Rng::seeded("u2024"), Rng::seeded("u2024"));
        assert_eq!(a.unit(), b.unit());
        assert!((0.0..1.0).contains(&Rng::seeded("x").unit()));
    }
}
