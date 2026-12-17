-- Minimal Jellyfin 10.11 schema: only the tables and columns jellyfin:import reads.
CREATE TABLE "BaseItems" ("Id" TEXT NOT NULL, "Type" TEXT NOT NULL, "Name" TEXT, "SortName" TEXT, "OriginalTitle" TEXT, "Overview" TEXT, "Tagline" TEXT, "Path" TEXT, "ProductionYear" INTEGER, "PremiereDate" TEXT, "EndDate" TEXT, "IndexNumber" INTEGER, "ParentIndexNumber" INTEGER, "RunTimeTicks" INTEGER, "CommunityRating" REAL, "CriticRating" REAL, "OfficialRating" TEXT, "Size" INTEGER, "Studios" TEXT, "Tags" TEXT, "ParentId" TEXT, "SeriesId" TEXT, "DateCreated" TEXT, "Data" TEXT, "OwnerId" TEXT, "ExtraType" INTEGER, "Artists" TEXT, "AlbumArtists" TEXT, "Album" TEXT, "DateLastRefreshed" TEXT);
CREATE TABLE "BaseItemImageInfos" ("ItemId" TEXT NOT NULL, "ImageType" INTEGER NOT NULL, "Path" TEXT NOT NULL, "Blurhash" BLOB, "Width" INTEGER NOT NULL, "Height" INTEGER NOT NULL, "DateModified" TEXT);
CREATE TABLE "BaseItemProviders" ("ItemId" TEXT NOT NULL, "ProviderId" TEXT NOT NULL, "ProviderValue" TEXT NOT NULL);
CREATE TABLE "MediaStreamInfos" ("ItemId" TEXT NOT NULL, "StreamIndex" INTEGER NOT NULL, "StreamType" INTEGER NOT NULL, "Codec" TEXT, "Language" TEXT, "Title" TEXT, "IsDefault" INTEGER NOT NULL, "IsForced" INTEGER NOT NULL, "IsExternal" INTEGER NOT NULL, "IsHearingImpaired" INTEGER, "Channels" INTEGER, "ChannelLayout" TEXT, "BitRate" INTEGER, "BitDepth" INTEGER, "SampleRate" INTEGER, "Width" INTEGER, "Height" INTEGER, "AverageFrameRate" REAL, "RealFrameRate" REAL, "Profile" TEXT, "Level" REAL, "PixelFormat" TEXT, "ColorPrimaries" TEXT, "ColorSpace" TEXT, "ColorTransfer" TEXT, "AspectRatio" TEXT, "IsInterlaced" INTEGER, "Path" TEXT, "RefFrames" INTEGER, "TimeBase" TEXT);
CREATE TABLE "Chapters" ("ItemId" TEXT NOT NULL, "ChapterIndex" INTEGER NOT NULL, "StartPositionTicks" INTEGER NOT NULL, "Name" TEXT);
CREATE TABLE "ItemValues" ("ItemValueId" TEXT NOT NULL, "Type" INTEGER NOT NULL, "Value" TEXT NOT NULL);
CREATE TABLE "ItemValuesMap" ("ItemId" TEXT NOT NULL, "ItemValueId" TEXT NOT NULL);
CREATE TABLE "Peoples" ("Id" TEXT NOT NULL, "Name" TEXT NOT NULL, "PersonType" TEXT);
CREATE TABLE "PeopleBaseItemMap" ("ItemId" TEXT NOT NULL, "PeopleId" TEXT NOT NULL, "Role" TEXT NOT NULL, "ListOrder" INTEGER);
CREATE TABLE "Users" ("Id" TEXT NOT NULL, "Username" TEXT NOT NULL, "Password" TEXT, "LastLoginDate" TEXT, "LastActivityDate" TEXT,
  "EnableUserPreferenceAccess" INTEGER NOT NULL DEFAULT 1, "InvalidLoginAttemptCount" INTEGER NOT NULL DEFAULT 0, "LoginAttemptsBeforeLockout" INTEGER, "MaxActiveSessions" INTEGER NOT NULL DEFAULT 0,
  "RemoteClientBitrateLimit" INTEGER, "MaxParentalRatingScore" INTEGER, "MaxParentalRatingSubScore" INTEGER, "SyncPlayAccess" INTEGER NOT NULL DEFAULT 0,
  "AudioLanguagePreference" TEXT DEFAULT 'fra', "SubtitleLanguagePreference" TEXT, "CastReceiverId" TEXT, "SubtitleMode" INTEGER NOT NULL DEFAULT 4,
  "PlayDefaultAudioTrack" INTEGER NOT NULL DEFAULT 1, "DisplayCollectionsView" INTEGER NOT NULL DEFAULT 0, "DisplayMissingEpisodes" INTEGER NOT NULL DEFAULT 0,
  "EnableLocalPassword" INTEGER NOT NULL DEFAULT 0, "HidePlayedInLatest" INTEGER NOT NULL DEFAULT 1, "RememberAudioSelections" INTEGER NOT NULL DEFAULT 1,
  "RememberSubtitleSelections" INTEGER NOT NULL DEFAULT 1, "EnableNextEpisodeAutoPlay" INTEGER NOT NULL DEFAULT 1,
  "AuthenticationProviderId" TEXT NOT NULL DEFAULT 'Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider',
  "PasswordResetProviderId" TEXT NOT NULL DEFAULT 'Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider');
