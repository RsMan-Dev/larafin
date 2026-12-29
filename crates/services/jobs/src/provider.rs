//! The service provider of the jobs: it registers the `#[job]` types of this crate, which the queue finds by their names.
//! Each keeps the name it had in the application: the jobs already queued, and the failed ones, are found by it.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the jobs of this crate.
pub struct JobsServiceProvider;

impl ServiceProvider for JobsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
