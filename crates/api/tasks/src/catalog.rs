//! The tasks Jellyfin lists, by id and key, with their .NET types and their default triggers.

use laravel::prelude::*;

use crate::triggers::Trigger;

pub(crate) const TICKS_PER_SECOND: i64 = 10_000_000;

pub(crate) const HOUR: i64 = 36_000_000_000;

/// One of Jellyfin's tasks; `job` names the queued job larafin runs for it.
pub(crate) struct Spec {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) key: &'static str,
    pub(crate) job: &'static str,
    pub(crate) category: &'static str,
    pub(crate) triggers: &'static [Trigger],
}

pub(crate) const fn spec(id: &'static str, name: &'static str, key: &'static str, job: &'static str, category: &'static str, triggers: &'static [Trigger]) -> Spec {
    Spec { id, name, key, job, category, triggers }
}

pub(crate) const LIBRARY: &str = "TasksLibraryCategory";

pub(crate) const MAINTENANCE: &str = "TasksMaintenanceCategory";

pub(crate) const DAY: &[Trigger] = &[Trigger::IntervalTrigger { interval_ticks: 24 * HOUR, max_runtime_ticks: None }];

pub(crate) const STARTUP_AND_DAY: &[Trigger] = &[Trigger::StartupTrigger { max_runtime_ticks: None }, Trigger::IntervalTrigger { interval_ticks: 24 * HOUR, max_runtime_ticks: None }];

/// Jellyfin's tasks, in its order; the description key is the name key followed by `Description`.
pub(crate) const TASKS: [Spec; 20] = [
    spec("AudioNormalization", "TaskAudioNormalization", "AudioNormalization", "RunTask", LIBRARY, DAY),
    spec("RefreshChapterImages", "TaskRefreshChapterImages", "RefreshChapterImages", "RunTask", LIBRARY, &[Trigger::DailyTrigger { time_of_day_ticks: 2 * HOUR, max_runtime_ticks: Some(4 * HOUR) }]),
    spec("CleanActivityLog", "TaskCleanActivityLog", "CleanActivityLog", "RunTask", MAINTENANCE, &[]),
    spec("CleanupUserDataTask", "CleanupUserDataTask", "CleanupUserDataTask", "RunTask", MAINTENANCE, &[]),
    spec("DeleteCacheFiles", "TaskCleanCache", "DeleteCacheFiles", "RunTask", MAINTENANCE, DAY),
    spec("CleanLogFiles", "TaskCleanLogs", "CleanLogFiles", "RunTask", MAINTENANCE, DAY),
    spec("DeleteTranscodeFiles", "TaskCleanTranscode", "DeleteTranscodeFiles", "RunTask", MAINTENANCE, STARTUP_AND_DAY),
    spec("TaskExtractMediaSegments", "TaskExtractMediaSegments", "TaskExtractMediaSegments", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 12 * HOUR, max_runtime_ticks: None }]),
    spec("OptimizeDatabaseTask", "TaskOptimizeDatabase", "OptimizeDatabaseTask", "RunTask", MAINTENANCE, &[Trigger::IntervalTrigger { interval_ticks: 6 * HOUR, max_runtime_ticks: None }]),
    spec("RefreshPeople", "TaskRefreshPeople", "RefreshPeople", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 168 * HOUR, max_runtime_ticks: None }]),
    spec("PluginUpdates", "TaskUpdatePlugins", "PluginUpdates", "RunTask", "TasksApplicationCategory", STARTUP_AND_DAY),
    spec("scan", "TaskRefreshLibrary", "RefreshLibrary", "ScanLibrary", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 12 * HOUR, max_runtime_ticks: None }]),
    spec("KeyframeExtraction", "TaskKeyframeExtractor", "KeyframeExtraction", "RunTask", LIBRARY, &[]),
    spec("guide", "TaskRefreshGuide", "RefreshGuide", "RefreshGuide", "TasksLiveTvCategory", DAY),
    spec("RefreshInternetChannels", "TaskRefreshChannels", "RefreshInternetChannels", "RunTask", "TasksChannelsCategory", DAY),
    spec("DownloadLyrics", "TaskDownloadMissingLyrics", "DownloadLyrics", "RunTask", LIBRARY, DAY),
    spec("TmdbRefreshUpcomingEpisodes", "TaskTmdbRefreshUpcomingEpisodes", "TmdbRefreshUpcomingEpisodes", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 168 * HOUR, max_runtime_ticks: None }]),
    spec("trickplay", "TaskRefreshTrickplayImages", "RefreshTrickplayImages", "GenerateTrickplay", LIBRARY, &[Trigger::DailyTrigger { time_of_day_ticks: 3 * HOUR, max_runtime_ticks: None }]),
    spec("MoveTrickplayImages", "TaskMoveTrickplayImages", "MoveTrickplayImages", "RunTask", MAINTENANCE, &[]),
    spec("DownloadSubtitles", "TaskDownloadMissingSubtitles", "DownloadSubtitles", "RunTask", LIBRARY, DAY),
];

