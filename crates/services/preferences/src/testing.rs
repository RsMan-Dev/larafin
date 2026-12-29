//! Fixtures for this crate's tests: an application that reads no environment file, and a folder of its own for each test.

use std::path::PathBuf;

use laravel::Application;
use laravel::config::Env;

/// An application that reads no environment file: the fakes answer inside one.
pub fn fresh_app() -> Application {
    Application::configure().replace_env(Env::default()).create()
}

/// A folder under the temporary directory, named for its test, and removed when the test ends.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("larafin-preferences-{name}-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}
