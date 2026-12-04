use super::tests::{list, videos_of};
use super::*;
use crate::scan::naming::ExtraType;

// Port of Jellyfin.Naming.Tests/Video/MultiVersionTests.cs, rows in C# order. Movie-folder rows first, episode rows after.

fn main_path(video: &Video) -> &str {
    video.files[0].path.as_str()
}

fn alt_path(video: &Video, index: usize) -> &str {
    video.alternate_versions[index].files[0].path.as_str()
}

fn count_extra(result: &[Video], extra: bool) -> usize {
    result.iter().filter(|v| v.extra_type.is_some() == extra).count()
}

#[test]
fn test_multi_edition1() {
    let result = list(&[
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past - 1080p.mkv",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past-trailer.mp4",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past - [hsbs].mkv",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past [hsbs].mkv",
    ]);
    assert_eq!(count_extra(&result, false), 1);
    assert_eq!(count_extra(&result, true), 1);
}

#[test]
fn test_multi_edition2() {
    let result = list(&[
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past - apple.mkv",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past-trailer.mp4",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past - banana.mkv",
        "/movies/X-Men Days of Future Past/X-Men Days of Future Past [banana].mp4",
    ]);
    assert_eq!(count_extra(&result, false), 1);
    assert_eq!(count_extra(&result, true), 1);
    assert_eq!(result[0].alternate_versions.len(), 2);
}

