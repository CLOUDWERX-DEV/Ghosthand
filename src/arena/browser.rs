//! The window a script plays in. It gets a browser of its own with an empty profile when there's one to be had: no extensions that put things over
//! the page or answer its shortcuts, and none of your tabs to end up typing into.
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::util::which;

const BROWSERS: [&str; 7] = ["chromium", "google-chrome-stable", "google-chrome", "brave", "brave-browser", "microsoft-edge-stable", "vivaldi-stable"];

pub struct Window { child: Child, profile: PathBuf }

fn arguments(profile: &Path, url: &str) -> Vec<String> {
    vec![
        format!("--user-data-dir={}", profile.display()), format!("--app={url}"), "--start-fullscreen".into(), "--no-first-run".into(),
        "--no-default-browser-check".into(), "--disable-extensions".into(), "--disable-sync".into(), "--password-store=basic".into(), "--ozone-platform-hint=auto".into(),
    ]
}

impl Window {
    /// None when there's no browser that can do this.
    pub fn open(url: &str) -> Option<io::Result<Window>> {
        let browser = BROWSERS.iter().find(|b| which(b))?;
        let profile = crate::paths::ensure_runtime_dir().join(format!("arena-browser-{}", std::process::id()));
        let mut command = Command::new(browser);
        command.args(arguments(&profile, url)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: prctl is a plain system call. It closes the window too when this program is killed and can't do it itself.
        unsafe { command.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
        Some(command.spawn().map(|child| Window { child, profile }))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // its helpers write a little longer than it lives
        for _ in 0..60 {
            if std::fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() { break }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_uses_your_own_profile_or_extensions() {
        let a = arguments(Path::new("/run/x"), "http://127.0.0.1:1/?a=b");
        assert_eq!(a[0], "--user-data-dir=/run/x");
        assert!(a.contains(&"--disable-extensions".to_string()) && a.contains(&"--app=http://127.0.0.1:1/?a=b".to_string()));
    }
}
