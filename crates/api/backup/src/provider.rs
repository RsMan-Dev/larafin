use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the backup routes: the archives' list and manifests, their creation, and the restore that waits for the restart.
pub struct BackupServiceProvider;

impl ServiceProvider for BackupServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
