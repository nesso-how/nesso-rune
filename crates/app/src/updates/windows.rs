use super::signed::{APP, ARTIFACT, RELEASES, credentials, feed, store, trust};
use crate::news::VERSION;
use rune_update::{
    config::UpdaterConfig,
    platform::Platform,
    service::MakePlatform,
    store::UpdateStore,
    transport::UreqTransport,
    win_install::{self, InstallLocation, ProductSpec, has_receipt, installed_root, same_path},
    windows::{
        WindowsOptions, WindowsPlatform,
        supervisor::{SupervisorConfig, run_if_asked_with},
    },
};
use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};

const ID: &str = "dev.nesso.next";
const EXE: &str = "nesso.exe";
const TARGET: &str = "windows-x86_64";

fn updates_dir() -> Option<PathBuf> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    let dir = local
        .is_absolute()
        .then(|| local.join(ID).join("updates"))?;
    #[cfg(debug_assertions)]
    if env::var_os("NESSO_TEST_UPDATE_KEYS").is_some() {
        return Some(dir.join("test"));
    }
    Some(dir)
}

fn product() -> ProductSpec {
    let mut spec =
        ProductSpec::new("Nesso Next", ID, EXE, VERSION).with_app_artifact(APP, ARTIFACT);
    spec.scheme.clear();
    spec.protected_data_dirs.extend(
        nesso_host::storage::data_folder()
            .ok()
            .and_then(|p| std::path::absolute(p).ok()),
    );
    spec.protected_data_dirs.extend(updates_dir());
    spec
}

/// Rune assumes ownership when Authenticode is disabled, so check the Setup registration first.
pub(crate) fn owned_install(exe: &Path) -> Option<PathBuf> {
    let spec = product();
    let registered = installed_root(&spec)?;
    let install = InstallLocation::resolve(&spec, Some(&registered)).ok()?;
    let root = install.root();
    let expected = root.canonicalize().ok()?.join(EXE);
    (same_path(&exe.canonicalize().ok()?, &expected) && has_receipt(&spec, root))
        .then(|| root.to_owned())
}

pub(crate) fn dispatch() {
    run_if_asked_with(|| SupervisorConfig {
        product: Some(product()),
        store: updates_dir().as_deref().map(store),
        ..SupervisorConfig::default()
    });
    win_install::run_if_asked_with_product(|| Some(product()), || None);
}

pub(super) fn platform(config: &UpdaterConfig) -> (MakePlatform, Option<Arc<dyn UpdateStore>>) {
    let Some(dir) = updates_dir() else {
        return (Box::new(|| None), None);
    };
    let config = config.clone().with_updates_dir(&dir);
    let store = store(&dir);
    let shared = store.clone();
    let make = Box::new(move || {
        let (url, keys) = credentials("latest-windows.json")?;
        let root = owned_install(&env::current_exe().ok()?)?;
        WindowsPlatform::build(
            &root.join(EXE),
            config.with_trust(trust(keys)),
            Arc::new(feed(&url).with_preferred_targets(vec![TARGET.into()])),
            Arc::new(UreqTransport::new()),
            Some(shared),
            None,
            WindowsOptions {
                external_installer_url: Some(RELEASES.into()),
                ..WindowsOptions::default()
            },
        )
        .map(|platform| platform as Arc<dyn Platform>)
    });
    (make, Some(store))
}
