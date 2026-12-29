use larafin_db::Item;
use larafin_names::Paging;

/// Whether a name passes the name bounds of `page`, compared by sort key as Jellyfin compares a name's SortName.
pub(crate) fn within_bounds(name: &str, page: &Paging, rules: &larafin_db::SortRules) -> bool {
    let sort = rules.key(name);
    page.name_starts_with.as_deref().filter(|p| !p.is_empty()).is_none_or(|p| sort.starts_with(&rules.filter(p)) || sort.starts_with(&p.to_lowercase()))
        && page.name_starts_with_or_greater.as_deref().filter(|b| !b.is_empty()).is_none_or(|b| sort >= rules.filter(b))
        && page.name_less_than.as_deref().filter(|b| !b.is_empty()).is_none_or(|b| sort < rules.filter(b))
}

/// Whether a genre name passes the term and the bounds of `page`: the term by search key.
pub(crate) fn named_by(name: &str, page: &Paging, rules: &larafin_db::SortRules) -> bool {
    page.search_term.as_deref().map(str::trim).filter(|t| !t.is_empty()).is_none_or(|t| Item::search_key(name).contains(&Item::search_key(t)))
        && within_bounds(name, page, rules)
}
