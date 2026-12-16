//! A collection rule as an administrator writes it, the checks that refuse a wrong one, and how it matches an item.

use serde::{Deserialize, Serialize};

use crate::library::Item;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Tag,
    Genre,
    Studio,
    Person,
    Title,
    Year,
    OfficialRating,
    CommunityRating,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Is,
    Contains,
    Regex,
    Gt,
    Lt,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Movie,
    Series,
}

impl Kind {
    /// The item type name larafin gives this kind.
    fn item_type(self) -> &'static str {
        match self {
            Kind::Movie => "Movie",
            Kind::Series => "Series",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Matching {
    All,
    Any,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: Field,
    pub op: Op,
    pub value: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(rename = "match")]
    pub matching: Matching,
    pub conditions: Vec<Condition>,
    pub kinds: Vec<Kind>,
    /// The `error` the listing adds: read and dropped, so a listed rule can be saved again.
    #[serde(default, rename = "error", skip_serializing)]
    _error: Option<serde::de::IgnoredAny>,
}

/// A title regex, case-insensitive and size-limited so a hostile pattern cannot exhaust the extension.
fn pattern(value: &str) -> Result<regex_lite::Regex, String> {
    regex_lite::RegexBuilder::new(value).case_insensitive(true).size_limit(1 << 20).build().map_err(|e| format!("regex: {e}"))
}

impl Condition {
    fn check(&mut self) -> Result<(), String> {
        use Field::*;
        use Op::*;
        let allowed = match self.field {
            Tag | Genre | Studio | Person => matches!(self.op, Is | Contains),
            Title => matches!(self.op, Is | Contains | Regex),
            OfficialRating => self.op == Is,
            Year | CommunityRating => matches!(self.op, Is | Gt | Lt),
        };
        if !allowed {
            return Err(format!("{:?} does not take {:?}", self.field, self.op));
        }
        self.value = self.value.trim().into();
        let valid = match self.field {
            Year | CommunityRating => self.value.parse::<f64>().is_ok_and(f64::is_finite),
            _ => !self.value.is_empty(),
        };
        if !valid {
            return Err(format!("bad value for {:?}: {:?}", self.field, self.value));
        }
        if self.op == Regex {
            pattern(&self.value)?;
        }
        Ok(())
    }

    fn holds(&self, item: &Item, regex: Option<&regex_lite::Regex>) -> Result<bool, String> {
        if self.op == Op::Regex {
            return Ok(regex.is_some_and(|re| re.is_match(&item.name)));
        }
        let number = match self.field {
            Field::Year => Some(item.production_year),
            Field::CommunityRating => Some(item.community_rating),
            _ => None,
        };
        if let Some(found) = number {
            let wanted: f64 = self.value.parse().map_err(|_| format!("bad value {:?}", self.value))?;
            return Ok(found.is_some_and(|n| match self.op {
                Op::Is => n == wanted,
                Op::Gt => n > wanted,
                _ => n < wanted,
            }));
        }
        let wanted = self.value.to_lowercase();
        let texts: Vec<&str> = match self.field {
            Field::Tag => item.tags.iter().map(String::as_str).collect(),
            Field::Genre => item.genres.iter().map(String::as_str).collect(),
            Field::Studio => item.studios.iter().map(|s| s.name.as_str()).collect(),
            Field::Person => item.people.iter().filter(|p| p.kind == "Actor" || p.kind == "Director").map(|p| p.name.as_str()).collect(),
            Field::Title => vec![item.name.as_str()],
            Field::OfficialRating => item.official_rating.iter().map(String::as_str).collect(),
            Field::Year | Field::CommunityRating => Vec::new(),
        };
        Ok(texts.iter().any(|text| {
            let text = text.to_lowercase();
            if self.op == Op::Is { text == wanted } else { text.contains(&wanted) }
        }))
    }
}

impl Rule {
    /// Trims what needs trimming and refuses what cannot run; an empty id is a new rule.
    pub fn check(&mut self) -> Result<(), String> {
        let name = self.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 {
            return Err("name: from 1 to 100 characters".into());
        }
        self.name = name;
        if self.id.len() > 64 || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("id: letters, digits and dashes only".into());
        }
        if self.kinds.is_empty() {
            return Err("kinds: at least one".into());
        }
        if self.conditions.is_empty() {
            return Err("conditions: at least one".into());
        }
        for condition in &mut self.conditions {
            condition.check()?;
        }
        Ok(())
    }

    /// Why the rule cannot run, for a rule stored before a check it now fails.
    pub fn problem(&self) -> Option<String> {
        self.clone().check().err()
    }

    /// The rule ready to match many items: its regexes are compiled here, once. A broken regex is an error.
    pub fn matcher(&self) -> Result<Matcher<'_>, String> {
        let regexes = self.conditions.iter().map(|c| (c.op == Op::Regex).then(|| pattern(&c.value)).transpose()).collect::<Result<_, _>>()?;
        Ok(Matcher { rule: self, regexes })
    }
}

pub struct Matcher<'a> {
    rule: &'a Rule,
    regexes: Vec<Option<regex_lite::Regex>>,
}

