use crate::news::VERSION;
use rune_update::{
    apply::parse_windows_apply_argv,
    config::UpdaterConfig,
    engine::UpdateEngine,
    feed::{CheckCtx, FeedOutcome, StaticJsonFeed},
    model::{BuildChannel, Checksum, InstallKind, TargetArch, TargetOs, TargetPlatform},
    platform::Platform,
    service::MakePlatform,
    store::{FileUpdateStore, MemoryUpdateStore, UpdateStore},
    transport::UreqTransport,
    trust::{SignatureMode, TrustPolicy, WindowsPublisherPolicy},
    win_install::{self, InstallLocation, ProductSpec, has_receipt, installed_root, same_path},
    windows::{
        WindowsOptions, WindowsPlatform, receipt,
        supervisor::{SupervisorConfig, run_apply_args},
    },
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::Arc,
};

const ID: &str = "dev.nesso.next";
const EXE: &str = "nesso.exe";
const APP: &str = "nesso-next";
const ARTIFACT: &str = "desktop";
const CHANNEL: &str = "stable";
const TARGET: &str = "windows-x86_64";
const FEED: &str =
    "https://github.com/nesso-how/nesso-rune/releases/latest/download/latest-windows.json";
pub(super) const RELEASES: &str = "https://github.com/nesso-how/nesso-rune/releases";

// Replace both placeholders with the public_key_hex values from Rune keygen.
const PRIMARY: &str = "";
const SPARE: &str = "";

fn public_keys(primary: &str, spare: &str) -> Option<[[u8; 32]; 2]> {
    let [Ok(Checksum::Sha256(primary)), Ok(Checksum::Sha256(spare))] =
        [primary, spare].map(Checksum::from_hex_sha256)
    else {
        return None;
    };
    (primary != spare && primary != [0; 32] && spare != [0; 32]).then_some([primary, spare])
}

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
    if let Some(home) = env::var_os("USERPROFILE").map(PathBuf::from) {
        spec.protected_data_dirs.push(home.join("Nesso"));
    }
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
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.first().and_then(|arg| arg.to_str()) {
        Some("--verify-windows-update") if args.len() == 2 => {
            match verify_manifest(Path::new(&args[1])) {
                Ok(()) => process::exit(0),
                Err(why) => {
                    eprintln!("{why}");
                    process::exit(1);
                }
            }
        }
        Some("--apply-update") => process::exit(apply(&args).unwrap_or(1)),
        _ => win_install::run_if_asked_with_product(|| Some(product()), || None),
    }
}

// The supervisor swaps the paths it is given; only hand it Rune's persisted, verified stage.
fn apply(args: &[std::ffi::OsString]) -> Option<i32> {
    let args = parse_windows_apply_argv(args)?;
    credentials()?;
    let root = owned_install(&args.root.join(EXE))?;
    let updates = updates_dir()?;
    if !same_path(&args.root, &root)
        || !same_path(&args.updates, &updates)
        || args.exe != EXE
        || args.version != VERSION
    {
        return None;
    }
    let store = store(&updates);
    let staged = receipt::staged_dir_if_matches_channel(
        &root,
        EXE,
        None,
        &args.version,
        &args.sha256,
        Some(CHANNEL),
        store.as_ref(),
    )?;
    same_path(&staged, &args.staged).then(|| {
        run_apply_args(
            &args,
            &SupervisorConfig {
                product: Some(product()),
                store: Some(store),
                ..SupervisorConfig::default()
            },
        )
    })
}

fn feed(url: &str) -> StaticJsonFeed {
    StaticJsonFeed::new(url)
        .with_expected_identity(APP, ARTIFACT, CHANNEL)
        .with_require_rollout_percent(true)
        .with_preferred_targets(vec![TARGET.into()])
}

fn trust(keys: [[u8; 32]; 2]) -> TrustPolicy {
    TrustPolicy {
        signature_mode: SignatureMode::Required,
        ed25519_public_keys: keys.into(),
        windows_publisher: WindowsPublisherPolicy::Disabled,
        enforce_monotonic_sequence: true,
        ..TrustPolicy::default()
    }
}

// Rune's signing CLI makes manifests but cannot check them against the app's pins.
fn verify_manifest(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let keys =
        public_keys(PRIMARY, SPARE).ok_or("configure two distinct Windows update public keys")?;
    let body = fs::read_to_string(path)?;
    let feed = Arc::new(feed(FEED));
    let transport = Arc::new(UreqTransport::new());
    let ctx = CheckCtx {
        transport: transport.as_ref(),
        platform: TargetPlatform {
            os: TargetOs::Windows,
            arch: TargetArch::X86_64,
            install: InstallKind::WindowsBundle,
        },
        current_version: "",
        installed_sha256: None,
        build_channel: BuildChannel::Stable,
        feed_channel: CHANNEL,
        rollout_bucket: 0,
        preferred_targets: &[TARGET],
        cache: None,
    };
    let FeedOutcome::Available(candidate) = feed.parse_body(&body, &ctx, false)? else {
        return Err("manifest has no Windows x64 update".into());
    };
    if candidate.offer.version != VERSION {
        return Err(format!("manifest version must match Nesso {VERSION}").into());
    }
    UpdateEngine::new(
        UpdaterConfig::new("Nesso Next", VERSION).with_trust(trust(keys)),
        feed,
        transport,
        Arc::new(MemoryUpdateStore::default()),
    )
    .verify_candidate(&candidate, None)?;
    Ok(())
}

fn store(dir: &Path) -> Arc<FileUpdateStore> {
    Arc::new(FileUpdateStore::new(dir.join("updater-store.json")))
}

pub(super) fn platform(config: &UpdaterConfig) -> (MakePlatform, Option<Arc<dyn UpdateStore>>) {
    let Some(dir) = updates_dir() else {
        return (Box::new(|| None), None);
    };
    let config = config.clone().with_updates_dir(&dir);
    let store = store(&dir);
    let shared = store.clone();
    let make = Box::new(move || {
        let (url, keys) = credentials()?;
        let root = owned_install(&env::current_exe().ok()?)?;
        WindowsPlatform::build(
            &root.join(EXE),
            config.with_trust(trust(keys)),
            Arc::new(feed(&url)),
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

fn credentials() -> Option<(String, [[u8; 32]; 2])> {
    #[cfg(debug_assertions)]
    if let Ok(keys) = env::var("NESSO_TEST_UPDATE_KEYS") {
        let (primary, spare) = keys.split_once(',')?;
        return Some((
            "http://127.0.0.1:18902/latest-windows.json".into(),
            public_keys(primary, spare)?,
        ));
    }
    Some((FEED.into(), public_keys(PRIMARY, SPARE)?))
}
