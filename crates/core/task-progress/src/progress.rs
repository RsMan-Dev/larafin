/// The cache key a scheduled task keeps its progress under: the runners write it, the API reads it.
pub fn progress_key(id: &str) -> String {
    format!("task:{id}:progress")
}
