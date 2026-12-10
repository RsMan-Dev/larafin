# Import from Jellyfin 10.11 and 12 (`jellyfin:import`)

Source: Jellyfin's SQLite database (`JELLYFIN_DATABASE_URL`, connection `jellyfin`, read-only) and its config folder (`JELLYFIN_CONFIG_DIR`, default `storage/dev/jfconfig`). Writes in batches of 500, in one transaction, through the query builder (never through the models: `User` would re-hash the passwords). Jellyfin GUIDs (`A61C9F9D-7C56-…`) are kept as they are.

## Imported types
`BaseItems.Type`: `…Movies.Movie`→`Movie`, `…TV.Series`→`Series`, `…TV.Season`→`Season`, `…TV.Episode`→`Episode`,
`…Movies.BoxSet`→`BoxSet`, and under their short name MusicArtist, MusicAlbum, Audio, AudioBook, Book, Photo, PhotoAlbum,
MusicVideo, Video, `…Playlists.Playlist`→`Playlist`. A MusicArtist without a path (taken from tags) is ignored: the scan rebuilds it. The rest is ignored.

## Libraries
One per line `…Entities.CollectionFolder` (Id, Name). Paths: `<Path>` tags of
`<config>/root/default/<Name>/options.xml`, kept if they are under `JELLYFIN_MEDIA_ROOT` (default `/media`), stored without that prefix (`["movies"]`).
No path under this root: ignored. kind = the `<type>.collection` file in the same folder (tvshows, music, books,
boxsets; homevideos→photos; mixed or missing→movies). options = `options.xml` typed by `LibraryOptions`, without `PathInfos`.

## Items
- library_id: the library whose path is a prefix of the item's path (none for BoxSet).
- parent_id = ParentId for Season and Episode, null otherwise; series_id = SeriesId for Season and Episode.
- name, sort_name (fallback Name), original_title, overview, tagline (`Tagline`), year (`ProductionYear`), index_number,
  parent_index_number, runtime_seconds (`RunTimeTicks` / 10 000 000, rounded), community_rating, critic_rating, official_rating, size.
- original_language: `OriginalLanguage` (column of Jellyfin 12, absent in 10.11: null).
- path: Path without the root (null otherwise). premiere_date, end_date: date part. created_at = DateCreated
  (`2025-12-20 14:46:43.5205865`, fraction truncated).
- studios, tags: columns `Studios`, `Tags` split on `|` → JSON array, null if empty.
- provider_ids: `BaseItemProviders` (ProviderId → ProviderValue), null if none.
- images: `BaseItemImageInfos` → `[{type, disk, path, blurhash, width, height, modified}]` (modified in Unix seconds).
  ImageType: 0 Primary, 1 Art, 2 Backdrop, 3 Banner, 4 Logo, 5 Thumb, 6 Disc, 7 Box, 8 Screenshot, 9 Menu, 10 Chapter,
  11 BoxRear, 12 Profile. Paths: `/config/x`→(`jellyfin`, `x`); `%MetadataPath%/x`→(`jellyfin`, `metadata/x`);
  `%AppDataPath%/x`→(`jellyfin`, `data/x`); `<JELLYFIN_MEDIA_ROOT>/x`→(`media`, `x`); otherwise the image is ignored.
- media (Movie, Episode): `{container, streams, chapters}`. container = file extension in lowercase. streams:
  `MediaStreamInfos` per StreamIndex, keys in snake_case (`is_default`, `bit_rate`…), nulls omitted: Index, Type written as a name (0→"Audio", 1→"Video",
  2→"Subtitle", 3→"EmbeddedImage", 4→"Data", 5→"Lyric"), Codec, Language, Title, IsDefault, IsForced, IsExternal,
  IsHearingImpaired, Channels, ChannelLayout, BitRate, BitDepth, SampleRate, Width, Height, AverageFrameRate,
  RealFrameRate, Profile, Level, PixelFormat, ColorPrimaries, ColorSpace, ColorTransfer, AspectRatio, IsInterlaced,
  Path (same rule), IsOriginal (Jellyfin 12 only). chapters: `Chapters` per ChapterIndex → `{start_seconds, name}` (StartPositionTicks / 10 000 000, float).
  The column names listed above are Jellyfin's; they are written in snake_case (`AverageFrameRate`→`average_frame_rate`).