/// Each task's .NET type, by key: Jellyfin's task id is `GetMD5` of its full name.
pub(crate) const TYPES: [(&str, &str); 20] = [
    ("AudioNormalization", "Emby.Server.Implementations.ScheduledTasks.Tasks.AudioNormalizationTask"),
    ("RefreshChapterImages", "Emby.Server.Implementations.ScheduledTasks.Tasks.ChapterImagesTask"),
    ("CleanActivityLog", "Emby.Server.Implementations.ScheduledTasks.Tasks.CleanActivityLogTask"),
    ("CleanupUserDataTask", "Emby.Server.Implementations.ScheduledTasks.Tasks.CleanupUserDataTask"),
    ("DeleteCacheFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteCacheFileTask"),
    ("CleanLogFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteLogFileTask"),
    ("DeleteTranscodeFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteTranscodeFileTask"),
    ("TaskExtractMediaSegments", "Emby.Server.Implementations.ScheduledTasks.Tasks.MediaSegmentExtractionTask"),
    ("OptimizeDatabaseTask", "Emby.Server.Implementations.ScheduledTasks.Tasks.OptimizeDatabaseTask"),
    ("RefreshPeople", "Emby.Server.Implementations.ScheduledTasks.Tasks.PeopleValidationTask"),
    ("PluginUpdates", "Emby.Server.Implementations.ScheduledTasks.Tasks.PluginUpdateTask"),
    ("RefreshLibrary", "Emby.Server.Implementations.ScheduledTasks.Tasks.RefreshMediaLibraryTask"),
    ("KeyframeExtraction", "Jellyfin.MediaEncoding.Hls.ScheduledTasks.KeyframeExtractionScheduledTask"),
    ("RefreshGuide", "Jellyfin.LiveTv.Guide.RefreshGuideScheduledTask"),
    ("RefreshInternetChannels", "Jellyfin.LiveTv.Channels.RefreshChannelsScheduledTask"),
    ("DownloadLyrics", "MediaBrowser.Providers.Lyric.LyricScheduledTask"),
    ("TmdbRefreshUpcomingEpisodes", "MediaBrowser.Providers.Plugins.Tmdb.TV.TmdbUpcomingEpisodesTask"),
    ("RefreshTrickplayImages", "MediaBrowser.Providers.Trickplay.TrickplayImagesTask"),
    ("MoveTrickplayImages", "MediaBrowser.Providers.Trickplay.TrickplayMoveImagesTask"),
    ("DownloadSubtitles", "MediaBrowser.Providers.MediaInfo.SubtitleScheduledTask"),
];

/// The id clients see, Jellyfin's.
pub(crate) fn public_id(key: &str) -> String {
    let kind = TYPES.iter().find(|(k, _)| *k == key).map_or(key, |(_, t)| *t);
    larafin_db::name_id::guid(kind).simple().to_string()
}

/// A task by Jellyfin's id or larafin's own, which keys its stored state and jobs.
pub(crate) fn describe(id: &str) -> laravel::Result<&'static Spec> {
    TASKS.iter().find(|t| t.id == id || public_id(t.key) == id.to_ascii_lowercase().replace('-', "")).or_abort(404)
}
