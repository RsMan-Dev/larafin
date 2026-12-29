//! Jellyfin's configuration documents: their fields, default values and JSON names, without reading or writing any file.
//! Generated from Jellyfin 10.11's OpenAPI schemas; every field is optional, as a client may send part of one, and one left out is not written.

mod branding;
mod display_preferences;
mod encoding;
mod library;
mod live_tv;
mod metadata;
mod network;
mod pairs;
mod server;
mod trickplay;

pub use branding::{BrandingOptions, BrandingOptionsDto};
pub use display_preferences::{DisplayPreferencesDto, ScrollDirection, SortOrder};
pub use encoding::EncodingOptions;
pub use library::{EmbeddedSubtitleOptions, ImageOption, ImageType, LibraryOptions};
pub use live_tv::{ListingsProviderInfo, LiveTvOptions, TunerHostInfo};
pub use metadata::{MetadataConfiguration, MetadataOptions, XbmcMetadataOptions};
pub use network::NetworkConfiguration;
pub use pairs::{NameGuidPair, NameValuePair};
pub use server::ServerConfiguration;