## Genres, people
- `ItemValues` Type=2 (Value) + `ItemValuesMap` → `genres` (id = ItemValueId) and `genre_item`, imported items only.
- `Peoples` + `PeopleBaseItemMap` (Role, ListOrder) → `people`, `item_person` (kind = PersonType, position = ListOrder
  or 0), referenced people only. people.images: images of the BaseItem `…Entities.Person` with the same Name.
- Members of BoxSets and Playlists: table `LinkedChildren` (Jellyfin 12) or `LinkedChildren` of the JSON `Data` (10.11,
  by ItemId or by path) → `collection_item`, `playlist_entries` (order kept). `Data.OwnerUserId`, `Shares` →
  `playlist_users`; `Data.OpenAccess` → open_access.

## Users, devices, playback state
- users: Id, Username→name, Password copied raw (`$PBKDF2-SHA512$…`, re-hashed by Laravel at the first login), last_login_at, last_activity_at. is_admin: `Permissions` row (UserId, Kind=0, Value=1); is_disabled: Kind=2.
- devices: rows with a non-empty AccessToken, imported user; access_token = SHA-256 hex (`jellyfin::auth::hash`).
- user_item: `UserData` on imported items (played, play_count, position_seconds (`PlaybackPositionTicks` / 10 000 000, rounded), is_favorite, last_played_at,
  audio_stream_index, subtitle_stream_index); duplicate (UserId, ItemId) → most recent LastPlayedDate.
- API keys: `ApiKeys` → device of the first administrator (`api-key-<8 characters>`), as `POST /Auth/Keys` does.
- display_preferences: `DisplayPreferences` + `ItemDisplayPreferences` + `CustomItemDisplayPreferences` + `HomeSection`
  grouped by (user, ItemId, client); key `usersettings` recognized by its MD5, the others keep the ItemId.

## Server settings
Each `*.xml` of `JELLYFIN_SETTINGS_DIR` (default `<JELLYFIN_CONFIG_DIR>/config`) becomes the section of the same name
(`system`, `encoding`, `network`…), typed by its default values, written to `jellyfin/configuration/<name>.json`.

## Sign-ins and ServerId
Devices (with their access token, stored hashed), API keys and the PBKDF2 password hashes are imported as they are: a client signed in to Jellyfin stays signed in, and a password is checked against the Jellyfin hash then re-hashed on its first use.
The ServerId is read from `<JELLYFIN_CONFIG_DIR>/data/device.txt` and kept in `storage/app/server_id`; when it differs from `SERVER_ID`, the import says so: set `SERVER_ID` to that value so that clients keep their server identity.

## Return to Jellyfin (`jellyfin:export`)

`JELLYFIN_DATABASE_URL` points to the database of a new Jellyfin, started once then stopped, with the same data and media paths as the old one: the ids of collections and playlists depend on them.

1. Jellyfin stopped, `jellyfin:export` writes the accounts (original Jellyfin password, rights, preferences, time schedules), the API keys and the display preferences. Accounts larafin does not have are deleted. A temporary key `larafin-export` is created for the next step.
2. Jellyfin started, `jellyfin:export --server=<url>` sends back through the API the dashboard settings, creates the libraries with their options, waits for the end of the scan, then recreates the collections and playlists (owner, shares, visibility), closes the startup wizard and deletes the temporary key.
3. Jellyfin stopped again, `jellyfin:export` writes the playback state: positions, played, favorites, ratings, chosen audio and subtitle tracks, which Jellyfin's API does not fully carry.

Devices and sessions are not recreated: each client reconnects once. Checked on Jellyfin 12.4: 53 points out of 54 identical to the original, the remaining difference being the device list.
