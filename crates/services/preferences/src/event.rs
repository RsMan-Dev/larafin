use laravel::event::Event;

/// A section was written, and what the server kept of it is forgotten. `previous_country` is the rating country before the write, for `system` only: a listener compares it with the one after.
#[derive(Event)]
pub struct PreferencesSaved {
    pub key: String,
    pub previous_country: Option<String>,
}
