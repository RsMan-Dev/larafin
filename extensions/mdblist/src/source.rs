//! The list an administrator names: a MDBList URL, `user/list`, or a numeric list id.

const SITE: &str = "https://mdblist.com/lists/";

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Slug { user: String, list: String },
    Id(String),
}

fn word(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Source {
    pub fn parse(text: &str) -> Option<Source> {
        let rest = text.trim();
        let rest = rest.strip_prefix(SITE).unwrap_or(rest).trim_end_matches('/');
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            return Some(Source::Id(rest.into()));
        }
        let (user, list) = rest.split_once('/')?;
        (word(user) && word(list)).then(|| Source::Slug { user: user.into(), list: list.into() })
    }

    /// The path below the API's root.
    pub fn path(&self) -> String {
        match self {
            Source::Slug { user, list } => format!("lists/{user}/{list}"),
            Source::Id(id) => format!("lists/{id}"),
        }
    }

    /// The collection's name when the administrator gave none.
    pub fn default_name(&self) -> String {
        match self {
            Source::Slug { list, .. } => list.clone(),
            Source::Id(id) => format!("MDBList {id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_forms_name_a_list() {
        assert_eq!(Source::parse("https://mdblist.com/lists/someone/top-movies/").unwrap().path(), "lists/someone/top-movies");
        assert_eq!(Source::parse(" someone/top_movies ").unwrap(), Source::Slug { user: "someone".into(), list: "top_movies".into() });
        assert_eq!(Source::parse("123456").unwrap(), Source::Id("123456".into()));
        assert_eq!(Source::parse("123456").unwrap().default_name(), "MDBList 123456");
    }

    #[test]
    fn other_forms_are_refused() {
        for text in ["", "/", "http://mdblist.com/lists/u/l", "mdblist.com/lists/u/l", "https://evil.example/u/l", "u/l?apikey=1", "u/../l", "u/l/x", "12a"] {
            assert!(Source::parse(text).is_none(), "{text}");
        }
    }
}