impl Matcher<'_> {
    /// Whether the item belongs in the collection. Every condition is evaluated, so a broken one always shows.
    pub fn matches(&self, item: &Item) -> Result<bool, String> {
        if !self.rule.kinds.iter().any(|k| k.item_type() == item.kind) {
            return Ok(false);
        }
        let holds = self.rule.conditions.iter().zip(&self.regexes).map(|(c, re)| c.holds(item, re.as_ref())).collect::<Result<Vec<bool>, String>>()?;
        Ok(match self.rule.matching {
            Matching::All => holds.iter().all(|h| *h),
            Matching::Any => holds.iter().any(|h| *h),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Matches {
        fn matches(&self, item: &Item) -> Result<bool, String>;
    }

    impl Matches for Rule {
        fn matches(&self, item: &Item) -> Result<bool, String> {
            self.matcher()?.matches(item)
        }
    }

    const FILM: &str = r#"{"Id":"f1","Name":"The Star Wars Saga","Type":"Movie","ProductionYear":1999,"CommunityRating":7.5,
        "OfficialRating":"PG","Tags":["Classic"],"Genres":["Comedy"],"Studios":[{"Name":"Lucasfilm"}],
        "People":[{"Name":"Tom Hanks","Type":"Actor"},{"Name":"Ron Howard","Type":"Director"},{"Name":"Ann Writer","Type":"Writer"}]}"#;

    fn item() -> Item {
        serde_json::from_str(FILM).unwrap()
    }

    fn rule(matching: &str, conditions: &str) -> Rule {
        serde_json::from_str(&format!(r#"{{"name":"R","match":"{matching}","kinds":["Movie"],"conditions":[{conditions}]}}"#)).unwrap()
    }

    fn cond(field: &str, op: &str, value: &str) -> String {
        format!(r#"{{"field":"{field}","op":"{op}","value":"{value}"}}"#)
    }

    #[test]
    fn all_needs_every_condition_and_any_one() {
        let yes = cond("Genre", "is", "Comedy");
        let no = cond("Tag", "is", "Horror");
        assert!(rule("all", &format!("{yes}")).matches(&item()).unwrap());
        assert!(!rule("all", &format!("{yes},{no}")).matches(&item()).unwrap());
        assert!(rule("any", &format!("{yes},{no}")).matches(&item()).unwrap());
        assert!(!rule("any", &no).matches(&item()).unwrap());
    }

    #[test]
    fn text_is_case_insensitive_and_contains_is_substring() {
        assert!(rule("all", &cond("Genre", "is", "comedy")).matches(&item()).unwrap());
        assert!(rule("all", &cond("Title", "contains", "STAR wars")).matches(&item()).unwrap());
        assert!(!rule("all", &cond("Title", "is", "Star")).matches(&item()).unwrap());
        assert!(rule("all", &cond("OfficialRating", "is", "pg")).matches(&item()).unwrap());
    }

    #[test]
    fn numbers_compare_with_gt_and_lt() {
        assert!(rule("all", &cond("Year", "gt", "1990")).matches(&item()).unwrap());
        assert!(!rule("all", &cond("Year", "lt", "1990")).matches(&item()).unwrap());
        assert!(rule("all", &cond("CommunityRating", "gt", "7")).matches(&item()).unwrap());
    }

    #[test]
    fn person_matches_actors_and_directors_only() {
        assert!(rule("all", &cond("Person", "is", "tom hanks")).matches(&item()).unwrap());
        assert!(rule("all", &cond("Person", "contains", "Howard")).matches(&item()).unwrap());
        assert!(!rule("all", &cond("Person", "is", "Ann Writer")).matches(&item()).unwrap());
    }

    #[test]
    fn kinds_filter_before_conditions() {
        let mut series = rule("all", &cond("Genre", "is", "Comedy"));
        series.kinds = vec![Kind::Series];
        assert!(!series.matches(&item()).unwrap());
    }

    #[test]
    fn checks_refuse_what_cannot_run() {
        let mut bad_op: Condition = serde_json::from_str(&cond("Year", "contains", "1999")).unwrap();
        assert!(bad_op.check().is_err());
        let mut bad_regex_field: Condition = serde_json::from_str(&cond("Genre", "regex", "x")).unwrap();
        assert!(bad_regex_field.check().is_err());
        let mut bad_number: Condition = serde_json::from_str(&cond("Year", "gt", "soon")).unwrap();
        assert!(bad_number.check().is_err());
        let mut broken_regex: Condition = serde_json::from_str(&cond("Title", "regex", "(")).unwrap();
        assert!(broken_regex.check().is_err());
        assert!(rule("all", &cond("Title", "regex", "(")).problem().is_some());
        assert!(rule("all", &cond("Title", "regex", "^the.star")).problem().is_none());
        assert!(rule("all", &cond("Title", "regex", "^the.star")).matches(&item()).unwrap());
        let mut empty = rule("all", "");
        assert!(empty.check().is_err());
        let mut named = rule("all", &cond("Genre", "is", "Comedy"));
        named.name = "  Comedies ".into();
        named.check().unwrap();
        assert_eq!(named.name, "Comedies");
    }

    #[test]
    fn a_rule_round_trips_as_written() {
        let json = r#"{"id":"a1","name":"Comedies","match":"any","conditions":[{"field":"Title","op":"regex","value":"^The"}],"kinds":["Movie","Series"]}"#;
        let parsed: Rule = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
    }

    #[test]
    fn a_listed_rule_with_its_error_is_read_without_it() {
        let json = r#"{"id":"a1","name":"Comedies","match":"all","conditions":[],"kinds":["Movie"],"error":"regex: bad"}"#;
        let parsed: Rule = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.name, "Comedies");
        assert!(!serde_json::to_string(&parsed).unwrap().contains("error"));
    }
}
