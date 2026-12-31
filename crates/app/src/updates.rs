//! New versions of the app, which `rune-update` looks for, downloads, checks, and puts in place.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(not(target_os = "macos"))]
mod signed;
#[cfg(windows)]
pub(crate) mod windows;

use crate::{
    news::VERSION,
    settings::choose,
    window::{Event, Nesso, Phase},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::settings::setting_with;
use nesso_ui::components::switch::switch;
use nesso_ui::components::toast::{Toast, Tone, toast};
use nesso_ui::{Theme, t};
use rune::{El, QuitReason, Tx};
use rune_update::config::UpdaterConfig;
use rune_update::machine::View;
#[cfg(target_os = "macos")]
use rune_update::service::MakePlatform;
use rune_update::service::{Answer, QuitDecision, Ticket, UpdaterService};
use serde_json::{Value as Json, json};
use std::{mem, sync::Arc, time::Duration};

pub struct Updates {
    /// None in a scene.
    service: Option<UpdaterService>,
    pub view: View,
    /// The restart that was asked for, until it is known how it went.
    restart: Option<Ticket>,
    /// The person closed the toast.
    is_later: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            service: None,
            view: View::Disabled,
            restart: None,
            is_later: false,
        }
    }
}

impl Updates {
    pub fn start(nesso: &Nesso) -> Self {
        let handle = &nesso.handle;
        let mut config = config();
        config.auto_check = is_automatic(nesso.settings.choices.updates);
        // Besides soon after opening. The default, ten minutes, is more than we need.
        config.check_interval = Duration::from_secs(60 * 60);
        #[cfg(windows)]
        let (make, store) = windows::platform(&config);
        #[cfg(target_os = "linux")]
        let (make, store) = linux::platform(&config);
        #[cfg(target_os = "macos")]
        let (make, store) = (platform(config.clone()), None);
        let quitting = handle.clone();
        let quit = move |_, answer: Box<dyn FnOnce(QuitDecision) + Send>| {
            quitting.request_quit_then(QuitReason::Update, |is_closed| {
                answer(if is_closed {
                    QuitDecision::Approved
                } else {
                    QuitDecision::Cancelled
                });
            });
        };
        let handle = handle.clone();
        let wake = move || handle.update(poll);
        let (quit, wake) = (Arc::new(quit), Arc::new(wake));
        let service = UpdaterService::start(&config, make, store, None, Some(quit), Some(wake));
        Self {
            service: Some(service),
            view: View::Starting,
            ..Self::default()
        }
    }

    pub fn set_automatic(&mut self, chosen: Option<bool>) {
        if let Some(service) = &mut self.service {
            service.set_auto_check_enabled(is_automatic(chosen));
        }
    }
}

fn config() -> UpdaterConfig {
    let mut config = UpdaterConfig::new("Nesso Next", VERSION);
    config.bundle_id = "dev.nesso.next".into();
    // The CLI has the same program, and a command must not be stopped halfway.
    config.excluded_sibling_binaries = vec!["nesso".into()];
    config
}

fn is_automatic(chosen: Option<bool>) -> bool {
    chosen.unwrap_or(true)
}

#[cfg(target_os = "macos")]
fn platform(mut config: UpdaterConfig) -> MakePlatform {
    use rune_update::engine::UpdateEngine;
    use rune_update::feed::GitHubReleasesFeed;
    use rune_update::hooks::DefaultHooks;
    use rune_update::macos::{
        MacPlatform, MacUpdateConfig, bundle_info, bundle_root_from_exe,
        receipt::default_updates_dir,
    };
    use rune_update::platform::Platform;
    use rune_update::store::FileUpdateStore;
    use rune_update::transport::UreqTransport;
    use rune_update::trust::{MacCertificate, MacTeamPolicy, SignatureMode, TrustPolicy};
    use std::env;

    /// Who signs the releases, for Apple.
    const TEAM: &str = "US54AZ3B82";
    // What Apple signs says who made the app, so the manifest needs no key of ours.
    config.trust = TrustPolicy {
        signature_mode: SignatureMode::Disabled,
        mac_team: MacTeamPolicy::WithCertificate {
            teams: vec![TEAM.into()],
            certificate: MacCertificate::DeveloperId,
        },
        ..TrustPolicy::default()
    };
    Box::new(move || {
        let exe = env::current_exe().ok()?.canonicalize().ok()?;
        // Any other copy was built by hand, and a release must not take its place.
        let bundle = bundle_info(&bundle_root_from_exe(&exe)?).ok()?;
        if bundle.team.as_deref() != Some(TEAM) {
            return None;
        }
        let store = default_updates_dir(&config.bundle_id).join("updater-store.json");
        let engine = UpdateEngine::new(
            config.clone(),
            Arc::new(GitHubReleasesFeed::latest_download(
                "nesso-how",
                "nesso-rune",
            )),
            Arc::new(UreqTransport::new()),
            Arc::new(FileUpdateStore::new(store)),
        );
        let mac = MacUpdateConfig {
            require_gatekeeper: Some(true),
            ..MacUpdateConfig::default()
        };
        let hooks = Arc::new(DefaultHooks);
        let platform = MacPlatform::with_engine(&exe, config, mac, Arc::new(engine), hooks)?;
        Some(Arc::new(platform) as Arc<dyn Platform>)
    })
}

