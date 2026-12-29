//! The jobs an extension starts: its scheduled tasks, and the progress it reports for them.

use laravel::time::ToSpan;

use crate::host::state::State;

impl State {
    pub(crate) async fn start_task(&mut self, name: String) -> Result<(), String> {
        let extension = crate::extensions::get(&self.id).ok_or("the extension is not loaded")?;
        if !extension.manifest.tasks.iter().any(|t| t.name == name) {
            return Err(format!("no task `{name}` in the manifest"));
        }
        laravel::task::spawn(crate::extensions::run_task(extension, name));
        Ok(())
    }

    pub(crate) async fn progress(&mut self, percent: f64) {
        if let Some(task) = &self.caller.task {
            drop(laravel::cache::put(&larafin_task_progress::progress_key(task), percent, 1.days()).await);
        }
    }
}
