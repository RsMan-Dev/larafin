//! The language codes of tracks, and their English names.

/// ISO 639-2 (bibliographic and terminology), then 639-1 codes; French and English names.
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("eng en", "Anglais", "English"), ("fre fra fr", "Français", "French"), ("ger deu de", "Allemand", "German"),
    ("spa es", "Espagnol", "Spanish"), ("ita it", "Italien", "Italian"), ("por pt", "Portugais", "Portuguese"),
    ("jpn ja", "Japonais", "Japanese"), ("chi zho zh", "Chinois", "Chinese"), ("kor ko", "Coréen", "Korean"),
    ("rus ru", "Russe", "Russian"), ("ara ar", "Arabe", "Arabic"), ("hin hi", "Hindi", "Hindi"),
    ("dut nld nl", "Néerlandais", "Dutch"), ("pol pl", "Polonais", "Polish"), ("tur tr", "Turc", "Turkish"),
    ("swe sv", "Suédois", "Swedish"), ("nor nob no nn", "Norvégien", "Norwegian"), ("dan da", "Danois", "Danish"),
    ("fin fi", "Finnois", "Finnish"), ("gre ell el", "Grec", "Greek"), ("heb he", "Hébreu", "Hebrew"),
    ("hun hu", "Hongrois", "Hungarian"), ("cze ces cs", "Tchèque", "Czech"), ("rum ron ro", "Roumain", "Romanian"),
    ("tha th", "Thaï", "Thai"), ("vie vi", "Vietnamien", "Vietnamese"), ("ind id", "Indonésien", "Indonesian"),
    ("ukr uk", "Ukrainien", "Ukrainian"), ("cat ca", "Catalan", "Catalan"), ("per fas fa", "Persan", "Persian"),
    ("hrv hr", "Croate", "Croatian"), ("srp sr", "Serbe", "Serbian"), ("bul bg", "Bulgare", "Bulgarian"),
    ("slo slk sk", "Slovaque", "Slovak"), ("slv sl", "Slovène", "Slovenian"), ("lav lv", "Letton", "Latvian"),
    ("lit lt", "Lituanien", "Lithuanian"), ("est et", "Estonien", "Estonian"), ("ice isl is", "Islandais", "Icelandic"),
];

/// ISO 639-2/B codes and their 639-2/T twin: Jellyfin sends a stream's language as the latter ("fre" becomes "fra").
const BIBLIOGRAPHIC: [(&str, &str); 20] = [
    ("tib", "bod"), ("cze", "ces"), ("wel", "cym"), ("ger", "deu"), ("gre", "ell"), ("baq", "eus"), ("per", "fas"), ("fre", "fra"), ("arm", "hye"), ("ice", "isl"),
    ("geo", "kat"), ("mac", "mkd"), ("mao", "mri"), ("may", "msa"), ("bur", "mya"), ("dut", "nld"), ("rum", "ron"), ("slo", "slk"), ("alb", "sqi"), ("chi", "zho"),
];

/// A stream language as Jellyfin's `MediaStreamRepository` reads it back: the 639-2/T code of a 639-2/B one.
pub fn terminology_code(code: &str) -> String {
    BIBLIOGRAPHIC.iter().find(|(b, _)| b.eq_ignore_ascii_case(code)).map_or_else(|| code.to_owned(), |(_, t)| (*t).to_owned())
}

/// Jellyfin 12.4's `GetLanguageDisplayName`: the English name, whatever the UI culture; None for an unknown code.
/// shortcut: only the languages of `LANGUAGES` are named; add rows when a library shows a raw code.
pub fn english_name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(codes, _, en)| en.eq_ignore_ascii_case(code) || codes.split(' ').any(|c| c.eq_ignore_ascii_case(code))).map(|(_, _, en)| *en)
}

#[cfg(test)]
mod tests {
    use super::{english_name, terminology_code};

    #[test]
    fn a_bibliographic_code_becomes_its_terminology_twin() {
        assert_eq!(terminology_code("fre"), "fra");
        assert_eq!(terminology_code("ger"), "deu");
    }

    #[test]
    fn a_code_without_a_twin_is_kept() {
        assert_eq!(terminology_code("fra"), "fra");
        assert_eq!(terminology_code("xyz"), "xyz");
    }

    #[test]
    fn a_known_code_has_its_english_name_and_an_unknown_one_none() {
        assert_eq!(english_name("fr"), Some("French"));
        assert_eq!(english_name("fra"), Some("French"));
        assert_eq!(english_name("English"), Some("English"));
        assert_eq!(english_name("xyz"), None);
    }
}
