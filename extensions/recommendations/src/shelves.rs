//! The home's shelves: each line of the admin's list makes some, filled by weighted sampling that stays the
//! same all day, kept diverse, then ordered by relevance with the library's own shelves and cut into pages.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::model::{Item, Profile};
use crate::tmdb::{Source, Tmdb, fuse};

const SIZE: usize = 20;
const MIN: usize = 6;
const POOL: usize = 60;
/// `*` as a count: every subject the user likes, up to this many shelves.
const MANY: usize = 50;
/// What a shelf already on the page of the same kind costs the next one, so kinds alternate.
const SAME_KIND: f64 = 0.15;
/// A title appears at most this often over all pages, and once per page.
const REPEATS: u8 = 2;

/// The admin's own text, or a key of the extension's translations with its parameters, which the client fills in.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(untagged)]
pub enum Title {
    Text(String),
    Key { key: String, params: Value },
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Shelf {
    pub key: String,
    pub title: Title,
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
    /// Unseen titles by trait (`g:Horreur`, `d:1990`), so a shelf per subject costs its titles, not the library.
    pub index: HashMap<String, Vec<usize>>,
}

/// The unseen titles of each trait.
pub fn index(items: &[Item]) -> HashMap<String, Vec<usize>> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, item) in items.iter().enumerate().filter(|(_, i)| i.fresh) {
        for f in &item.features {
            index.entry(f.clone()).or_default().push(n);
        }
    }
    index
}

