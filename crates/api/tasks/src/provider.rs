use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `/ScheduledTasks` routes.
pub struct TasksServiceProvider;

impl ServiceProvider for TasksServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
