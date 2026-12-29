//! The show routes: next up and upcoming episodes, a series' seasons, and its episodes in the order they aired.

mod aired_order;
mod episodes;
mod next_up;
mod provider;
mod routes;
mod seasons;
mod series;
mod upcoming;

pub use episodes::episodes;
pub use next_up::next_up;
pub use provider::ShowsServiceProvider;
pub use seasons::seasons;
pub use upcoming::upcoming;
