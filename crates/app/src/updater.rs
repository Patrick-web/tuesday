//! Updates Tuesday itself from its GitHub releases.
//!
//! A little after launch, then every few hours, it reads the release's signed index
//! (`latest.json`, written by `scripts/release-index.sh`), downloads a newer version in
//! the background and swaps it in. The running app carries on; the status bar offers a
//! restart, and quitting and opening Tuesday does the same. It never restarts by itself.
//!
//! What it trusts: the index and every download must be signed with [`PUBLIC_KEY`], name
//! the right version and match their checksum. On a Mac the app must also carry our
//! Developer ID ([`TEAM`]).
//!
//! Only packaged builds update themselves (`TUESDAY_UPDATES=1` when compiling, set by
//! `scripts/package.sh` and the release workflow), and never in a test run.

use std::{path::PathBuf, time::Duration};

use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task, WeakEntity};
use gpui_updater_core::{
    CodeSigning, EngineConfig, Error, ErrorKind, StaticManifestSource, UpdateEngine, Verification,
    Version, VersionBinding,
};

/// The key releases are signed with (minisign). Its secret half is a GitHub secret; see
/// docs/releasing.md before changing it.
const PUBLIC_KEY: &str = "RWQwr7t0X+ZyzrM+2QKnXSXqjTVz4ir76SPsxLVtLR7VloQrhBDBK8b0";
/// The Apple developer team that signs the Mac app.
const TEAM: &str = "Q79K8A6H7U";
const FEED: &str = "https://github.com/Patrick-web/tuesday/releases/latest/download/latest.json";
pub const DOWNLOAD_PAGE: &str = "https://github.com/Patrick-web/tuesday/releases/latest";

const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// How long the answer to "Check for Updates…" stays in the status bar.
const ANSWER_FOR: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    Downloading(SharedString),
    /// The new version is in place; a restart opens it.
    Ready(SharedString),
    UpToDate,
    /// There is a newer version, but it can't be installed here (why).
    Blocked(SharedString, SharedString),
    /// The check or download didn't get through (why). Tried again later.
    Failed(SharedString),
}

/// What the status bar says, and its tooltip. Work in the background stays quiet unless
/// it was `asked` for.
pub fn label(state: &State, asked: bool) -> Option<(SharedString, SharedString)> {
    let (text, tip): (String, String) = match state {
        State::Ready(v) => (
            "Restart to update".into(),
            format!("Tuesday {v} is installed. Click to restart into it."),
        ),
        State::Blocked(v, why) => (
            format!("Tuesday {v} is available"),
            format!("It couldn't be installed here: {why}. Click to open the download page."),
        ),
        _ if !asked => return None,
        State::Idle => return None,
        State::Checking => (
            "Checking for updates…".into(),
            "Looking for a newer Tuesday".into(),
        ),
        State::Downloading(v) => (
            format!("Downloading Tuesday {v}…"),
            "You can keep working".into(),
        ),
        State::UpToDate => (
            "Tuesday is up to date".into(),
            format!("Version {}", env!("CARGO_PKG_VERSION")),
        ),
        State::Failed(why) => (
            "Couldn't check for updates".into(),
            format!("{why}. Click to open the download page."),
        ),
    };
    Some((text.into(), tip.into()))
}

pub struct Updater {
    state: State,
    asked: bool,
    restart_path: Option<PathBuf>,
    work: Option<Task<()>>,
    _answer: Option<Task<()>>,
    _schedule: Task<()>,
}

struct UpdaterGlobal(Entity<Updater>);
impl Global for UpdaterGlobal {}

/// Whether this build updates itself.
pub fn enabled() -> bool {
    option_env!("TUESDAY_UPDATES") == Some("1")
        && !crate::board::is_test_run()
        && std::env::var_os("TUESDAY_SELFCHECK").is_none()
}

/// Start checking, if this build updates itself.
pub fn init(cx: &mut App) {
    if enabled() {
        let updater = cx.new(Updater::new);
        cx.set_global(UpdaterGlobal(updater));
    }
}

pub fn get(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<UpdaterGlobal>().map(|g| g.0.clone())
}

/// "Check for Updates…"
pub fn check_now(cx: &mut App) {
    if let Some(updater) = get(cx) {
        updater.update(cx, |u, cx| u.check(true, cx));
    }
}

fn engine() -> Result<UpdateEngine<StaticManifestSource>, Error> {
    // TUESDAY_UPDATE_FEED, when compiling, points a trial build at a local index.
    let source = StaticManifestSource::new(option_env!("TUESDAY_UPDATE_FEED").unwrap_or(FEED))
        .minisign_public_key(PUBLIC_KEY)
        .os(std::env::consts::OS)
        .arch(std::env::consts::ARCH);
    let version =
        Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| Error::Parse(e.to_string()))?;
    let config = EngineConfig::new(version)
        .minisign_public_key(PUBLIC_KEY)
        .verification(Verification::Strict)
        .version_binding(VersionBinding::Required)
        .code_signing(CodeSigning::TeamId(TEAM.into()));
    Ok(UpdateEngine::new(source, config))
}

/// Run blocking work on its own thread: a slow download mustn't hold one of GPUI's.
async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || tx.send(f()).ok());
    rx.await
        .unwrap_or_else(|_| Err(Error::Install("the update stopped unexpectedly".into())))
}

