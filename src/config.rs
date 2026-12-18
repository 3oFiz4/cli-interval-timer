use std::env;
use std::path::{Path, PathBuf};

const RINGTONE_FOLDER: &str = "ringtone";
const TEMPLATE_FILE: &str = "template.json";

/// Encapsulates filesystem path resolution for ringtones and templates.
///
/// Lookup priority:
/// 1. `TIMER_HOME` environment variable (if set)
/// 2. Directory containing the current executable (for PATH installations)
/// 3. Current working directory (for `cargo run` and local execution)
#[derive(Debug, Clone)]
pub struct AppPaths {
    ringtone_dir: PathBuf,
    template_file: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let env_dir = env::var_os("TIMER_HOME").map(PathBuf::from);
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

        let candidates: Vec<PathBuf> = [env_dir, exe_dir.clone(), Some(cwd.clone())]
            .into_iter()
            .flatten()
            .collect();

        let ringtone_dir = candidates
            .iter()
            .map(|base| base.join(RINGTONE_FOLDER))
            .find(|path| path.is_dir())
            .unwrap_or_else(|| cwd.join(RINGTONE_FOLDER));

        let template_file = candidates
            .iter()
            .map(|base| base.join(TEMPLATE_FILE))
            .find(|path| path.is_file())
            .unwrap_or_else(|| {
                if let Some(dir) = exe_dir.filter(|d| d.join(RINGTONE_FOLDER).is_dir()) {
                    dir.join(TEMPLATE_FILE)
                } else {
                    cwd.join(TEMPLATE_FILE)
                }
            });

        Self {
            ringtone_dir,
            template_file,
        }
    }

    pub fn ringtone_dir(&self) -> &Path {
        &self.ringtone_dir
    }

    pub fn template_file(&self) -> &Path {
        &self.template_file
    }
}
