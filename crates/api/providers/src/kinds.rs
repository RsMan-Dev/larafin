use larafin_configuration::ImageType;

const OMDB: &str = "The Open Movie Database";

const EMBEDDED: &str = "Embedded Image Extractor";

pub(crate) const GRABBER: &str = "Screen Grabber";

const VIDEO_IMAGES: [(ImageType, u32, u32); 7] = [(ImageType::Backdrop, 1, 1280), (ImageType::Art, 0, 0), (ImageType::Disc, 0, 0), (ImageType::Primary, 1, 0), (ImageType::Banner, 0, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0)];

/// An item type's providers: metadata fetchers, image fetchers, the image kinds they bring, the default image limits.
pub(crate) struct Kind {
    pub(crate) name: &'static str,
    pub(crate) metadata: &'static [&'static str],
    pub(crate) images: &'static [&'static str],
    pub(crate) supported: &'static [&'static str],
    pub(crate) defaults: &'static [(ImageType, u32, u32)],
}

const MOVIE: Kind = Kind { name: "Movie", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb", OMDB, EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo", "Thumb"], defaults: &VIDEO_IMAGES };

const SERIES: Kind = Kind { name: "Series", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb"], supported: &["Primary", "Backdrop", "Logo", "Thumb"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Art, 0, 0), (ImageType::Primary, 1, 0), (ImageType::Banner, 1, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0)] };

const SEASON: Kind = Kind { name: "Season", metadata: &["TheMovieDb"], images: &["TheMovieDb"], supported: &["Primary"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Primary, 1, 0), (ImageType::Banner, 0, 0), (ImageType::Thumb, 0, 0)] };

const EPISODE: Kind = Kind { name: "Episode", metadata: &["TheMovieDb", OMDB], images: &["TheMovieDb", OMDB, EMBEDDED, GRABBER], supported: &["Primary"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Primary, 1, 0)] };

const ARTIST: Kind = Kind { name: "MusicArtist", metadata: &["TheAudioDB", "MusicBrainz"], images: &["TheAudioDB"], supported: &["Primary", "Logo", "Banner", "Backdrop"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Banner, 0, 0), (ImageType::Art, 0, 0), (ImageType::Logo, 1, 0)] };

const ALBUM: Kind = Kind { name: "MusicAlbum", metadata: &["MusicBrainz", "TheAudioDB"], images: &["TheAudioDB"], supported: &["Primary", "Disc"], defaults: &[(ImageType::Backdrop, 0, 1280), (ImageType::Disc, 0, 0)] };

const AUDIO: Kind = Kind { name: "Audio", metadata: &[], images: &["Image Extractor"], supported: &["Primary"], defaults: &[] };

const MUSIC_VIDEO: Kind = Kind { name: "MusicVideo", metadata: &[], images: &[EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo"], defaults: &VIDEO_IMAGES };

const BOX_SET: Kind = Kind { name: "BoxSet", metadata: &["TheMovieDb"], images: &["TheMovieDb"], supported: &["Primary", "Backdrop", "Thumb"], defaults: &[(ImageType::Backdrop, 1, 1280), (ImageType::Primary, 1, 0), (ImageType::Thumb, 1, 0), (ImageType::Logo, 1, 0), (ImageType::Art, 0, 0), (ImageType::Disc, 0, 0), (ImageType::Banner, 0, 0)] };

const VIDEO: Kind = Kind { name: "Video", metadata: &[], images: &[EMBEDDED, GRABBER], supported: &["Primary", "Backdrop", "Logo"], defaults: &[] };

const PHOTO: Kind = bare("Photo");

const BOOK: Kind = bare("Book");

const PLAYLIST: Kind = bare("Playlist");

const fn bare(name: &'static str) -> Kind {
    Kind { name, metadata: &[], images: &[], supported: &[], defaults: &[] }
}

/// Jellyfin's `GetRepresentativeItemTypes`, with the local metadata format a library of that type reads and saves.
pub(crate) fn kinds(content: Option<&str>) -> (&'static [Kind], Option<&'static str>) {
    match content.map(str::to_lowercase).as_deref() {
        Some("movies") => (&[MOVIE], Some("Nfo")),
        Some("tvshows") => (&[SERIES, SEASON, EPISODE], Some("Nfo")),
        Some("music") => (&[ARTIST, ALBUM, AUDIO, MUSIC_VIDEO], Some("Nfo")),
        Some("musicvideos") => (&[MUSIC_VIDEO], Some("Nfo")),
        Some("homevideos" | "photos") => (&[VIDEO, PHOTO], Some("Nfo")),
        Some("boxsets") => (&[BOX_SET], Some("Emby Xml")),
        Some("books") => (&[BOOK], None),
        Some("playlists") => (&[PLAYLIST], None),
        _ => (&[SERIES, SEASON, EPISODE, MOVIE], Some("Nfo")),
    }
}
