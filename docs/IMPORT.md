# Import depuis Jellyfin 10.11 et 12 (`jellyfin:import`)

Source : la base SQLite de Jellyfin (`JELLYFIN_DATABASE_URL`, connexion `jellyfin`, lecture seule) et son dossier de
config (`JELLYFIN_CONFIG_DIR`, défaut `storage/dev/jfconfig`). Écriture en lots de 500, une transaction, par le query builder
(jamais par les modèles : `User` re-hacherait les mots de passe). Les GUID Jellyfin (`A61C9F9D-7C56-…`) sont gardés tels quels.

## Types importés
`BaseItems.Type` : `…Movies.Movie`→`Movie`, `…TV.Series`→`Series`, `…TV.Season`→`Season`, `…TV.Episode`→`Episode`,
`…Movies.BoxSet`→`BoxSet`, et sous leur nom court MusicArtist, MusicAlbum, Audio, AudioBook, Book, Photo, PhotoAlbum,
MusicVideo, Video, `…Playlists.Playlist`→`Playlist`. Un MusicArtist sans chemin (tiré des tags) est ignoré : le scan le refait. Le reste est ignoré.

## Bibliothèques
Une par ligne `…Entities.CollectionFolder` (Id, Name). Chemins : balises `<Path>` de
`<config>/root/default/<Name>/options.xml`, gardés s'ils sont sous `JELLYFIN_MEDIA_ROOT` (défaut `/media`), stockés sans ce préfixe (`["movies"]`).
Sans chemin sous cette racine : ignorée. kind = fichier `<type>.collection` du même dossier (tvshows, music, books,
boxsets ; homevideos→photos ; mixed ou absent→movies). options = `options.xml` typé par `LibraryOptions`, sans `PathInfos`.

## Items
- library_id : bibliothèque dont un chemin préfixe le chemin de l'item (aucune pour BoxSet).
- parent_id = ParentId pour Season et Episode, null sinon ; series_id = SeriesId pour Season et Episode.
- name, sort_name (repli Name), original_title, overview, tagline (`Tagline`), year (`ProductionYear`), index_number,
  parent_index_number, runtime_seconds (`RunTimeTicks` / 10 000 000, arrondi), community_rating, critic_rating, official_rating, size.
- original_language : `OriginalLanguage` (colonne de Jellyfin 12, absente en 10.11 : null).
- path : Path sans la racine (null sinon). premiere_date, end_date : partie date. created_at = DateCreated
  (`2025-12-20 14:46:43.5205865`, fraction tronquée).
- studios, tags : colonnes `Studios`, `Tags` séparées par `|` → tableau JSON, null si vide.
- provider_ids : `BaseItemProviders` (ProviderId → ProviderValue), null si aucun.
- images : `BaseItemImageInfos` → `[{type, disk, path, blurhash, width, height, modified}]` (modified en secondes Unix).
  ImageType : 0 Primary, 1 Art, 2 Backdrop, 3 Banner, 4 Logo, 5 Thumb, 6 Disc, 7 Box, 8 Screenshot, 9 Menu, 10 Chapter,
  11 BoxRear, 12 Profile. Chemins : `/config/x`→(`jellyfin`, `x`) ; `%MetadataPath%/x`→(`jellyfin`, `metadata/x`) ;
  `%AppDataPath%/x`→(`jellyfin`, `data/x`) ; `<JELLYFIN_MEDIA_ROOT>/x`→(`media`, `x`) ; sinon image ignorée.
- media (Movie, Episode) : `{container, streams, chapters}`. container = extension du fichier en minuscules. streams :
  `MediaStreamInfos` par StreamIndex, clés en snake_case (`is_default`, `bit_rate`…), nulls omis : Index, Type écrit en nom (0→"Audio", 1→"Video",
  2→"Subtitle", 3→"EmbeddedImage", 4→"Data", 5→"Lyric"), Codec, Language, Title, IsDefault, IsForced, IsExternal,
  IsHearingImpaired, Channels, ChannelLayout, BitRate, BitDepth, SampleRate, Width, Height, AverageFrameRate,
  RealFrameRate, Profile, Level, PixelFormat, ColorPrimaries, ColorSpace, ColorTransfer, AspectRatio, IsInterlaced,
  Path (même règle), IsOriginal (Jellyfin 12 seulement). chapters : `Chapters` par ChapterIndex → `{start_seconds, name}` (StartPositionTicks / 10 000 000, flottant).
  Les noms de colonnes listés ci-dessus sont ceux de Jellyfin ; on les écrit en snake_case (`AverageFrameRate`→`average_frame_rate`).