#[test]
fn test_multi_edition3() {
    let result = list(&[
        "/movies/The Phantom of the Opera (1925)/The Phantom of the Opera (1925) - 1925 version.mkv",
        "/movies/The Phantom of the Opera (1925)/The Phantom of the Opera (1925) - 1929 version.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_letter_folders() {
    let files: Vec<String> = (1..=7).map(|i| format!("/movies/M/Movie {i}.mkv")).collect();
    let result = list(&files.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(result.len(), 7);
    assert!(result[0].alternate_versions.is_empty());
}

#[test]
fn test_multi_version_limit() {
    let files = [
        "/movies/Movie/Movie.mkv",
        "/movies/Movie/Movie-2.mkv",
        "/movies/Movie/Movie-3.mkv",
        "/movies/Movie/Movie-4.mkv",
        "/movies/Movie/Movie-5.mkv",
        "/movies/Movie/Movie-6.mkv",
        "/movies/Movie/Movie-7.mkv",
        "/movies/Movie/Movie-8.mkv",
    ];
    let result = list(&files);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 7);
}

#[test]
fn test_multi_version_limit2() {
    let files: Vec<String> = (1..=9).map(|i| format!("/movies/Mo/Movie {i}.mkv")).collect();
    let result = list(&files.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(result.len(), 9);
    assert!(result[0].alternate_versions.is_empty());
}

#[test]
fn test_multi_version3() {
    let files: Vec<String> = (1..=5).map(|i| format!("/movies/Movie/Movie {i}.mkv")).collect();
    let result = list(&files.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(result.len(), 5);
    assert!(result[0].alternate_versions.is_empty());
}

#[test]
fn test_multi_version4() {
    // False positive check.
    let result = list(&[
        "/movies/Iron Man/Iron Man.mkv",
        "/movies/Iron Man/Iron Man (2008).mkv",
        "/movies/Iron Man/Iron Man (2009).mkv",
        "/movies/Iron Man/Iron Man (2010).mkv",
        "/movies/Iron Man/Iron Man (2011).mkv",
    ]);
    assert_eq!(result.len(), 5);
    assert!(result[0].alternate_versions.is_empty());
}

#[test]
fn test_multi_version5() {
    let result = list(&[
        "/movies/Iron Man/Iron Man.mkv",
        "/movies/Iron Man/Iron Man-720p.mkv",
        "/movies/Iron Man/Iron Man-test.mkv",
        "/movies/Iron Man/Iron Man-bluray.mkv",
        "/movies/Iron Man/Iron Man-3d.mkv",
        "/movies/Iron Man/Iron Man-3d-hsbs.mkv",
        "/movies/Iron Man/Iron Man[test].mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(main_path(&result[0]), "/movies/Iron Man/Iron Man.mkv");
    let alts = &result[0].alternate_versions;
    assert_eq!(alts.len(), 6);
    assert_eq!(alt_path(&result[0], 0), "/movies/Iron Man/Iron Man-720p.mkv");
    assert_eq!(alt_path(&result[0], 1), "/movies/Iron Man/Iron Man-3d.mkv");
    assert_eq!(alt_path(&result[0], 2), "/movies/Iron Man/Iron Man-3d-hsbs.mkv");
    assert_eq!(alt_path(&result[0], 3), "/movies/Iron Man/Iron Man-bluray.mkv");
    assert_eq!(alt_path(&result[0], 4), "/movies/Iron Man/Iron Man-test.mkv");
    assert_eq!(alt_path(&result[0], 5), "/movies/Iron Man/Iron Man[test].mkv");
}

#[test]
fn test_multi_version6() {
    let result = list(&[
        "/movies/Iron Man/Iron Man.mkv",
        "/movies/Iron Man/Iron Man - 720p.mkv",
        "/movies/Iron Man/Iron Man - test.mkv",
        "/movies/Iron Man/Iron Man - bluray.mkv",
        "/movies/Iron Man/Iron Man - 3d.mkv",
        "/movies/Iron Man/Iron Man - 3d-hsbs.mkv",
        "/movies/Iron Man/Iron Man [test].mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(main_path(&result[0]), "/movies/Iron Man/Iron Man.mkv");
    assert_eq!(result[0].alternate_versions.len(), 6);
    assert_eq!(alt_path(&result[0], 0), "/movies/Iron Man/Iron Man - 720p.mkv");
    assert_eq!(alt_path(&result[0], 1), "/movies/Iron Man/Iron Man - 3d.mkv");
    assert_eq!(alt_path(&result[0], 2), "/movies/Iron Man/Iron Man - 3d-hsbs.mkv");
    assert_eq!(alt_path(&result[0], 3), "/movies/Iron Man/Iron Man - bluray.mkv");
    assert_eq!(alt_path(&result[0], 4), "/movies/Iron Man/Iron Man - test.mkv");
    assert_eq!(alt_path(&result[0], 5), "/movies/Iron Man/Iron Man [test].mkv");
}

#[test]
fn test_multi_version7() {
    let result = list(&[
        "/movies/Iron Man/Iron Man - B (2006).mkv",
        "/movies/Iron Man/Iron Man - C (2007).mkv",
    ]);
    assert_eq!(result.len(), 2);
}

#[test]
fn test_multi_version8() {
    let result = list(&[
        "/movies/Iron Man/Iron Man.mkv",
        "/movies/Iron Man/Iron Man_720p.mkv",
        "/movies/Iron Man/Iron Man_test.mkv",
        "/movies/Iron Man/Iron Man_bluray.mkv",
        "/movies/Iron Man/Iron Man_3d.mkv",
        "/movies/Iron Man/Iron Man_3d-hsbs.mkv",
        "/movies/Iron Man/Iron Man_3d.hsbs.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 6);
    // 3D recognition is kept on alternate versions.
    let hsbs = result[0]
        .alternate_versions
        .iter()
        .find(|v| v.files[0].path.contains("3d-hsbs"))
        .expect("hsbs");
    assert!(hsbs.files[0].is_3d);
    assert_eq!(hsbs.files[0].format_3d.as_deref(), Some("hsbs"));
}

#[test]
fn test_multi_version9() {
    // False positive check.
    let result = list(&[
        "/movies/Iron Man/Iron Man (2007).mkv",
        "/movies/Iron Man/Iron Man (2008).mkv",
        "/movies/Iron Man/Iron Man (2009).mkv",
        "/movies/Iron Man/Iron Man (2010).mkv",
        "/movies/Iron Man/Iron Man (2011).mkv",
    ]);
    assert_eq!(result.len(), 5);
    assert!(result[0].alternate_versions.is_empty());
}

#[test]
fn test_multi_version10() {
    let result = list(&[
        "/movies/Blade Runner (1982)/Blade Runner (1982) [Final Cut] [1080p HEVC AAC].mkv",
        "/movies/Blade Runner (1982)/Blade Runner (1982) [EE by ADM] [480p HEVC AAC,AAC,AAC].mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_multi_version11() {
    let result = list(&[
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) [1080p] Blu-ray.x264.DTS.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) [2160p] Blu-ray.x265.AAC.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_multi_version12() {
    let result = list(&[
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - Theatrical Release.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - Directors Cut.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 2160p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 720p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016).mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(
        main_path(&result[0]),
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016).mkv"
    );
    assert_eq!(result[0].alternate_versions.len(), 5);
    let expected = [
        " - 2160p.mkv",
        " - 1080p.mkv",
        " - 720p.mkv",
        " - Directors Cut.mkv",
        " - Theatrical Release.mkv",
    ];
    for (i, suffix) in expected.iter().enumerate() {
        assert_eq!(
            alt_path(&result[0], i),
            format!("/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016){suffix}")
        );
    }
}

#[test]
fn test_multi_version13() {
    let result = list(&[
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - Theatrical Release.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - Directors Cut.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 2160p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p Directors Cut.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 2160p Remux.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p Theatrical Release.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 720p.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p Remux.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 720p Directors Cut.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016) - 1080p High Bitrate.mkv",
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016).mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(
        main_path(&result[0]),
        "/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016).mkv"
    );
    assert_eq!(result[0].alternate_versions.len(), 11);
    let expected = [
        " - 2160p.mkv",
        " - 2160p Remux.mkv",
        " - 1080p.mkv",
        " - 1080p Directors Cut.mkv",
        " - 1080p High Bitrate.mkv",
        " - 1080p Remux.mkv",
        " - 1080p Theatrical Release.mkv",
        " - 720p.mkv",
        " - 720p Directors Cut.mkv",
        " - Directors Cut.mkv",
        " - Theatrical Release.mkv",
    ];
    for (i, suffix) in expected.iter().enumerate() {
        assert_eq!(
            alt_path(&result[0], i),
            format!("/movies/X-Men Apocalypse (2016)/X-Men Apocalypse (2016){suffix}")
        );
    }
}

#[test]
fn resolve_given_folder_name_with_brackets_and_hyphens_groups_based_on_folder_name() {
    let result = list(&[
        "/movies/John Wick - Kapitel 3 (2019) [imdbid=tt6146586]/John Wick - Kapitel 3 (2019) [imdbid=tt6146586] - Version 1.mkv",
        "/movies/John Wick - Kapitel 3 (2019) [imdbid=tt6146586]/John Wick - Kapitel 3 (2019) [imdbid=tt6146586] - Version 2.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn resolve_given_unclosed_brackets_does_not_group() {
    let result = list(&[
        "/movies/John Wick - Chapter 3 (2019)/John Wick - Chapter 3 (2019) [Version 1].mkv",
        "/movies/John Wick - Chapter 3 (2019)/John Wick - Chapter 3 (2019) [Version 2.mkv",
    ]);
    assert_eq!(result.len(), 2);
}

#[test]
fn test_empty_list() {
    assert!(resolve_videos(Vec::new(), true, true, "", false).is_empty());
}

#[test]
fn resolve_given_underscore_separator_groups_versions() {
    let result = list(&[
        "/movies/Movie (2020)/Movie (2020)_4K.mkv",
        "/movies/Movie (2020)/Movie (2020)_1080p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn resolve_given_dot_separator_groups_versions() {
    let result = list(&[
        "/movies/Movie (2020)/Movie (2020).UHD.mkv",
        "/movies/Movie (2020)/Movie (2020).1080p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_movie_stacking_with_part_naming() {
    let result = list(&["/movies/Movie/Movie part1.mkv", "/movies/Movie/Movie part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_dash_part_naming() {
    let result = list(&["/movies/Movie/Movie - part1.mkv", "/movies/Movie/Movie - part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_pt_naming() {
    let result = list(&["/movies/Movie/Movie.pt1.mkv", "/movies/Movie/Movie.pt2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_hyphen_no_spaces() {
    let result = list(&["/movies/Movie/Movie-part1.mkv", "/movies/Movie/Movie-part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_hyphen_no_spaces_and_version() {
    let result = list(&[
        "/movies/Movie/Movie-1080p-part1.mkv",
        "/movies/Movie/Movie-1080p-part2.mkv",
        "/movies/Movie/Movie-720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    // The stacked 1080p (2 files) is primary, 720p is alternate.
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_movie_multi_version_with_stacked_alternate() {
    // The folder-named file is primary, and an alternate version is itself a stack: it keeps all its files.
    let result = list(&[
        "/movies/Inception (2010)/Inception (2010).mkv",
        "/movies/Inception (2010)/Inception (2010) - 4k part1.mkv",
        "/movies/Inception (2010)/Inception (2010) - 4k part2.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 1);
    assert_eq!(main_path(&result[0]), "/movies/Inception (2010)/Inception (2010).mkv");
    assert_eq!(result[0].alternate_versions.len(), 1);
    let stacked = &result[0].alternate_versions[0];
    assert_eq!(stacked.files.len(), 2);
    assert!(stacked.files.iter().all(|f| f.path.contains("4k part")));
}

#[test]
fn test_multi_version_episode_disabled_by_default() {
    // Without the tvshows collection type, episodes fall through the movie path: folder-name eligibility fails.
    let result = list(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 2);
}

// Episode rows: collectionType tvshows, so the episode grouping is used.

fn list_tv(paths: &[&str]) -> Vec<Video> {
    resolve_videos(videos_of(paths, false), true, true, "", true)
}

fn episode<'a>(result: &'a [Video], tag: &str) -> &'a Video {
    result.iter().find(|r| r.files[0].path.contains(tag)).expect(tag)
}

#[test]
fn test_multi_version_episode_in_own_folder() {
    // Two versions of S01E01 in their own subfolder merge; 1080p is primary.
    let result = list_tv(&[
        "/TV/Dexter/Dexter - S01E01/Dexter - S01E01 - 1080p.mkv",
        "/TV/Dexter/Dexter - S01E01/Dexter - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(main_path(&result[0]).contains("1080p"));
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_mixed_season_folder() {
    let result = list_tv(&[
        "/TV/Dexter/Season 1/Dexter - S01E01 - 1080p.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E01 - 720p.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E02.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E03 - 1080p.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E03 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 3);
    let e01 = episode(&result, "S01E01");
    assert_eq!(e01.alternate_versions.len(), 1);
    assert!(main_path(e01).contains("1080p"));
    assert!(episode(&result, "S01E02").alternate_versions.is_empty());
    assert_eq!(episode(&result, "S01E03").alternate_versions.len(), 1);
}

#[test]
fn test_multi_version_episode_dont_collapse() {
    let result = list_tv(&[
        "/TV/Dexter/Season 1/Dexter - S01E01.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E02.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E03.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E04.mkv",
        "/TV/Dexter/Season 1/Dexter - S01E05.mkv",
    ]);
    assert_eq!(result.len(), 5);
    assert!(result.iter().all(|r| r.alternate_versions.is_empty()));
}

#[test]
fn test_multi_version_episode_with_version_suffix() {
    // Episodes with named versions (Aired/Uncensored).
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Aired.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Uncensored.mkv",
        "/TV/Show/Season 1/Show - S01E02 - Aired.mkv",
        "/TV/Show/Season 1/Show - S01E02 - Uncensored.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|r| r.alternate_versions.len() == 1));
}

#[test]
fn test_multi_version_episode_four_versions() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - VersionA.mkv",
        "/TV/Show/Season 1/Show - S01E01 - VersionB.mkv",
        "/TV/Show/Season 1/Show - S01E01 - VersionC.mkv",
        "/TV/Show/Season 1/Show - S01E01 - VersionD.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 3);
}

#[test]
fn test_multi_version_episode_with_resolutions() {
    // Resolution sorting works for episodes too: 2160p, then 1080p, then 720p.
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 2160p.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 2);
    assert!(main_path(&result[0]).contains("2160p"));
    assert!(alt_path(&result[0], 0).contains("1080p"));
    assert!(alt_path(&result[0], 1).contains("720p"));
}

#[test]
fn test_multi_version_episode_different_seasons() {
    // Same episode number in different seasons does not group.
    let result = list_tv(&["/TV/Show/Show - S01E01.mkv", "/TV/Show/Show - S02E01.mkv"]);
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|r| r.alternate_versions.is_empty()));
}

#[test]
fn test_multi_version_episode_same_number_different_title() {
    // Grouping keys on season and number only, so distinct titles still collapse: documented trade-off.
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Completely Different Title.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_multi_version_episode_with_title() {
    let result = list_tv(&[
        "/TV/Show/Show - S01E01/Show - S01E01 - Episode Title - 1080p.mkv",
        "/TV/Show/Show - S01E01/Show - S01E01 - Episode Title - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(main_path(&result[0]).contains("1080p"));
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_title_mixed_folder() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 1080p.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 720p.mkv",
        "/TV/Show/Season 1/Show - S01E02 - Second Episode - 1080p.mkv",
        "/TV/Show/Season 1/Show - S01E02 - Second Episode - 720p.mkv",
        "/TV/Show/Season 1/Show - S01E03 - Third Episode.mkv",
    ]);
    assert_eq!(result.len(), 3);
    assert_eq!(episode(&result, "S01E01").alternate_versions.len(), 1);
    assert_eq!(episode(&result, "S01E02").alternate_versions.len(), 1);
    assert!(episode(&result, "S01E03").alternate_versions.is_empty());
}

#[test]
fn test_multi_version_episode_in_season_subfolder() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01/Show - S01E01 - 1080p.mkv",
        "/TV/Show/Season 1/Show - S01E01/Show - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(main_path(&result[0]).contains("1080p"));
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_title_and_version_suffix() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot - Aired.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - Uncensored.mkv",
        "/TV/Show/Season 1/Show - S01E02 - The Getaway - Aired.mkv",
        "/TV/Show/Season 1/Show - S01E02 - The Getaway - Uncensored.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|r| r.alternate_versions.len() == 1));
}

#[test]
fn test_multi_version_episode_with_additional_parts_cd() {
    // A stacked episode (cd1/cd2) at 1080p is primary, the single-file 720p is alternate.
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p cd1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p cd2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_additional_parts_dash_part() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p - part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p - part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_additional_parts_pt() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p.pt1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p.pt2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_additional_parts_and_title() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 1080p part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 1080p part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_additional_parts_and_title_dash_separator() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 1080p - part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 1080p - part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot - 720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
    assert!(alt_path(&result[0], 0).contains("720p"));
}

#[test]
fn test_multi_version_episode_with_additional_parts_and_multiple_episodes() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p cd1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p cd2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
        "/TV/Show/Season 1/Show - S01E02 - Other.mkv",
    ]);
    assert_eq!(result.len(), 2);
    let e01 = episode(&result, "S01E01");
    assert_eq!(e01.files.len(), 2);
    assert_eq!(e01.alternate_versions.len(), 1);
    assert!(episode(&result, "S01E02").alternate_versions.is_empty());
}

#[test]
fn test_multi_version_episode_part_stack_alongside_single_file_resolutions() {
    // The multi-part stack (no resolution suffix) is preferred as primary.
    let result = list_tv(&[
        "/TV/Show/Season 1/S01E01 - 720p.mkv",
        "/TV/Show/Season 1/S01E01 - 1080p.mkv",
        "/TV/Show/Season 1/S01E01 - Part 1.mkv",
        "/TV/Show/Season 1/S01E01 - Part 2.mkv",
        "/TV/Show/Season 1/S01E01 - Part 3.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 3);
    assert!(result[0].files.iter().all(|f| f.path.contains("Part")));
    assert_eq!(result[0].alternate_versions.len(), 2);
    assert!(
        result[0]
            .alternate_versions
            .iter()
            .any(|v| v.files[0].path.contains("1080p"))
    );
    assert!(
        result[0]
            .alternate_versions
            .iter()
            .any(|v| v.files[0].path.contains("720p"))
    );
}

#[test]
fn test_multi_version_episode_two_part_stacks() {
    // The 1080p stack is primary, the 720p stack is kept as a multi-file alternate.
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p - part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p - part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p - part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p - part2.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert!(main_path(&result[0]).contains("1080p"));
    assert_eq!(result[0].alternate_versions.len(), 1);
    let alt = &result[0].alternate_versions[0];
    assert_eq!(alt.files.len(), 2);
    assert!(alt.files.iter().all(|f| f.path.contains("720p")));
}

#[test]
fn test_multi_version_episode_part_stack_with_trailer() {
    // A trailer is not pulled into the version group.
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - 1080p part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 1080p part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - 720p.mkv",
        "/TV/Show/Season 1/Show - S01E01-trailer.mp4",
    ]);
    assert_eq!(result.len(), 2);
    let episode = result.iter().find(|r| r.extra_type.is_none()).expect("episode");
    assert_eq!(episode.files.len(), 2);
    assert_eq!(episode.alternate_versions.len(), 1);
    assert!(alt_path(episode, 0).contains("720p"));
    let trailer = result.iter().find(|r| r.extra_type.is_some()).expect("trailer");
    assert_eq!(trailer.extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_episode_stacking_with_hyphen_no_spaces() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01-1080p-cd1.mkv",
        "/TV/Show/Season 1/Show - S01E01-1080p-cd2.mkv",
        "/TV/Show/Season 1/Show - S01E01-720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_episode_stacking_with_hyphen_no_spaces_and_title() {
    let result = list_tv(&[
        "/TV/Show/Season 1/Show - S01E01 - Pilot-1080p-part1.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot-1080p-part2.mkv",
        "/TV/Show/Season 1/Show - S01E01 - Pilot-720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_multi_version_episode_absolute_numbering_with_number_in_series_title() {
    // Every file parses as episode 2 (the "2" of the title): they are distinct episodes all the same.
    let result = list_tv(&[
        "/anime/IS Infinite Stratos 2/IS Infinite Stratos 2 - 01 - The Memory of a Summer (b6f40849).mkv",
        "/anime/IS Infinite Stratos 2/IS Infinite Stratos 2 - 02 - Heart Pain Killer (d8c0896c).mkv",
        "/anime/IS Infinite Stratos 2/IS Infinite Stratos 2 - 03 - Translucent Chord (4ecce3dd).mkv",
        "/anime/IS Infinite Stratos 2/IS Infinite Stratos 2 - 04 - The Mysterious Lady (837a1909).mkv",
    ]);
    assert_eq!(result.len(), 4);
    assert!(result.iter().all(|r| r.alternate_versions.is_empty()));
}

#[test]
fn test_multi_version_episode_absolute_numbering_dont_collapse() {
    // Plain absolute numbering: no season, so the files stay separate.
    let result = list_tv(&[
        "/anime/Bleach/Bleach - 001 - The Day I Became a Shinigami.mkv",
        "/anime/Bleach/Bleach - 002 - The Shinigami's Work.mkv",
        "/anime/Bleach/Bleach - 003 - The Older Brother's Wish.mkv",
    ]);
    assert_eq!(result.len(), 3);
    assert!(result.iter().all(|r| r.alternate_versions.is_empty()));
}
