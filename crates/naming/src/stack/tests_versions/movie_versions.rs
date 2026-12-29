use super::*;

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
