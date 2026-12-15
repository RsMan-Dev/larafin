//! A smart list's definition as a user writes it, and the checks that refuse a wrong one.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Media {
    Movie,
    Series,
    Episode,
    Audio,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Name,
    Genres,
    Tags,
    Studios,
    ProductionYear,
    CommunityRating,
    OfficialRating,
    DateCreated,
    IsPlayed,
    IsFavorite,
    PlayCount,
    RunTimeMinutes,
    Artists,
    Album,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Text,
    List,
    Number,
    Flag,
    Date,
}

impl Field {
    pub fn kind(self) -> Kind {
        use Field::*;
        match self {
            Name | OfficialRating | Album => Kind::Text,
            Genres | Tags | Studios | Artists => Kind::List,
            ProductionYear | CommunityRating | PlayCount | RunTimeMinutes => Kind::Number,
            IsPlayed | IsFavorite => Kind::Flag,
            DateCreated => Kind::Date,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    Greater,
    Less,
    WithinDays,
}

impl Op {
    fn allowed(self, kind: Kind) -> bool {
        match kind {
            Kind::Text | Kind::List => matches!(self, Op::Equals | Op::NotEquals | Op::Contains | Op::NotContains),
            Kind::Number => matches!(self, Op::Equals | Op::NotEquals | Op::Greater | Op::Less),
            Kind::Flag => self == Op::Equals,
            Kind::Date => self == Op::WithinDays,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    pub value: String,
}

impl Rule {
    fn check(&mut self) -> Result<(), String> {
        let kind = self.field.kind();
        if !self.op.allowed(kind) {
            return Err(format!("{:?} does not take {:?}", self.field, self.op));
        }
        self.value = self.value.trim().into();
        let valid = match kind {
            Kind::Flag => matches!(self.value.as_str(), "true" | "false"),
            Kind::Number => self.value.parse::<f64>().is_ok_and(f64::is_finite),
            Kind::Date => self.value.parse::<u32>().is_ok_and(|n| n > 0),
            Kind::Text | Kind::List => !self.value.is_empty(),
        };
        if valid { Ok(()) } else { Err(format!("bad value for {:?}: {:?}", self.field, self.value)) }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Matching {
    All,
    Any,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    Asc,
    Desc,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    pub field: Field,
    pub order: Order,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Def {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub media: Media,
    pub rules: Vec<Rule>,
    #[serde(rename = "match")]
    pub matching: Matching,
    pub sort: Sort,
    #[serde(default)]
    pub limit: Option<usize>,
}

impl Def {
    /// Trims what needs trimming and refuses what cannot run; an empty id is a new list.
    pub fn check(&mut self) -> Result<(), String> {
        let name = self.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 {
            return Err("name: from 1 to 100 characters".into());
        }
        self.name = name;
        if self.id.len() > 64 || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("id: letters, digits and dashes only".into());
        }
        for rule in &mut self.rules {
            rule.check()?;
        }
        if !matches!(self.sort.field.kind(), Kind::Text | Kind::Number | Kind::Date) {
            return Err(format!("cannot sort by {:?}", self.sort.field));
        }
        if self.limit == Some(0) {
            return Err("limit: at least 1".into());
        }
        Ok(())
    }

    /// Whether a rule reads what the playback changes.
    pub fn uses_played(&self) -> bool {
        self.rules.iter().any(|r| matches!(r.field, Field::IsPlayed | Field::PlayCount))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(json: &str) -> Def {
        serde_json::from_str(json).unwrap()
    }

    const VALID: &str = r#"{"name":" Comedies ","media":"Movie","rules":[{"field":"Genres","op":"equals","value":" Comedy "}],"match":"all","sort":{"field":"Name","order":"asc"}}"#;

    #[test]
    fn a_valid_definition_is_trimmed() {
        let mut d = def(VALID);
        d.check().unwrap();
        assert_eq!(d.name, "Comedies");
        assert_eq!(d.rules[0].value, "Comedy");
        assert_eq!(d.limit, None);
    }

    #[test]
    fn unknown_fields_and_operators_are_refused() {
        assert!(serde_json::from_str::<Def>(&VALID.replace("Genres", "Bogus")).is_err());
        assert!(serde_json::from_str::<Def>(&VALID.replace("equals", "like")).is_err());
        assert!(serde_json::from_str::<Def>(&VALID.replace("\"all\"", "\"some\"")).is_err());
        assert!(serde_json::from_str::<Def>(&VALID.replace("\"name\":", "\"extra\":1,\"name\":")).is_err());
    }

    #[test]
    fn an_operator_must_suit_its_field() {
        let mut d = def(&VALID.replace("\"equals\"", "\"greater\""));
        assert!(d.check().is_err());
        let mut d = def(&VALID.replace("Genres", "IsPlayed").replace("Comedy", "yes"));
        assert!(d.check().is_err());
        let mut d = def(&VALID.replace("Genres", "IsPlayed").replace("Comedy", "true"));
        d.check().unwrap();
        let mut d = def(&VALID.replace("Genres", "DateCreated").replace("equals", "within_days").replace("Comedy", "0"));
        assert!(d.check().is_err());
    }

    #[test]
    fn numbers_and_sorts_are_checked() {
        let mut d = def(&VALID.replace("Genres", "CommunityRating").replace("Comedy", "x"));
        assert!(d.check().is_err());
        let mut d = def(&VALID.replace("\"Name\",\"order\":\"asc\"", "\"Genres\",\"order\":\"asc\""));
        assert!(d.check().is_err());
        let mut d = def(&VALID.replace("\"media\"", "\"limit\":0,\"media\""));
        assert!(d.check().is_err());
    }
}
