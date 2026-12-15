use super::*;

fn show(json: &str) -> Show {
    serde_json::from_str(json).unwrap()
}

#[test]
fn summary_loses_its_tags_and_decodes_its_entities() {
    assert_eq!(plain("<p>Tom &amp; <b>Jerry</b> &lt;3 &quot;x&quot; &#39;y&#39; &amp;lt;</p>").as_deref(), Some("Tom & Jerry <3 \"x\" 'y' &lt;"));
    assert_eq!(plain("5 > 3").as_deref(), Some("5 > 3"));
    assert_eq!(plain("<p> </p>"), None);
}

#[test]
fn status_is_continuing_or_ended() {
    assert_eq!(status("Running"), Some("Continuing"));
    assert_eq!(status("Ended"), Some("Ended"));
    assert_eq!(status("In Development"), None);
}

#[test]
fn lookups_go_by_imdb_then_tvdb_then_name_with_year() {
    let ids = HashMap::from([("Imdb".to_owned(), "tt0903747".to_owned()), ("Tvdb".to_owned(), "81189".to_owned()), ("Tvmaze".to_owned(), "1".to_owned())]);
    assert_eq!(
        lookups(&ids, "Breaking Bad", Some(2008)),
        vec![Lookup::Imdb("tt0903747".into()), Lookup::Tvdb("81189".into()), Lookup::Search("Breaking Bad".into(), 2008)]
    );
    assert_eq!(lookups(&ids, "Breaking Bad", None), vec![Lookup::Imdb("tt0903747".into()), Lookup::Tvdb("81189".into())]);
    assert_eq!(lookups(&HashMap::new(), "", Some(2008)), vec![]);
}

#[test]
fn a_search_is_kept_only_for_the_same_premiere_year() {
    let found = show(r#"{"id":169,"premiered":"2008-01-20"}"#);
    assert!(same_year(&found, 2008));
    assert!(!same_year(&found, 2009));
    assert!(!same_year(&show(r#"{"id":169}"#), 2008));
}

#[test]
fn series_fields_are_mapped() {
    let value = series_fields(&show(
        r#"{"id":169,"genres":["Drama"],"status":"Running","premiered":"2008-01-20","ended":null,"officialSite":"https://example.org",
        "rating":{"average":9.3},"network":null,"webChannel":{"name":"Netflix"},"summary":"<p>Chemistry.</p>",
        "externals":{"imdb":"tt0903747","thetvdb":81189}}"#,
    ));
    assert_eq!(value["Overview"], "Chemistry.");
    assert_eq!(value["Status"], "Continuing");
    assert_eq!(value["CommunityRating"], 9.3);
    assert_eq!(value["Studios"], json!([{ "Name": "Netflix" }]));
    assert!(value.get("EndDate").is_none());
    assert_eq!(value["ProviderIds"], json!({ "Tvmaze": "169", "Imdb": "tt0903747", "Tvdb": "81189" }));
}

#[test]
fn episode_is_mapped() {
    let episode: Episode = serde_json::from_str(
        r#"{"name":"Pilot","summary":"<p>Walter &amp; Jesse</p>","airdate":"2008-01-20","rating":{"average":8.1}}"#,
    )
    .unwrap();
    assert_eq!(
        episode_fields(&episode),
        json!({ "Name": "Pilot", "Overview": "Walter & Jesse", "PremiereDate": "2008-01-20", "CommunityRating": 8.1 })
    );
}
