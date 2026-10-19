//! The process environment, behind a seam.
//!
//! [`run_from`](crate::run_from) never reads the real environment directly:
//! it asks an [`Env`], so tests can give it any working directory and any
//! variables without touching the process's own.

use std::io;
use std::path::PathBuf;

/// What the command line needs from the process environment.
pub trait Env {
    /// The current working directory, used when no project folder is given.
    fn current_dir(&self) -> io::Result<PathBuf>;

    /// The value of the environment variable `key`, or `None` if it is unset
    /// or not valid Unicode.
    fn var(&self, key: &str) -> Option<String>;

    /// The names of every environment variable set, such as the API keys a
    /// sandbox profile keeps away from Leviath.
    fn names(&self) -> Vec<String>;
}

/// The real process environment.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemEnv;

impl Env for SystemEnv {
    fn current_dir(&self) -> io::Result<PathBuf> {
        std::env::current_dir()
    }

    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn names(&self) -> Vec<String> {
        std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_env_reports_the_process_working_directory() {
        assert_eq!(
            SystemEnv.current_dir().unwrap(),
            std::env::current_dir().unwrap()
        );
    }

    #[test]
    fn the_system_env_reads_variables() {
        temp_env::with_var("POLYWRIGHT_ENV_TEST", Some("set"), || {
            assert_eq!(SystemEnv.var("POLYWRIGHT_ENV_TEST").as_deref(), Some("set"));
        });
        temp_env::with_var_unset("POLYWRIGHT_ENV_TEST", || {
            assert_eq!(SystemEnv.var("POLYWRIGHT_ENV_TEST"), None);
            assert!(
                !SystemEnv
                    .names()
                    .contains(&"POLYWRIGHT_ENV_TEST".to_string())
            );
        });
        temp_env::with_var("POLYWRIGHT_ENV_TEST", Some("set"), || {
            assert!(
                SystemEnv
                    .names()
                    .contains(&"POLYWRIGHT_ENV_TEST".to_string())
            );
        });
    }
}