CREATE TABLE "Permissions" ("UserId" TEXT, "Kind" INTEGER NOT NULL, "Value" INTEGER NOT NULL);
CREATE TABLE "AccessSchedules" ("Id" INTEGER PRIMARY KEY, "UserId" TEXT NOT NULL, "DayOfWeek" INTEGER NOT NULL, "StartHour" REAL NOT NULL, "EndHour" REAL NOT NULL);
CREATE TABLE "Preferences" ("UserId" TEXT, "Kind" INTEGER NOT NULL, "Value" TEXT NOT NULL);
CREATE TABLE "Devices" ("Id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT, "UserId" TEXT NOT NULL, "AccessToken" TEXT NOT NULL, "AppName" TEXT NOT NULL, "AppVersion" TEXT NOT NULL, "DeviceName" TEXT NOT NULL, "DeviceId" TEXT NOT NULL, "IsActive" INTEGER NOT NULL, "DateCreated" TEXT NOT NULL, "DateModified" TEXT NOT NULL, "DateLastActivity" TEXT NOT NULL);
CREATE TABLE "ApiKeys" ("Id" INTEGER PRIMARY KEY, "DateCreated" TEXT NOT NULL, "DateLastActivity" TEXT NOT NULL, "Name" TEXT NOT NULL, "AccessToken" TEXT NOT NULL);
CREATE TABLE "DisplayPreferences" ("Id" INTEGER PRIMARY KEY, "UserId" TEXT NOT NULL, "Client" TEXT NOT NULL, "ShowSidebar" INTEGER NOT NULL, "ShowBackdrop" INTEGER NOT NULL, "ScrollDirection" INTEGER NOT NULL, "IndexBy" INTEGER, "SkipForwardLength" INTEGER NOT NULL, "SkipBackwardLength" INTEGER NOT NULL, "ChromecastVersion" INTEGER NOT NULL, "EnableNextVideoInfoOverlay" INTEGER NOT NULL, "DashboardTheme" TEXT, "TvHome" TEXT, "ItemId" TEXT NOT NULL);
CREATE TABLE "ItemDisplayPreferences" ("Id" INTEGER PRIMARY KEY, "UserId" TEXT NOT NULL, "ItemId" TEXT NOT NULL, "Client" TEXT NOT NULL, "ViewType" INTEGER NOT NULL, "RememberIndexing" INTEGER NOT NULL, "IndexBy" INTEGER, "RememberSorting" INTEGER NOT NULL, "SortBy" TEXT NOT NULL, "SortOrder" INTEGER NOT NULL);
CREATE TABLE "CustomItemDisplayPreferences" ("Id" INTEGER PRIMARY KEY, "Client" TEXT NOT NULL, "ItemId" TEXT NOT NULL, "Key" TEXT NOT NULL, "UserId" TEXT NOT NULL, "Value" TEXT);
CREATE TABLE "HomeSection" ("Id" INTEGER PRIMARY KEY, "DisplayPreferencesId" INTEGER NOT NULL, "Order" INTEGER NOT NULL, "Type" INTEGER NOT NULL);
CREATE TABLE "UserData" ("ItemId" TEXT NOT NULL, "UserId" TEXT NOT NULL, "CustomDataKey" TEXT NOT NULL DEFAULT '', "AudioStreamIndex" INTEGER, "IsFavorite" INTEGER NOT NULL, "LastPlayedDate" TEXT, "PlayCount" INTEGER NOT NULL, "PlaybackPositionTicks" INTEGER NOT NULL, "Played" INTEGER NOT NULL, "SubtitleStreamIndex" INTEGER, "Likes" INTEGER, "Rating" REAL);

INSERT INTO "BaseItems" ("Id", "Type", "Name", "SortName", "OriginalTitle", "Overview", "Tagline", "Path", "ProductionYear", "PremiereDate", "EndDate", "IndexNumber", "ParentIndexNumber", "RunTimeTicks", "CommunityRating", "CriticRating", "OfficialRating", "Size", "Studios", "Tags", "ParentId", "SeriesId", "DateCreated") VALUES
('0a000000-0000-0000-0000-000000000001', 'MediaBrowser.Controller.Entities.CollectionFolder', 'Films', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, '2025-12-20 14:46:43.5205865'),
('0a000000-0000-0000-0000-000000000002', 'MediaBrowser.Controller.Entities.Movies.Movie', 'Alien', 'Alien', 'Alien (original)', 'In space, no one can hear you scream.', 'Nostromo', '/media/movies/Alien.mkv', 1979, '1979-05-25 00:00:00', NULL, NULL, NULL, 70200000000, 8.4, NULL, NULL, 1234567, 'Brandywine|20th Century Fox', 'classic|sci-fi', NULL, NULL, '2025-12-20 14:46:43.5205865'),
('0a000000-0000-0000-0000-000000000003', 'MediaBrowser.Controller.Entities.TV.Series', 'Show', 'Show', NULL, NULL, NULL, '/media/movies/Show', 2020, '2020-01-01 00:00:00', NULL, NULL, NULL, NULL, NULL, NULL, 'TV-14', NULL, NULL, NULL, NULL, NULL, '2025-12-20 14:46:43.5205865'),
('0a000000-0000-0000-0000-000000000004', 'MediaBrowser.Controller.Entities.TV.Season', 'Season 1', 'Season 1', NULL, NULL, NULL, '/media/movies/Show/Season 1', NULL, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, '0a000000-0000-0000-0000-000000000003', '0a000000-0000-0000-0000-000000000003', '2025-12-20 14:46:43.5205865'),
('0a000000-0000-0000-0000-000000000005', 'MediaBrowser.Controller.Entities.TV.Episode', 'Pilot', 'Pilot', NULL, NULL, NULL, '/media/movies/Show/Season 1/S01E01.mkv', NULL, NULL, NULL, 1, 1, 27000000000, NULL, NULL, NULL, NULL, NULL, NULL, '0a000000-0000-0000-0000-000000000004', '0a000000-0000-0000-0000-000000000003', '2025-12-20 14:46:43.5205865');

INSERT INTO "BaseItems" ("Id", "Type", "Name", "SortName", "Path", "Data") VALUES
('0a000000-0000-0000-0000-000000000006', 'MediaBrowser.Controller.Entities.Movies.BoxSet', 'Alien - Saga', 'Alien - Saga', '/config/data/collections/Alien [boxset]', '{"LinkedChildren":[{"Path":"/media/movies/Alien.mkv","Type":"Manual"},{"Path":"/media/movies/Gone.mkv","Type":"Manual"}]}'),
('0a000000-0000-0000-0000-000000000010', 'MediaBrowser.Controller.Playlists.Playlist', 'Soirée', 'Soirée', '/config/data/playlists/Soirée', '{"OwnerUserId":"0D000000-0000-0000-0000-000000000001","OpenAccess":true,"Shares":[],"LinkedChildren":[{"Path":"/media/movies/Loose.mkv","Type":"Manual"},{"Path":"/media/movies/Alien.mkv","Type":"Manual"}]}'),
('0e000000-0000-0000-0000-000000000001', 'MediaBrowser.Controller.Entities.Person', 'Sigourney Weaver', 'Sigourney Weaver', NULL, NULL),
('0e000000-0000-0000-0000-000000000002', 'MediaBrowser.Controller.Entities.Person', 'Lance Henriksen', 'Lance Henriksen', NULL, NULL);

INSERT INTO "BaseItems" ("Id", "Type", "Name", "SortName", "Path", "OwnerId", "ExtraType") VALUES
('0a000000-0000-0000-0000-000000000007', 'MediaBrowser.Controller.Entities.Trailer', 'Trailer', 'Trailer', '/media/movies/Alien-trailer.mkv', '0a000000-0000-0000-0000-000000000002', 2),
('0a000000-0000-0000-0000-000000000008', 'MediaBrowser.Controller.Entities.Audio.Audio', 'theme', 'theme', '/media/movies/Show/theme.mp3', '0a000000-0000-0000-0000-000000000003', 8),
('0a000000-0000-0000-0000-000000000009', 'MediaBrowser.Controller.Entities.Video', 'Loose', 'Loose', '/media/movies/Loose.mkv', NULL, NULL);

INSERT INTO "BaseItemImageInfos" ("ItemId", "ImageType", "Path", "Blurhash", "Width", "Height", "DateModified") VALUES
('0a000000-0000-0000-0000-000000000002', 0, '%MetadataPath%/movies/alien.jpg', CAST('LKO2?U%2Tw=w' AS BLOB), 1000, 1500, '2025-12-20 14:46:43');

INSERT INTO "BaseItemProviders" ("ItemId", "ProviderId", "ProviderValue") VALUES
('0a000000-0000-0000-0000-000000000002', 'Imdb', 'tt0078748');

INSERT INTO "MediaStreamInfos" ("ItemId", "StreamIndex", "StreamType", "Codec", "Language", "Title", "IsDefault", "IsForced", "IsExternal", "IsHearingImpaired", "Channels", "ChannelLayout", "BitRate", "BitDepth", "SampleRate", "Width", "Height", "AverageFrameRate", "RealFrameRate", "Profile", "Level", "PixelFormat", "ColorPrimaries", "ColorSpace", "ColorTransfer", "AspectRatio", "IsInterlaced", "Path", "RefFrames", "TimeBase") VALUES
('0a000000-0000-0000-0000-000000000002', 0, 1, 'h264', NULL, NULL, 1, 0, 0, NULL, NULL, NULL, 8000000, 8, NULL, 1920, 1080, 23.976, 23.976, 'High', 41, 'yuv420p', NULL, NULL, NULL, NULL, 0, NULL, 1, '1/1000');

INSERT INTO "Chapters" ("ItemId", "ChapterIndex", "StartPositionTicks", "Name") VALUES
('0a000000-0000-0000-0000-000000000002', 0, 0, 'Opening');

INSERT INTO "ItemValues" ("ItemValueId", "Type", "Value") VALUES
('0b000000-0000-0000-0000-000000000001', 2, 'Science Fiction');

INSERT INTO "ItemValuesMap" ("ItemId", "ItemValueId") VALUES
('0a000000-0000-0000-0000-000000000002', '0b000000-0000-0000-0000-000000000001');

INSERT INTO "Peoples" ("Id", "Name", "PersonType") VALUES
('0c000000-0000-0000-0000-000000000001', 'sigourney weaver', 'Actor'),
('0c000000-0000-0000-0000-000000000002', 'Sigourney Weaver', 'GuestStar'),
('0c000000-0000-0000-0000-000000000003', 'Lance Henriksen', 'Actor');

INSERT INTO "PeopleBaseItemMap" ("ItemId", "PeopleId", "Role", "ListOrder") VALUES
('0a000000-0000-0000-0000-000000000002', '0c000000-0000-0000-0000-000000000001', 'Ripley', 0),
('0a000000-0000-0000-0000-000000000005', '0c000000-0000-0000-0000-000000000002', 'Herself', 1);

INSERT INTO "Users" ("Id", "Username", "Password", "LastLoginDate", "LastActivityDate") VALUES
('0D000000-0000-0000-0000-000000000001', 'alice', '$PBKDF2-SHA512$iterations=210000$06623DE470A637B42E9EDFC039BC5310$9FB062C2D984264D9050DC6FF67F2B9327D8F5340B31EF2C2D39292E9B73EE7F16AB01EC5E7FFD1A7C65685325AA942FC5FC985E53A7E24670D58AF9F7028426', '2026-01-02 09:00:00', '2026-01-02 10:00:00');

UPDATE "Users" SET "MaxParentalRatingScore" = 13 WHERE "Username" = 'alice';

INSERT INTO "Permissions" ("UserId", "Kind", "Value") VALUES
('0D000000-0000-0000-0000-000000000001', 0, 1),
('0D000000-0000-0000-0000-000000000001', 10, 1),
('0D000000-0000-0000-0000-000000000001', 16, 0),
(NULL, 16, 1);

INSERT INTO "Preferences" ("UserId", "Kind", "Value") VALUES
('0D000000-0000-0000-0000-000000000001', 5, '9d7ad6af-e9af-a2da-b1a2-f6e00ad28fa6'),
('0D000000-0000-0000-0000-000000000001', 0, '');

INSERT INTO "Devices" ("UserId", "AccessToken", "AppName", "AppVersion", "DeviceName", "DeviceId", "IsActive", "DateCreated", "DateModified", "DateLastActivity") VALUES
('0D000000-0000-0000-0000-000000000001', 'jeton', 'Jellyfin Web', '10.11.0', 'Chrome', 'device-1', 0, '2026-01-01 08:00:00.8500676', '2026-01-01 08:00:00.8500676', '2026-01-02 10:00:00.8500676');

INSERT INTO "UserData" ("ItemId", "UserId", "CustomDataKey", "AudioStreamIndex", "IsFavorite", "LastPlayedDate", "PlayCount", "PlaybackPositionTicks", "Played", "SubtitleStreamIndex") VALUES
('0a000000-0000-0000-0000-000000000002', '0D000000-0000-0000-0000-000000000001', '949', 0, 1, '2026-01-02 10:00:00', 2, 12345000000, 0, NULL),
('0a000000-0000-0000-0000-000000000002', '0D000000-0000-0000-0000-000000000001', '0a000000-0000-0000-0000-000000000002', 0, 0, '2026-01-03 10:00:00', 1, 600000000, 0, NULL);

INSERT INTO "ApiKeys" ("DateCreated", "DateLastActivity", "Name", "AccessToken") VALUES
('2026-01-01 08:00:00', '2026-01-02 08:00:00', 'Domotique', 'cle-de-test-0123456789');

INSERT INTO "DisplayPreferences" ("Id", "UserId", "Client", "ShowSidebar", "ShowBackdrop", "ScrollDirection", "IndexBy", "SkipForwardLength", "SkipBackwardLength", "ChromecastVersion", "EnableNextVideoInfoOverlay", "DashboardTheme", "TvHome", "ItemId") VALUES
(1, '0D000000-0000-0000-0000-000000000001', 'emby', 0, 1, 1, NULL, 30000, 10000, 0, 1, '', '', '3CE5B65D-E116-D731-65D1-EFC4A30EC35C');

INSERT INTO "HomeSection" ("DisplayPreferencesId", "Order", "Type") VALUES
(1, 0, 4), (1, 1, 6);

INSERT INTO "CustomItemDisplayPreferences" ("Client", "ItemId", "Key", "UserId", "Value") VALUES
('emby', '3CE5B65D-E116-D731-65D1-EFC4A30EC35C', 'enableBackdrops', '0D000000-0000-0000-0000-000000000001', 'True');

INSERT INTO "AccessSchedules" ("UserId", "DayOfWeek", "StartHour", "EndHour") VALUES
('0D000000-0000-0000-0000-000000000001', 8, 18.0, 22.5);
