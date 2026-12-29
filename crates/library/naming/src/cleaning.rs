//! Rules that clean a title of its date, year, quality and release tags.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::pattern::compile;

pub(crate) static CLEAN_DATE_TIMES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(.+[^_,\.\(\)\[\]\-])[_\.\(\)\[\]\-](19[0-9]{2}|20[0-9]{2})(?![0-9]+|\W[0-9]{2}\W[0-9]{2})([ _,\.\(\)\[\]\-][^0-9]|).*(19[0-9]{2}|20[0-9]{2})*",
        r"(.+[^_,\.\(\)\[\]\-])[ _\.\(\)\[\]\-]+(19[0-9]{2}|20[0-9]{2})(?![0-9]+|\W[0-9]{2}\W[0-9]{2})([ _,\.\(\)\[\]\-][^0-9]|).*(19[0-9]{2}|20[0-9]{2})*",
    ]
    .iter()
    .map(|p| compile(p))
    .collect()
});

pub(crate) static CLEAN_STRINGS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^\s*(?<cleaned>.+?)[ _,\.\(\)\[\]\-](3d|sbs|tab|hsbs|htab|mvc|HDR|HDC|UHD|UltraHD|4k|ac3|dts|custom|dc|divx|divx5|dsr|dsrip|dutch|dvd|dvdrip|dvdscr|dvdscreener|screener|dvdivx|cam|fragment|fs|hdtv|hdrip|hdtvrip|internal|limited|multi|subs|ntsc|ogg|ogm|pal|pdtv|proper|repack|rerip|retail|cd[1-9]|r5|bd5|bd|se|svcd|swedish|german|read.nfo|nfofix|unrated|ws|web-dl|telesync|ts|telecine|tc|brrip|bdrip|480p|480i|576p|576i|720p|720i|1080p|1080i|2160p|hrhd|hrhdtv|hddvd|bluray|blu-ray|x264|x265|h264|h265|xvid|xvidvd|xxx|www.www|AAC|DTS)(?=[ _,\.\(\)\[\]\-]|$)",
        r"^\s*(?<cleaned>.+?)((\s*\[[^\]]+\]\s*)+)(\.[^\s]+)?$",
        r"^\s*(?<cleaned>.+?)\WE[0-9]+(-|~)E?[0-9]+(\W|$)",
        r"^\s*\[[^\]]+\](?!\.\w+$)\s*(?<cleaned>.+)",
        r"^\s*(?<cleaned>.+?)\s+-\s+[0-9]+\s*$",
        r"^\s*(?<cleaned>.+?)(([-._ ](trailer|sample))|-(scene|clip|behindthescenes|deleted|deletedscene|featurette|short|interview|other|extra))$",
    ]
    .iter()
    .map(|p| compile(p))
    .collect()
});
