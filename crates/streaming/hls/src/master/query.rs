//! The client's query string: its pairs as sent, the value of a key, and the form decoding of both.

/// `GetRequestedProfiles(codec).FirstOrDefault()`.
pub(crate) fn requested_profile(query: &Query, codec: &str) -> Option<String> {
    let list = query
        .get("Profile")
        .or_else(|| query.get(&format!("{codec}-profile")))?;
    list.split(['|', ',']).find(|p| !p.is_empty()).map(str::to_owned)
}

/// The query's pairs as sent, without `StartTimeTicks`, which only the first segment needs.
#[derive(Clone)]
pub(crate) struct Query(Vec<(String, String)>);

impl Query {
    pub(crate) fn parse(raw: &str) -> Self {
        let pairs = raw
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| p.split_once('=').unwrap_or((p, "")));
        Self(
            pairs
                .filter(|(k, _)| !k.eq_ignore_ascii_case("StartTimeTicks"))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        )
    }

    pub(crate) fn get(&self, key: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(k, _)| decode(k).eq_ignore_ascii_case(key))
            .map(|(_, v)| decode(v))
            .filter(|v| !v.is_empty())
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match self.0.iter_mut().find(|(k, _)| decode(k).eq_ignore_ascii_case(key)) {
            Some(pair) => pair.1 = value.to_owned(),
            None => self.0.push((key.to_owned(), value.to_owned())),
        }
    }

    pub(crate) fn url(&self) -> String {
        let pairs: Vec<_> = self.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("main.m3u8?{}", pairs.join("&"))
    }
}

/// Form decoding: `+` is a space and `%XX` a byte.
fn decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let hex = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        let (byte, width) = match (s.as_bytes()[i], hex) {
            (b'%', Some(byte)) => (byte, 3),
            (b'+', _) => (b' ', 1),
            (b, _) => (b, 1),
        };
        out.push(byte);
        i += width;
    }
    String::from_utf8_lossy(&out).into_owned()
}
