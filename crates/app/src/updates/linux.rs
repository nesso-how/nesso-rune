//! The program in `~/.local/lib/nesso-next`, for the person who installs it, with its entry in the
//! menu and the `nesso` command. Rune does all but the command.

use super::signed::{APP, credentials, feed, store, trust};
use crate::news::VERSION;
use nesso_host::{
    cli::link::{self, Link},
    storage::data_folder,
};
use rune_update::{
    config::UpdaterConfig,
    hooks::DefaultHooks,
    linux::{
        Linux, LinuxUpdateConfig, run_if_asked_with_config,
        unpacked::{detect_unpacked, install_linux, uninstall_linux},
        xdg::local_bin_dir,
    },
    platform::Platform,
    service::MakePlatform,
    store::UpdateStore,
    transport::UreqTransport,
};
use std::{
    env, fs,
    path::{self, PathBuf},
    process::ExitCode,
    sync::Arc,
};

fn config(mut updater: UpdaterConfig) -> LinuxUpdateConfig {
    // What the program is called here, for the same reason as `nesso`.
    updater.excluded_sibling_binaries.push(APP.into());
    // It opens no links of its own.
    let config = LinuxUpdateConfig::from_updater(&updater).with_url_scheme("");
    // An update replaces the whole folder of the program, so the document can't be in there.
    let config = config.with_user_data_sentinel("nesso.db");
    match data_folder().map(path::absolute) {
        Ok(Ok(data)) => config.with_forbidden_data_dir(data.to_string_lossy()),
        _ => config,
    }
}

fn updates_dir() -> Option<PathBuf> {
    let chosen = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let cache = chosen.filter(|cache| cache.is_absolute());
    let cache = cache.or_else(|| Some(env::home_dir()?.join(".cache")))?;
    Some(cache.join(APP).join("updates"))
}

/// What isn't for the window nor for the CLI: installing, removing, and what Rune asks a new version
/// before and while it puts it in place.
pub(crate) fn dispatch() -> Option<ExitCode> {
    let config = || config(super::config());
    let done = match env::args_os().nth(1)?.to_str()? {
        "--apply-update" => {
            run_if_asked_with_config(|| None, &config());
            return None;
        }
        "--version" => {
            let channel = super::config().build_channel;
            println!("{APP} {VERSION} ({})", channel.as_str());
            Ok(())
        }
        // Asking `--uninstall-linux --help` must not remove anything.
        option @ ("--install-linux" | "--uninstall-linux") if env::args_os().len() > 2 => {
            Err(format!("{option} takes nothing after it"))
        }
        "--install-linux" => install(&config()),
        "--uninstall-linux" => uninstall(&config()),
        _ => return None,
    };
    Some(match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    })
}

fn install(config: &LinuxUpdateConfig) -> Result<(), String> {
    let root = install_linux(config, None, None, true)?;
    let program = root.join("bin").join(APP);
    println!("Installed Nesso {VERSION} in {}", root.display());
    println!(
        "To remove it and keep the notes: {} --uninstall-linux",
        program.display()
    );
    let program = program.canonicalize().map_err(|error| error.to_string())?;
    let bin = local_bin_dir().ok_or("there is no home folder")?;
    link::change(&bin, &program, true).map_err(|error| error.to_string())?;
    if !matches!(link::read(&bin, &program), Ok(Link::Here(_))) {
        let taken = bin.join("nesso");
        eprintln!(
            "warning: {} isn't of Nesso, so it stays. To have the nesso command, move it and install again",
            taken.display()
        );
    }
    Ok(())
}

fn uninstall(config: &LinuxUpdateConfig) -> Result<(), String> {
    let bin = local_bin_dir().ok_or("there is no home folder")?;
    let program = link::program().map_err(|error| error.to_string())?;
    // Read before, because a link to a program that is gone may not be known as ours.
    let link = link::read(&bin, &program).map_err(|error| error.to_string())?;
    uninstall_linux(config, None)?;
    if matches!(link, Link::Here(_) | Link::Elsewhere(_)) {
        fs::remove_file(bin.join("nesso")).map_err(|error| error.to_string())?;
    }
    if let Some(updates) = updates_dir() {
        fs::remove_dir_all(&updates).ok();
        updates.parent().map(fs::remove_dir);
    }
    println!("Removed Nesso. Your notes stay where they are");
    Ok(())
}

/// Where the `nesso` command goes, if this is the installed program and not one built by hand.
pub(crate) fn command_folder() -> Option<PathBuf> {
    detect_unpacked(&link::program().ok()?, &config(super::config()))?;
    local_bin_dir()
}

pub(super) fn platform(updater: &UpdaterConfig) -> (MakePlatform, Option<Arc<dyn UpdateStore>>) {
    let Some(dir) = updates_dir() else {
        return (Box::new(|| None), None);
    };
    let updater = updater.clone().with_updates_dir(&dir);
    let store = store(&dir);
    let shared = store.clone();
    let make = Box::new(move || {
        let (url, keys) = credentials("latest-linux.json")?;
        let linux = Linux::new(
            &env::current_exe().ok()?,
            config(updater.with_trust(trust(keys))),
            Arc::new(feed(&url)),
            Arc::new(UreqTransport::new()),
            shared,
            Arc::new(DefaultHooks),
        )?;
        Some(Arc::new(linux) as Arc<dyn Platform>)
    });
    (make, Some(store))
}