## Genres, personnes
- `ItemValues` Type=2 (Value) + `ItemValuesMap` → `genres` (id = ItemValueId) et `genre_item`, items importés seulement.
- `Peoples` + `PeopleBaseItemMap` (Role, ListOrder) → `people`, `item_person` (kind = PersonType, position = ListOrder
  ou 0), personnes référencées seulement. people.images : images du BaseItem `…Entities.Person` de même Name.
- Membres des BoxSet et des Playlist : table `LinkedChildren` (Jellyfin 12) ou `LinkedChildren` du JSON `Data` (10.11,
  par ItemId ou par chemin) → `collection_item`, `playlist_entries` (ordre gardé). `Data.OwnerUserId`, `Shares` →
  `playlist_users` ; `Data.OpenAccess` → open_access.

## Utilisateurs, appareils, état de lecture
- users : Id, Username→name, Password copié brut (`$PBKDF2-SHA512$…`, re-haché par Laravel à la première connexion),
  last_login_at, last_activity_at. is_admin : ligne `Permissions` (UserId, Kind=0, Value=1) ; is_disabled : Kind=2.
- devices : lignes à AccessToken non vide, utilisateur importé ; access_token = SHA-256 hex (`jellyfin::auth::hash`).
- user_item : `UserData` sur items importés (played, play_count, position_seconds (`PlaybackPositionTicks` / 10 000 000, arrondi), is_favorite, last_played_at,
  audio_stream_index, subtitle_stream_index) ; doublon (UserId, ItemId) → LastPlayedDate la plus récente.
- Clés d'API : `ApiKeys` → appareil du premier administrateur (`api-key-<8 caractères>`), comme `POST /Auth/Keys`.
- display_preferences : `DisplayPreferences` + `ItemDisplayPreferences` + `CustomItemDisplayPreferences` + `HomeSection`
  regroupées par (utilisateur, ItemId, client) ; clé `usersettings` reconnue par son MD5, les autres gardent l'ItemId.

## Réglages du serveur
Chaque `*.xml` de `JELLYFIN_SETTINGS_DIR` (défaut `<JELLYFIN_CONFIG_DIR>/config`) devient la section de même nom
(`system`, `encoding`, `network`…), typée par ses valeurs par défaut, écrite dans `jellyfin/configuration/<nom>.json`.

## Retour vers Jellyfin (`jellyfin:export`)

`JELLYFIN_DATABASE_URL` pointe sur la base d'un Jellyfin neuf, démarré une fois puis arrêté, avec les mêmes chemins de données et de médias que l'ancien : les ids des collections et des listes en dépendent.

1. Jellyfin arrêté, `jellyfin:export` écrit les comptes (mot de passe Jellyfin d'origine, droits, préférences, plages horaires), les clés d'API et les préférences d'affichage. Les comptes que larafin n'a pas sont supprimés. Une clé temporaire `larafin-export` est créée pour l'étape suivante.
2. Jellyfin démarré, `jellyfin:export --server=<url>` renvoie par l'API les réglages du tableau de bord, crée les bibliothèques avec leurs options, attend la fin du scan, puis recrée les collections et les listes de lecture (propriétaire, partages, visibilité), clôt l'assistant de démarrage et supprime la clé temporaire.
3. Jellyfin de nouveau arrêté, `jellyfin:export` écrit l'état de lecture : positions, vus, favoris, notes, pistes audio et sous-titres choisies, que l'API de Jellyfin ne transporte pas toutes.

Les appareils et sessions ne sont pas recréés : chaque client se reconnecte une fois. Vérifié sur Jellyfin 12.4 : 53 points sur 54 identiques à l'original, l'écart restant étant la liste des appareils.
