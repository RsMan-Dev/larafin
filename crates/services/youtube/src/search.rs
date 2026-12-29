//! The trailer YouTube's search finds for an item TMDB has none for: searched once in the background, and kept.

use std::time::Duration;

use super::innertube;
use super::youtube::{RETRY, YouTube, fresh, valid};

/// A search yt-dlp could not run (rate limit, network) is tried again within the hour.
const SEARCH_ERROR_RETRY: Duration = Duration::from_secs(3_600);

/// What YouTube's search gave for an item: a trailer's key, nothing yet, or nothing that fits.
pub enum Found {
    Key(String),
    Coming,
    Missing,
}

/// Frees its search's place when the search ends, even by a panic.
struct Running(YouTube, String);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.state.running.lock().unwrap().remove(&self.1);
    }
}

impl YouTube {
    /// A trailer YouTube's search finds for an item TMDB has none for: searched once in the background, kept, and tried again
    /// after a day when nothing fitted. `titles` are the item's names, `query` what follows the first in the search.
    pub async fn search(&self, item: &str, titles: Vec<String>, query: String) -> Found {
        let dir = self.dir().join("search");
        let file = dir.join(item);
        if let Ok(meta) = tokio::fs::metadata(&file).await {
            let key = tokio::fs::read_to_string(&file).await.unwrap_or_default();
            if valid(key.trim()) {
                return Found::Key(key.trim().to_owned());
            }
            if meta.modified().ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < RETRY) {
                return Found::Missing;
            }
        }
        let failed = dir.join(format!("{item}.error"));
        if fresh(&failed, SEARCH_ERROR_RETRY).await {
            return Found::Missing;
        }
        let running = format!("youtube-search:{item}");
        if self.state.running.lock().unwrap().insert(running.clone()) {
            let this = self.clone();
            laravel::task::spawn(async move {
                let _running = Running(this.clone(), running);
                let found = this.find(&titles, &query).await;
                drop(tokio::fs::create_dir_all(&dir).await);
                match found {
                    Ok(key) => drop(tokio::fs::write(&file, key.unwrap_or_default()).await),
                    Err(error) => {
                        tracing::warn!(%error, "YouTube search failed");
                        drop(tokio::fs::write(&failed, b"").await);
                    }
                }
            });
        }
        Found::Coming
    }

    async fn find(&self, titles: &[String], query: &str) -> Result<Option<String>, String> {
        // Plain words: a leading `-` would exclude the word from the search.
        let search = format!("{} {query}", plain(titles.first().map_or("", String::as_str)));
        match innertube::search(&search).await {
            Ok(results) => return Ok(pick(&results, titles)),
            Err(error) => tracing::info!(%error, "YouTube's search API failed, yt-dlp"),
        }
        let search = format!("ytsearch5:{search}");
        let results = self
            .yt_dlp(|command| {
                command.args(["--no-config", "--no-warnings", "--flat-playlist", "--print", "%(id)s\t%(duration)s\t%(title)s"]).arg(&search);
            })
            .await?;
        Ok(pick(&results, titles))
    }
}

/// The first result as short as a trailer whose title names the item: an episode, an interview or another title is left.
fn pick(results: &str, titles: &[String]) -> Option<String> {
    let names: Vec<String> = titles.iter().map(|t| format!(" {} ", plain(t))).filter(|t| t.trim() != "").collect();
    let short: Vec<(&str, String)> = results
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (key, duration, title) = (parts.next()?, parts.next()?, parts.next()?);
            let seconds: f64 = duration.parse().ok()?;
            (valid(key) && (15.0..=300.0).contains(&seconds)).then(|| (key, format!(" {} ", plain(title))))
        })
        .collect();
    // A title in another language than the item's ("Reincarnated as a Sword") still says what it is.
    let trailer = |title: &str| [" trailer ", " bande annonce ", " teaser ", " pv ", "予告"].iter().any(|w| title.contains(w));
    let named = short.iter().find(|(_, title)| names.iter().any(|n| title.contains(n.as_str())));
    named.or_else(|| short.iter().find(|(_, title)| trailer(title))).map(|(key, _)| (*key).to_owned())
}

/// Lowercase words, punctuation dropped: "TSUKIMICHI -Moonlit Fantasy-" is "tsukimichi moonlit fantasy".
fn plain(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use laravel::http::client;
    use laravel::testing::prelude::*;
    use serde_json::json;

    use crate::testing::{Scratch, fresh_app};

    use super::{Found, YouTube, pick, plain};

    const ITEM: &str = "0123456789abcdef0123456789abcdef";

    #[laravel::test(app = fresh_app)]
    async fn two_searches_for_one_item_start_one_search(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("search-once");
        let http = client::fake().with(
            "*youtubei/v1/search*",
            json!({"contents": [{"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"runs": [{"text": "Any Title trailer"}]}, "lengthText": {"simpleText": "1:30"}}}]}),
        );
        let yt = YouTube::new("yt-dlp", &scratch.0.to_string_lossy());
        let file = yt.dir().join("search").join(ITEM);

        assert!(matches!(yt.search(ITEM, vec!["Any Title".into()], "trailer".into()).await, Found::Coming));
        // the second asks while the first still runs, or after it has answered: either way it starts nothing
        assert!(matches!(yt.search(ITEM, vec!["Any Title".into()], "trailer".into()).await, Found::Coming | Found::Key(_)));

        // the background search answers in the file: wait for its content without a fixed delay
        tokio::time::timeout(Duration::from_secs(30), async {
            while std::fs::read_to_string(&file).unwrap_or_default().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the search wrote its answer");

        assert!(matches!(yt.search(ITEM, vec!["Any Title".into()], "trailer".into()).await, Found::Key(key) if key == "aaaaaaaaaaa"));
        http.assert_sent_count(1);
        Ok(())
    }

    #[test]
    fn a_search_keeps_the_first_short_video_naming_the_item() {
        let results = "aaaaaaaaaaa\t2117\tHot Ones : an interview\nbbbbbbbbbbb\t74\tBande-annonce de Sacred Lies\nccccccccccc\t96\tÀ FEU DOUX - BANDE-ANNONCE\n";
        assert_eq!(pick(results, &["À feu doux".into()]).as_deref(), Some("ccccccccccc"));
        assert_eq!(pick(results, &["Sacrée galère".into()]).as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(pick("aaaaaaaaaaa\t2117\tHot Ones trailer\n", &["Hot Ones".into()]), None);
        assert_eq!(plain("TSUKIMICHI -Moonlit Fantasy-"), "tsukimichi moonlit fantasy");
    }

    #[test]
    fn an_empty_title_has_no_words() {
        assert_eq!(plain(""), "");
    }

    #[test]
    fn no_search_result_picks_no_key() {
        assert_eq!(pick("", &["Any".into()]), None);
    }

    #[test]
    fn a_result_shorter_than_fifteen_seconds_is_left() {
        assert_eq!(pick("aaaaaaaaaaa\t14.9\tTrailer of Any\n", &["Any".into()]), None);
    }

    #[test]
    fn a_result_longer_than_five_minutes_is_left() {
        assert_eq!(pick("aaaaaaaaaaa\t300.5\tTrailer of Any\n", &["Any".into()]), None);
    }

    #[test]
    fn a_result_with_an_invalid_key_is_left() {
        assert_eq!(pick("short\t60\tTrailer of Any\n", &["Any".into()]), None);
    }
}