/// Whenever the updater has something to say.
fn poll(nesso: &mut Nesso, tx: &mut Tx) {
    let updates = &mut nesso.updates;
    let Some(service) = &mut updates.service else {
        return;
    };
    service.poll();
    let view = service.snapshot().state.clone();
    if mem::replace(&mut updates.view, view) != updates.view {
        updates.is_later = false;
    }
    // The last time the app closed for it.
    if let Some(why) = service.take_apply_error() {
        nesso.refused = Some(t!("updates.not-installed", reason = why));
    }
    if service.take_handoff_quit() {
        tx.quit();
    }
    let answer = updates.restart.and_then(|it| service.take_answer(it));
    if let Some(Answer::Installed(done)) = answer {
        updates.restart = None;
        if let Err(why) = done {
            failed(nesso, why, tx);
        }
    }
}

fn failed(nesso: &mut Nesso, why: String, tx: &mut Tx) {
    let is_closed = matches!(nesso.phase, Phase::Closed);
    // Still ready with the document open: closing it failed, which the window has already said.
    if !is_closed && matches!(nesso.updates.view, View::Ready(_)) {
        return;
    }
    nesso.refused = Some(t!("updates.not-installed", reason = why));
    if let Some(folder) = nesso.folder.clone().filter(|_| is_closed) {
        nesso.handle(Event::Reopen(folder), tx);
    }
}

fn check(nesso: &mut Nesso, tx: &mut Tx) {
    if let Some(service) = &mut nesso.updates.service {
        service.check();
    }
    poll(nesso, tx);
}

/// Closes the app as quitting does, so what is written is saved first.
fn restart(nesso: &mut Nesso, tx: &mut Tx) {
    #[cfg(not(target_os = "macos"))]
    if matches!(nesso.updates.view, View::DownloadRequired(_)) {
        tx.open_url(signed::RELEASES)
            .expect("the release page URL is fixed");
        return;
    }
    if let Some(service) = &mut nesso.updates.service {
        nesso.updates.restart = Some(service.install());
    }
    poll(nesso, tx);
}

/// What there is to say of a new version, and the button that gets it.
fn offer(view: &View) -> Option<(String, Button)> {
    let (said, label) = match view {
        View::Ready(version) => (
            t!("updates.ready", version = version),
            t!("updates.restart"),
        ),
        View::DownloadRequired(version) => (
            t!("updates.by-hand", version = version),
            t!("updates.download"),
        ),
        _ => return None,
    };
    Some((said, Button::new(label).on_press(restart)))
}

pub fn notice(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    let (said, button) = offer(&nesso.updates.view).filter(|_| !nesso.updates.is_later)?;
    let button = button.variant(ButtonVariant::Outline);
    let toast = toast(theme, "update", Tone::Info, &said, None, [button]);
    Some(toast.on_close(|nesso: &mut Nesso| nesso.updates.is_later = true))
}

pub fn rows(nesso: &Nesso, theme: &'static Theme) -> Vec<El> {
    let view = &nesso.updates.view;
    let name = t!("updates");
    let is_busy = matches!(
        view,
        View::Starting | View::Checking | View::Downloading(_) | View::Installing(_)
    );
    let (said, button) = offer(view).unwrap_or_else(|| {
        let said = match view {
            View::Disabled if cfg!(not(target_os = "macos")) => t!("updates.none-here").into(),
            View::Disabled => t!("updates.none").into(),
            View::Checking => t!("updates.checking").into(),
            View::Downloading(version) => t!("updates.downloading", version = version),
            View::UpToDate => t!("updates.latest").into(),
            View::Installed(version) => t!("updates.installed", version = version),
            View::Installing(_) => t!("updates.restarting").into(),
            View::Error(why) => {
                // In parentheses come details such as a checksum.
                let why = why.split(" (").next().unwrap_or(why);
                t!("updates.failed", reason = why)
            }
            _ => t!("updates.not-yet").into(),
        };
        (said, Button::new(t!("updates.check")).on_press(check))
    });
    let button = button
        .variant(ButtonVariant::Outline)
        .aria_disabled(is_busy)
        .build(theme);
    if *view == View::Disabled {
        return vec![setting_with(theme, name, &said, rune::el())];
    }
    let is_on = is_automatic(nesso.settings.choices.updates);
    let name_of_switch = t!("updates.automatic");
    let automatic = switch(theme, name_of_switch, is_on, move |nesso, _| {
        choose(
            nesso,
            "updates",
            if is_on { json!(false) } else { Json::Null },
        );
    });
    vec![
        setting_with(theme, name, &said, button),
        setting_with(theme, name_of_switch, t!("updates.what"), automatic),
    ]
}
