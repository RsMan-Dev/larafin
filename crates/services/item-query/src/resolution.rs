//! The frame sizes that `IsHD` and `Is4K` ask for, and the versions that place their primary in them.
use laravel::db::Condition;

use larafin_db::Item;

const HD_WIDTH: i32 = 1200;

const UHD_WIDTH: i32 = 3800;

const UHD_HEIGHT: i32 = 2100;

/// The items whose version (an item with this one as `primary_version_id`) meets `dimension`, as their primary.
pub(crate) fn version_of(dimension: Condition) -> Condition {
    Item::id.is_in(Item::query().filter(Item::primary_version_id.is_not_null() & dimension).select_column(Item::primary_version_id))
}

/// Jellyfin's resolution buckets (`TranslateQuery`) for the asked ones, OR'd: SD under 1200 wide; HD from 1200 wide, not 4K;
/// 4K from 3800 wide or 2100 tall. A version placed in a bucket places its primary, and an unknown frame is never 4K.
pub(crate) fn resolution(sd: bool, hd: bool, uhd: bool) -> Option<Condition> {
    let (w, h) = (Item::width, Item::height);
    let (version_sd, version_hd, version_4k) = (version_of(w.gt(0) & w.lt(HD_WIDTH)), version_of(w.ge(HD_WIDTH)), version_of(w.ge(UHD_WIDTH) | h.ge(UHD_HEIGHT)));
    let not_4k = (w.lt(UHD_WIDTH) | w.is_null()) & (h.lt(UHD_HEIGHT) | h.is_null());
    let mut buckets = Vec::new();
    if sd {
        buckets.push(((w.gt(0) & w.lt(HD_WIDTH)) | version_sd) & !version_hd.clone() & !version_4k.clone());
    }
    if hd {
        buckets.push((w.ge(HD_WIDTH) | version_hd) & not_4k & !version_4k.clone());
    }
    if uhd {
        buckets.push(w.ge(UHD_WIDTH) | h.ge(UHD_HEIGHT) | version_4k);
    }
    buckets.into_iter().reduce(|a, b| a | b)
}
