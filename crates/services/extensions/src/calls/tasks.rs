//! The scheduled task of an extension: the run of one of its tasks, with the progress it reports.

use crate::extensions::Extension;
use crate::host::Caller;

/// `tasks`: one of the extension's scheduled tasks; `task` is the id its progress is shown under.
pub(crate) async fn run_task(extension: &Extension, name: &str, task: &str) -> laravel::Result<()> {
    let server = extension.server.as_ref().filter(|_| extension.has("tasks")).ok_or_else(|| laravel::Error::msg("no tasks"))?;
    let caller = Caller { task: Some(task.to_owned()), ..Caller::default() };
    let mut hooks = server.instance(caller, None).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
    let outcome = hooks.call_run_task(name).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
    outcome.map_err(laravel::Error::msg)
}