/// The state after a newer version was found but not installed: worth trying again, or
/// one only the user can fix.
fn not_installed(version: &SharedString, error: &Error) -> State {
    match error.kind() {
        ErrorKind::Network | ErrorKind::Cancelled => State::Failed(error.to_string().into()),
        ErrorKind::Permission => State::Blocked(
            version.clone(),
            "you don't have permission to change the folder Tuesday is in".into(),
        ),
        ErrorKind::Location => State::Blocked(
            version.clone(),
            "Tuesday needs to be in your Applications folder".into(),
        ),
        _ => State::Blocked(version.clone(), error.to_string().into()),
    }
}

impl Updater {
    fn new(cx: &mut Context<Self>) -> Self {
        let schedule = cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor().timer(FIRST_CHECK).await;
            // Windows can't delete the old program while it runs, so the next start does.
            let _ = off_thread(|| engine().map(|e| e.remove_leftovers())).await;
            loop {
                let checked = this.update(cx, |this, cx| {
                    if crate::settings::get(cx).updates.automatic {
                        this.check(false, cx);
                    }
                });
                if checked.is_err() {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        });
        Self {
            state: State::Idle,
            asked: false,
            restart_path: None,
            work: None,
            _answer: None,
            _schedule: schedule,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn label(&self) -> Option<(SharedString, SharedString)> {
        label(&self.state, self.asked)
    }

    /// What clicking the status bar item does.
    pub fn act(&mut self, cx: &mut Context<Self>) {
        match &self.state {
            State::Ready(_) => {
                if let Some(path) = self.restart_path.clone() {
                    cx.set_restart_path(path);
                }
                cx.restart();
            }
            State::Blocked(..) | State::Failed(_) => cx.open_url(DOWNLOAD_PAGE),
            _ => {}
        }
    }

    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        log::debug!("update: {state:?}");
        self.state = state;
        cx.notify();
    }

    fn check(&mut self, asked: bool, cx: &mut Context<Self>) {
        self.asked |= asked;
        cx.notify();
        // Already under way, or already in place: checking again would install it twice.
        if self.work.is_some() || matches!(self.state, State::Ready(_)) {
            return;
        }
        self._answer = None;
        self.set(State::Checking, cx);
        self.work = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let found = off_thread(|| {
                let engine = engine()?;
                Ok(engine.check()?.map(|release| (engine, release)))
            })
            .await;
            let mut restart_path = None;
            let state = match found {
                Err(e) => State::Failed(e.to_string().into()),
                Ok(None) => State::UpToDate,
                Ok(Some((engine, release))) => {
                    let version = SharedString::from(release.version.to_string());
                    let downloading = State::Downloading(version.clone());
                    this.update(cx, |this, cx| this.set(downloading, cx)).ok();
                    let installed = off_thread(move || {
                        let artifact = engine.download(&release, |_, _| {})?;
                        let installed = engine.install(&artifact);
                        // The engine leaves its private download folder behind.
                        if let Some(dir) = artifact.path().parent() {
                            std::fs::remove_dir_all(dir).ok();
                        }
                        installed
                    })
                    .await;
                    match installed {
                        Ok(installed) => {
                            restart_path = installed.restart_path;
                            State::Ready(version)
                        }
                        Err(e) => not_installed(&version, &e),
                    }
                }
            };
            if let State::Failed(why) | State::Blocked(_, why) = &state {
                log::warn!("could not update: {why}");
            }
            this.update(cx, |this, cx| {
                this.work = None;
                this.restart_path = restart_path;
                this.set(state, cx);
                this.fade_answer(cx);
            })
            .ok();
        }));
    }

    /// Clear the answer to a check someone asked for after a moment.
    fn fade_answer(&mut self, cx: &mut Context<Self>) {
        self._answer = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            cx.background_executor().timer(ANSWER_FOR).await;
            this.update(cx, |this, cx| {
                this.asked = false;
                cx.notify();
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_checks_stay_quiet() {
        for state in [
            State::Idle,
            State::Checking,
            State::Downloading("1.0.0".into()),
            State::UpToDate,
            State::Failed("offline".into()),
        ] {
            assert_eq!(label(&state, false), None, "{state:?}");
        }
        assert_eq!(
            label(&State::Ready("1.0.0".into()), false).unwrap().0,
            "Restart to update"
        );
        assert_eq!(
            label(&State::Blocked("1.0.0".into(), "why".into()), false)
                .unwrap()
                .0,
            "Tuesday 1.0.0 is available"
        );
        assert_eq!(
            label(&State::UpToDate, true).unwrap().0,
            "Tuesday is up to date"
        );
    }

    #[test]
    fn a_lost_connection_is_tried_again_but_a_bad_download_is_shown() {
        let v = SharedString::from("1.0.0");
        assert!(matches!(
            not_installed(&v, &Error::Http("timed out".into())),
            State::Failed(_)
        ));
        for error in [
            Error::Permission("no".into()),
            Error::Location("no".into()),
            Error::Payload("wrong team".into()),
        ] {
            assert!(matches!(not_installed(&v, &error), State::Blocked(..)));
        }
    }

    #[test]
    fn this_builds_version_is_readable() {
        assert!(engine().is_ok());
    }

    #[test]
    fn test_builds_never_update() {
        assert!(!enabled());
    }
}
