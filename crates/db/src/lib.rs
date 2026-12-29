//! The pure database: the models, their relations and their events. It knows no HTTP, HLS, scan or API.
mod account_changing;
mod activity;
mod admin_policy;
mod channel;
mod channel_rating;
mod device;
mod display_preference;
mod document;
pub mod episode_order;
mod extension_value;
mod genre;
mod image;
mod item;
mod item_languages;
mod library_settings;
mod lazy_json;
mod library;
mod library_notice;
mod listing_provider;
mod name_favorite;
mod media;
mod media_segment;
mod person;
mod playlist_entry;
mod playlist_user;
mod program;
mod recording;
mod search_document;
mod sort_rules;
mod series_progress;
mod series_timer;
mod timer;
mod tuner_host;
mod user;
mod user_configuration;
mod user_item;
mod user_policy;
pub mod name_id;
pub mod wire;

pub use account_changing::AccountChanging;
pub use activity::Activity;
pub use admin_policy::AdminPolicy;
pub use channel::Channel;
pub use channel_rating::ChannelRating;
pub use device::Device;
pub use display_preference::DisplayPreference;
pub use extension_value::ExtensionValue;
pub use media_segment::MediaSegment;
pub use document::Document;
pub use genre::Genre;
pub use image::{Image, ImageRef};
pub use item::{Item, ItemGenre, ItemPerson, Link, PhotoInfo, Trailer, disk_file, inherit_all, media_file, member_values};
pub use item_languages::{Node, all_languages, stored_list};
pub use lazy_json::{LazyJson, Text};
pub use library::Library;
pub use library_settings::{LibrarySettings, current_sort_rules};
pub use library_notice::LibraryNotice;
pub use listing_provider::{GuideChannel, ListingProvider};
pub use name_favorite::NameFavorite;
pub use media::{INTERVAL_MS, TEXT_SUBTITLE_CODECS, TILES, video_color_range, Chapter, Media, MediaStream, file_index, Stored, Trickplay};
pub use person::Person;
pub use playlist_entry::PlaylistEntry;
pub use playlist_user::PlaylistUser;
pub use program::Program;
pub use recording::Recording;
pub use series_progress::{Episode, Play, SeriesProgress, cursors};
pub use series_timer::SeriesTimer;
pub use sort_rules::SortRules;
pub use timer::{Timer, TimerChanged};
pub use tuner_host::TunerHost;
pub use user::{User, UserFactory};
pub use user_configuration::UserConfiguration;
pub use user_item::{Event, Playback, Resume, UserItem};
pub use user_policy::{AccessSchedule, UserPolicy, policy};

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

laravel::db::migrations!(fn migrations = "migrations");

/// Registers the models' listeners and the migrations.
pub struct DbServiceProvider;

impl ServiceProvider for DbServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.migrations().add(migrations());
    }
}
