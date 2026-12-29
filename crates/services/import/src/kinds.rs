//! Jellyfin's type names, image and stream kinds, and what each one maps to in our tables.

pub(crate) const IMAGE_TYPES: [&str; 13] = ["Primary", "Art", "Backdrop", "Banner", "Logo", "Thumb", "Disc", "Box", "Screenshot", "Menu", "Chapter", "BoxRear", "Profile"];

pub(crate) const STREAM_TYPES: [&str; 6] = ["Audio", "Video", "Subtitle", "EmbeddedImage", "Data", "Lyric"];

/// Suffixes of Jellyfin's type names of the persons, studios and genres a favorite can be on, with our kind of each.
pub(crate) const NAME_KINDS: [(&str, &str); 4] = [("Entities.Person", "Person"), ("Entities.Studio", "Studio"), ("Entities.Genre", "Genre"), ("Audio.MusicGenre", "MusicGenre")];

/// Suffixes of Jellyfin's type names that we import.
pub(crate) const KINDS: [(&str, &str); 15] = [
    ("Movies.Movie", "Movie"), ("TV.Series", "Series"), ("TV.Season", "Season"), ("TV.Episode", "Episode"), ("Movies.BoxSet", "BoxSet"),
    ("Audio.MusicArtist", "MusicArtist"), ("Audio.MusicAlbum", "MusicAlbum"), ("Audio.Audio", "Audio"), ("Entities.AudioBook", "AudioBook"), ("Entities.Book", "Book"),
    ("Entities.Photo", "Photo"), ("Entities.PhotoAlbum", "PhotoAlbum"), ("Entities.MusicVideo", "MusicVideo"), ("Entities.Video", "Video"), ("Playlists.Playlist", "Playlist"),
];

/// Kinds whose Jellyfin parent we keep as ours when it is imported too.
pub(crate) const PARENTED: [&str; 7] = ["Season", "Episode", "MusicAlbum", "Audio", "Photo", "PhotoAlbum", "Video"];

/// Suffixes of the type names an extra can have, kept only with an owner.
pub(crate) const EXTRA_KINDS: [(&str, &str); 3] = [("Entities.Trailer", "Trailer"), ("Entities.Video", "Video"), ("Audio.Audio", "Audio")];

/// Jellyfin's `BaseItemExtraType`, by value.
pub(crate) const EXTRA_TYPES: [&str; 12] = ["Unknown", "Clip", "Trailer", "BehindTheScenes", "DeletedScene", "Interview", "Scene", "Sample", "ThemeSong", "ThemeVideo", "Featurette", "Short"];

/// Where a special airs, and the last episode of a multi-episode file, as Jellyfin names them in an episode's `Data` JSON.
pub const AIRS: [&str; 4] = ["AirsBeforeSeasonNumber", "AirsAfterSeasonNumber", "AirsBeforeEpisodeNumber", "IndexNumberEnd"];