/// The subjects a repeated kind is about: its trait prefix and the key of its default title.
fn subject(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "genre" => ("g:", "shelf.genre"),
        "person" => ("p:", "shelf.person"),
        "studio" => ("s:", "shelf.studio"),
        "tag" => ("t:", "shelf.tag"),
        "decade" => ("d:", "shelf.decade"),
        _ => return None,
    })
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
        // Each candidate's closeness to the titles chosen so far, updated with the last one only.
        let mut near = vec![0.0; noisy.len()];
        while chosen.len() < SIZE && !noisy.is_empty() {
            let gain = |k: usize| noisy[k].1 - self.diversity * near[k];
            let best = (0..noisy.len()).max_by(|&a, &b| gain(a).total_cmp(&gain(b))).unwrap_or(0);
            let pick = noisy.swap_remove(best).0;
            near.swap_remove(best);
            for (k, &(i, _)) in noisy.iter().enumerate() {
                near[k] = f64::max(near[k], self.profile.similarity(i, pick));
            }
            chosen.push(pick);
        }
        chosen
    }

    fn shelf(&mut self, key: String, title: Title, pool: Vec<(usize, f64)>) -> Option<Shelf> {
        let picked = self.pick(pool);
        (picked.len() >= MIN).then(|| Shelf { key, title, items: Vec::new(), picked, score: 0.0 })
    }

    fn scored(&self, keep: impl Fn(&Item) -> bool) -> Vec<(usize, f64)> {
        self.fresh().filter(|&i| keep(&self.items[i])).map(|i| (i, self.scores[i])).collect()
    }

    /// The unseen titles having every one of `features`, with their relevance.
    fn having(&self, features: &[&str]) -> Vec<(usize, f64)> {
        let Some((first, rest)) = features.split_first() else { return Vec::new() };
        let all = self.index.get(*first).map_or(&[][..], Vec::as_slice);
        all.iter().filter(|&&i| rest.iter().all(|f| self.items[i].features.iter().any(|g| g == f))).map(|&i| (i, self.scores[i])).collect()
    }

    /// The shelves one line makes; `count` how many for lines about a subject (genres, people, watched titles).
    pub fn line(&mut self, line: &Line) -> Vec<Shelf> {
        let first = line.args.first().map(String::as_str);
        let count = if first == Some("*") { MANY } else { first.and_then(|a| a.parse::<usize>().ok()).map_or(0, |n| n.min(MANY)) };
        let count = if first.is_some() { count } else { match line.kind.as_str() {
            "because" => 3,
            "genre" => 2,
            _ => 1,
        } };
        // The admin's line title (`{}` the subject) when it has one, else the key with its parameters.
        let titled = |key: &str, params: Value, subject: &str| match &line.title {
            Some(t) => Title::Text(t.replace("{}", subject)),
            None => Title::Key { key: key.into(), params },
        };
        let simple = |b: &mut Self, key: &str, title: &str, keep: &dyn Fn(&Item) -> bool| {
            let pool = b.scored(keep);
            b.shelf(key.into(), titled(title, json!({}), ""), pool).into_iter().collect()
        };
        match line.kind.as_str() {
            "for-you" => simple(self, "for-you", "shelf.forYou", &|_| true),
            "gems" => simple(self, "gems", "shelf.gems", &|i| i.rating.is_some_and(|r| r >= 7.0) && i.added_days > 180.0),
            "short" => simple(self, "short", "shelf.short", &|i| !i.series && i.minutes > 0.0 && i.minutes <= 100.0),
            "start" => simple(self, "start", "shelf.start", &|i| i.series),
            "movies" => simple(self, "movies", "shelf.movies", &|i| !i.series),
            "new" => simple(self, "new", "shelf.new", &|i| i.added_days <= 30.0),
            kind if subject(kind).is_some() => {
                let (prefix, key) = subject(kind).unwrap_or_default();
                let mut out = Vec::new();
                for (subject, _) in self.profile.top(prefix) {
                    if out.len() == count {
                        break;
                    }
                    let pool = self.having(&[&format!("{prefix}{subject}")]);
                    let title = titled(key, json!({ "subject": subject }), &subject);
                    out.extend(self.shelf(format!("{kind}:{subject}"), title, pool));
                }
                out
            }
            // A liked genre in a liked decade, the strongest pairs first.
            "combo" => {
                let (genres, decades) = (self.profile.top("g:"), self.profile.top("d:"));
                let mut pairs: Vec<(&str, &str, f64)> = genres.iter().take(8).flat_map(|(g, a)| decades.iter().take(5).map(move |(d, b)| (g.as_str(), d.as_str(), a * b))).collect();
                pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
                let mut out = Vec::new();
                for (genre, decade, _) in pairs {
                    if out.len() == count {
                        break;
                    }
                    let pool = self.having(&[&format!("d:{decade}"), &format!("g:{genre}")]);
                    let subject = format!("{genre} {decade}");
                    out.extend(self.shelf(format!("combo:{genre}:{decade}"), titled("shelf.combo", json!({ "genre": genre, "decade": decade }), &subject), pool));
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
                            (i, self.profile.similarity(a, i) + 0.8 * rec + 0.2 * self.scores[i])
                        })
                        .collect();
                    let title = titled("shelf.because", json!({ "subject": anchor.name }), &anchor.name);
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
                let key = if sources.iter().all(|s| !services.contains(&s.name.as_str())) { "shelf.popular" } else { "shelf.sources" };
                self.shelf(format!("popular:{}", line.args.join(",")), titled(key, json!({ "sources": names }), ""), pool).into_iter().collect()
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

fn kind(shelf: &Shelf) -> &str {
    shelf.key.split(':').next().unwrap_or_default()
}

/// Orders the shelves by relevance, kinds alternating within a page, and cuts them into pages of `per_page`;
/// a title shows once per page and twice at most in all.
pub fn pages(mut shelves: Vec<Shelf>, items: &[Item], per_page: usize) -> Vec<Vec<Shelf>> {
    let mut pages: Vec<Vec<Shelf>> = Vec::new();
    let mut used: HashSet<usize> = HashSet::new();
    let mut shown: HashMap<usize, u8> = HashMap::new();
    while !shelves.is_empty() {
        if pages.last().is_none_or(|p| p.len() >= per_page.max(1)) {
            pages.push(Vec::new());
            used.clear();
        }
        let page = pages.last().map_or(&[][..], Vec::as_slice);
        let value = |s: &Shelf| s.score - SAME_KIND * page.iter().filter(|p| kind(p) == kind(s)).count() as f64;
        let best = (0..shelves.len()).max_by(|&a, &b| value(&shelves[a]).total_cmp(&value(&shelves[b]))).unwrap_or(0);
        let mut shelf = shelves.swap_remove(best);
        if !shelf.picked.is_empty() {
            shelf.picked.retain(|i| shown.get(i).copied().unwrap_or(0) < REPEATS && used.insert(*i));
            if shelf.picked.len() < MIN {
                continue;
            }
            shelf.picked.iter().for_each(|&i| *shown.entry(i).or_default() += 1);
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
    }

    use crate::model::{Dto, Weights};

    /// Unseen titles over 4 genres and 2 decades, a watched one liking each genre.
    fn library() -> Vec<Item> {
        let mut items = Vec::new();
        for n in 0..80 {
            let genre = ["Horreur", "Comédie", "Drame", "Western"][n % 4];
            let dto = Dto { id: format!("{n}"), name: format!("{n}"), kind: "Movie".into(), genres: vec![genre.into()], production_year: Some(if n % 8 < 4 { 1990 } else { 2010 }), ..Dto::default() };
            items.push(Item { taste: if n < 8 { 1.0 } else { 0.0 }, fresh: n >= 8, ..Item::from(dto, 20_000.0, &HashSet::new()) });
        }
        items
    }

    fn built(items: &[Item], profile: &Profile, text: &str) -> Vec<Shelf> {
        let tmdb = Tmdb { key: String::new(), region: String::new(), language: String::new(), day: 0, down: Default::default() };
        let mut b = Builder { items, profile, tmdb: &tmdb, scores: vec![0.0; items.len()], rng: Rng::seeded("t"), temperature: 0.0, diversity: 0.3, index: index(items) };
        lines(text).iter().flat_map(|l| b.line(l)).collect()
    }

    #[test]
    fn a_star_makes_a_shelf_per_liked_subject() {
        let items = library();
        let profile = Profile::new(&items, &Weights::default());
        let keys: Vec<String> = built(&items, &profile, "genre *\ncombo 1\nstudio 2").into_iter().map(|s| s.key).collect();
        assert_eq!(keys.iter().filter(|k| k.starts_with("genre:")).count(), 4);
        assert_eq!(keys.iter().filter(|k| k.starts_with("combo:")).count(), 1);
        assert!(keys.iter().all(|k| !k.starts_with("studio:")), "no studio, no studio shelf");
    }

    #[test]
    fn titles_are_keys_unless_the_admin_wrote_one() {
        let items = library();
        let profile = Profile::new(&items, &Weights::default());
        let shelves = built(&items, &profile, "genre 1\ngenre 1 | Envie de {} ?");
        assert!(matches!(&shelves[0].title, Title::Key { key, .. } if key == "shelf.genre"));
        assert!(matches!(&shelves[1].title, Title::Text(text) if text.starts_with("Envie de ") && text.ends_with(" ?")));
    }

    #[test]
    fn pages_alternate_kinds_and_limit_repeats() {
        let items = library();
        let profile = Profile::new(&items, &Weights::default());
        let mut shelves = built(&items, &profile, "genre *\ncombo *\nfor-you\nmovies");
        shelves.iter_mut().for_each(|s| s.score = if s.key.starts_with("genre") { 1.0 } else { 0.9 });
        let pages = pages(shelves, &items, 3);
        assert_ne!(kind(&pages[0][0]), kind(&pages[0][1]), "a genre shelf then another kind");
        let mut count: HashMap<&str, usize> = HashMap::new();
        for page in &pages {
            let ids: Vec<&String> = page.iter().flat_map(|s| &s.items).collect();
            assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len(), "once per page");
            ids.iter().for_each(|id| *count.entry(id.as_str()).or_default() += 1);
        }
        assert!(count.values().all(|&c| c <= REPEATS as usize));
    }

    #[test]
    fn the_same_seed_draws_the_same_numbers() {
        let (mut a, mut b) = (Rng::seeded("u2024"), Rng::seeded("u2024"));
        assert_eq!(a.unit(), b.unit());
        assert!((0.0..1.0).contains(&Rng::seeded("x").unit()));
    }
}
