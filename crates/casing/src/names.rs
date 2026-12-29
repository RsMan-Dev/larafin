pub(crate) fn canon(s: &str) -> String {
    s.bytes().filter(|b| *b != b'_').map(|b| b.to_ascii_lowercase() as char).collect()
}

pub(crate) fn camel(s: &str) -> String {
    let mut words = s.split('_');
    let first = words.next().unwrap_or_default().to_owned();
    words.fold(first, |acc, w| acc + &w[..w.len().min(1)].to_ascii_uppercase() + w.get(1..).unwrap_or_default())
}

pub fn snake(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        let after_lower = i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
        let acronym_end = i > 0 && chars[i - 1].is_ascii_uppercase() && chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
        if c.is_ascii_uppercase() && (after_lower || acronym_end) {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::snake;

    #[test]
    fn camel_case_becomes_snake_case() {
        assert_eq!(snake("userId"), "user_id");
    }

    #[test]
    fn acronym_ends_before_the_capitalized_word() {
        assert_eq!(snake("HLSStream"), "hls_stream");
    }

    #[test]
    fn digit_before_a_capital_starts_a_word() {
        assert_eq!(snake("Item2Name"), "item2_name");
    }

    #[test]
    fn snake_case_stays_as_it_is() {
        assert_eq!(snake("user_id"), "user_id");
    }

    #[test]
    fn empty_name_stays_empty() {
        assert_eq!(snake(""), "");
    }
}
