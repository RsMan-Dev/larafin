//! Episode expressions: the regexes that read season, episode, date and series out of a path.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::pattern::compile;

#[derive(Debug)]
pub(crate) struct EpisodeExpression {
    pub regex: Regex,
    pub by_date: bool,
    pub optimistic: bool,
    pub named: bool,
    pub absolute_numbers: bool,
    pub date_formats: &'static [&'static str],
}

impl EpisodeExpression {
    pub(crate) fn new(pattern: &str) -> Self {
        Self {
            regex: compile(pattern),
            by_date: false,
            optimistic: false,
            named: false,
            absolute_numbers: true,
            date_formats: &[],
        }
    }
}

fn named(pattern: &str) -> EpisodeExpression {
    EpisodeExpression {
        named: true,
        ..EpisodeExpression::new(pattern)
    }
}

fn optimistic(pattern: &str) -> EpisodeExpression {
    EpisodeExpression {
        optimistic: true,
        ..named(pattern)
    }
}

pub(crate) static EPISODE_EXPRESSIONS: LazyLock<Vec<EpisodeExpression>> = LazyLock::new(|| {
    vec![
        // Kodi standard naming
        named(
            r".*(\\|/)(?<seriesname>((?![Ss]([0-9]+)[\]\[ ._-]*[Ee]([0-9]+))[^\\/])*)?[Ss](?<seasonnumber>[0-9]+)[\]\[ ._-]*[Ee](?<epnumber>[0-9]+)([^\\/]*)$",
        ),
        EpisodeExpression::new(r"[\._ -]()[Ee][Pp]_?([0-9]+)([^\\/]*)$"),
        EpisodeExpression::new(r"[^\\/]*?()\.?[Ee]([0-9]+)\.([^\\/]*)$"),
        EpisodeExpression {
            by_date: true,
            date_formats: &["yyyy.MM.dd", "yyyy-MM-dd", "yyyy_MM_dd", "yyyy MM dd"],
            ..EpisodeExpression::new(r"(?<year>[0-9]{4})[._ -](?<month>[0-9]{2})[._ -](?<day>[0-9]{2})")
        },
        EpisodeExpression {
            by_date: true,
            date_formats: &["dd.MM.yyyy", "dd-MM-yyyy", "dd_MM_yyyy", "dd MM yyyy"],
            ..EpisodeExpression::new(r"(?<day>[0-9]{2})[._ -](?<month>[0-9]{2})[._ -](?<year>[0-9]{4})")
        },
        // Not a Kodi rule, but the expression below causes false episode numbers for "Title Season X Episode X" names
        named(
            r".*[\\/]((?<seriesname>[^\\/]+?)\s)?[Ss](?:eason)?\s*(?<seasonnumber>[0-9]+)\s+[Ee](?:pisode)?\s*(?<epnumber>[0-9]+).*$",
        ),
        // Not a Kodi rule either: "Foo Bar 889". Names carrying an SxxEyy marker are left to the Kodi expression above.
        named(
            r".*[\\/](?![Ee]pisode)(?![^\\/]*[Ss][0-9]+[\]\[ ._-]*[Ee][0-9]+)(?<seriesname>[\w\s]+?)\s(?<epnumber>[0-9]{1,4})(-(?<endingepnumber>[0-9]{2,4}))*[^\\/x]*$",
        ),
        EpisodeExpression::new(r"[\\/._ \[\(-]([0-9]+)x([0-9]+(?:(?:[a-i]|\.[1-9])(?![0-9]))?)([^\\/]*)$"),
        // [bar] Foo - 1 [baz]
        named(r".*[\\/]?.*?(\[.*?\])+.*?(?<seriesname>[-\w\s]+?)[\s_]*-[\s_]*(?<epnumber>[0-9]+).*$"),
        // "Name - 101.mkv", "Name - 101 [720p].mkv", "Name - 101 (2020).mkv"
        named(
            r".*[\\/](?<seriesname>[^\\/]+?)[\s_]+-[\s_]+(?<epnumber>[0-9]+)[\s_]*(?:\[.*?\]|\(.*?\))*[\s_]*(?:\.\w+)?$",
        ),
        // "/server/anything_102.mp4", "/server/anything_1996.11.14.mp4"
        EpisodeExpression {
            absolute_numbers: false,
            ..optimistic(
                r"[\\/._ -](?<seriesname>(?![0-9]+[0-9][0-9])([^\\/_])*)[\\/._ -](?<seasonnumber>[0-9]+)(?<epnumber>[0-9][0-9](?:(?:[a-i]|\.[1-9])(?![0-9]))?)([._ -][^\\/]*)$",
            )
        },
        EpisodeExpression::new(r"[/._ -]p(?:ar)?t[_. -]()([ivx]+|[0-9]+)([._ -][^/]*)$"),
        // End of the Kodi standard naming
        named(r"[Ee]pisode (?<epnumber>[0-9]+)(-(?<endingepnumber>[0-9]+))?[^\\/]*$"),
        named(r".*(\\|/)[sS]?(?<seasonnumber>[0-9]+)[xX](?<epnumber>[0-9]+)[^\\/]*$"),
        named(r".*(\\|/)[sS](?<seasonnumber>[0-9]+)[x,X]?[eE](?<epnumber>[0-9]+)[^\\/]*$"),
        named(
            r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]+))[^\\/]*$",
        ),
        named(r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]+)[^\\/]*$"),
        // "01.avi"
        optimistic(r".*[\\/](?<epnumber>[0-9]+)(-(?<endingepnumber>[0-9]+))*\.\w+$"),
        // "1-12 episode title"
        EpisodeExpression::new(r"([0-9]+)-([0-9]+)"),
        // "01 - blah.avi", "01-blah.avi"
        optimistic(r".*(\\|/)(?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*\s?-\s?[^\\/]*$"),
        // "01.blah.avi"
        optimistic(r".*(\\|/)(?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*\.[^\\/]+$"),
        // "blah - 01.avi", "blah 2 - 01 blah", "blah - 01 - blah.avi"
        optimistic(r".*[\\/][^\\/]* - (?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*[^\\/]*$"),
        // "Season 1/01 episode title.avi"
        optimistic(r"[Ss]eason[\._ ](?<seasonnumber>[0-9]+)[\\/](?<epnumber>[0-9]{1,3})([^\\/]*)$"),
        // "the show/season 1", "the show/s01"
        named(r"(.*(\\|/))*(?<seriesname>.+)/[Ss](eason)?[\. _\-]*(?<seasonnumber>[0-9]+)"),
        // "the show S01", "the show season 1"
        named(r"(.*(\\|/))*(?<seriesname>.+)[\. _\-]+[sS](eason)?[\. _\-]*(?<seasonnumber>[0-9]+)"),
        // "[Group][Series Name][21][1080p][FLAC][HASH]", "[Group] Series Name [04][BDRIP]"
        named(r"(?:\[(?:[^\]]+)\]\s*)?(?<seriesname>\[[^\]]+\]|[^\[\]]+)\s*\[(?<epnumber>[0-9]+)\]"),
    ]
});

pub(crate) static MULTIPLE_EPISODE_EXPRESSIONS: LazyLock<Vec<EpisodeExpression>> = LazyLock::new(|| {
    [
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )[0-9]{1,4}[eExX](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )[0-9]{1,4}[xX][eE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})(-[xE]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )[0-9]{1,4}[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )[0-9]{1,4}[xX][eE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))(-[xX]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]{1,3})((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]{1,3})(-[xX]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
    ]
    .into_iter()
    .map(named)
    .collect()
});

#[cfg(test)]
mod tests;
