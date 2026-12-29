use super::*;

// Port of Jellyfin.Naming.Tests/Music/MultiDiscAlbumTests.cs, rows in C# order.

#[test]
fn album_parser_multidisc_path_identifies() {
    let rows = [
        ("", false),
        ("C:/", false),
        ("/home/", false),
        ("blah blah", false),
        ("D:/music/weezer/03 Pinkerton", false),
        ("D:/music/michael jackson/Bad (2012 Remaster)", false),
        ("cd1", true),
        ("disc18", true),
        ("disk10", true),
        ("vol7", true),
        ("volume1", true),
        ("cd 1", true),
        ("disc 1", true),
        ("disk 1", true),
        ("disk", false),
        ("disk ·", false),
        ("disk a", false),
        ("disk volume", false),
        ("disc disc", false),
        ("disk disc 6", false),
        ("cd  - 1", true),
        ("disc- 1", true),
        ("disk - 1", true),
        ("Disc 01 (Hugo Wolf · 24 Lieder)", true),
        ("Disc 04 (Encores and Folk Songs)", true),
        ("Disc04 (Encores and Folk Songs)", true),
        ("Disc 04(Encores and Folk Songs)", true),
        ("Disc04(Encores and Folk Songs)", true),
        ("D:/Video/MBTestLibrary/VideoTest/music/.38 special/anth/Disc 2", true),
        ("[1985] Opportunities (Let's make lots of money) (1985)", false),
        ("Blah 04(Encores and Folk Songs)", false),
    ];
    for (path, expected) in rows {
        assert_eq!(is_multi_part(path), expected, "{path}");
    }
}

#[test]
fn is_multi_part_detects_numbered_disc_folder() {
    assert!(is_multi_part("/Music/Album/Disc 1"));
}

#[test]
fn is_multi_part_rejects_disc_word_without_number() {
    assert!(!is_multi_part("/Music/Album/Disc Intro"));
}
