use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the playlists' routes: `/Playlists`, their items and users, and `/Items/{itemId}/Playlists`.
pub struct PlaylistsServiceProvider;

impl ServiceProvider for PlaylistsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
