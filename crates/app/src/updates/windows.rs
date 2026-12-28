use crate::news::VERSION;
use rune_update::{
    apply::parse_windows_apply_argv,
    config::UpdaterConfig,
    engine::UpdateEngine,
    feed::{CheckCtx, Feed, FeedOutcome, StaticJsonFeed},
    machine::Target,
    model::{
        BuildChannel, Checksum, InstallKind, PayloadFormat, TargetArch, TargetOs, TargetPlatform,
        UpdateError,
    },
    platform::{Platform, Report},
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
const WINDOWS: TargetPlatform = TargetPlatform {
    os: TargetOs::Windows,
    arch: TargetArch::X86_64,
    install: InstallKind::WindowsBundle,
};

// Replace both placeholders with the public_key_hex values from Rune keygen.
const PRIMARY: &str = "";
const SPARE: &str = "";

fn public_keys(primary: &str, spare: &str) -> Option<[[u8; 32]; 2]> {
    let decode = |hex| Checksum::from_hex_sha256(hex).ok();
    let Checksum::Sha256(primary) = decode(primary)? else {
        return None;
    };
    let Checksum::Sha256(spare) = decode(spare)? else {
        return None;
    };
    (primary != spare && primary != [0; 32] && spare != [0; 32]).then_some([primary, spare])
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

fn updates_dir() -> Option<PathBuf> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    let dir = local
        .is_absolute()
        .then(|| local.join(ID).join("updates"))?;
    #[cfg(debug_assertions)]
    if let Some(port) = test_port() {
        return Some(dir.join(format!("test-{port}")));
    }
    Some(dir)
}

fn product() -> ProductSpec {
    let mut spec =
        ProductSpec::new("Nesso Next", ID, EXE, VERSION).with_app_artifact(APP, ARTIFACT);
    spec.scheme.clear();
    spec.protected_data_dirs.extend(
        env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .map(|home| home.join("Nesso")),
    );
    spec.protected_data_dirs.extend(
        env::var_os("NESSO_DATA")
            .filter(|data| !data.is_empty())
            .and_then(|data| std::path::absolute(data).ok()),
    );
    spec.protected_data_dirs.extend(updates_dir());
    spec
}

/// Looks up the exact registered Setup root. Call off the UI thread.
pub(crate) fn owned_install(exe: &Path) -> Option<PathBuf> {
    let spec = product();
    let registered = installed_root(&spec)?;
    let exe = exe.canonicalize().ok()?;
    let install = InstallLocation::resolve(&spec, Some(&registered)).ok()?;
    let root = install.root();
    if !exe.file_name()?.eq_ignore_ascii_case(&spec.exe)
        || !same_path(exe.parent()?, &root.canonicalize().ok()?)
        || !has_receipt(&spec, root)
    {
        return None;
    }
    Some(root.to_owned())
}

pub(crate) fn dispatch() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.first().and_then(|arg| arg.to_str()) {
        Some("--verify-windows-update") => match args.as_slice() {
            [_, manifest] if !cfg!(debug_assertions) => {
                match verify_manifest(Path::new(manifest)) {
                    Ok(()) => process::exit(0),
                    Err(why) => {
                        eprintln!("{why}");
                        process::exit(1);
                    }
                }
            }
            _ => process::exit(2),
        },
        Some("--apply-update") => process::exit(apply(&args).unwrap_or(1)),
        _ => win_install::run_if_asked_with_product(|| Some(product()), || None),
    }
}

fn apply(args: &[std::ffi::OsString]) -> Option<i32> {
    let args = parse_windows_apply_argv(args)?;
    credentials()?;
    let spec = product();
    let root = owned_install(&args.root.join(&spec.exe))?;
    let updates = updates_dir()?;
    if !same_path(&args.root, &root)
        || !same_path(&args.updates, &updates)
        || args.exe != spec.exe
        || args.version != VERSION
    {
        return None;
    }
    let store = Arc::new(FileUpdateStore::new(updates.join("updater-store.json")));
    let staged = receipt::staged_dir_if_matches_channel(
        &root,
        &spec.exe,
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
                product: Some(spec),
                store: Some(store),
                ..SupervisorConfig::default()
            },
        )
    })
}

struct ZipFeed(StaticJsonFeed);

impl ZipFeed {
    fn new(url: &str) -> Self {
        Self(
            StaticJsonFeed::new(url)
                .with_expected_identity(APP, ARTIFACT, CHANNEL)
                .with_require_rollout_percent(true)
                .with_preferred_targets(vec![TARGET.into()]),
        )
    }

    fn zip_only(outcome: FeedOutcome) -> Result<FeedOutcome, UpdateError> {
        if let FeedOutcome::Available(candidate) = &outcome
            && candidate
                .offer
                .payload
                .as_ref()
                .is_none_or(|payload| payload.format != PayloadFormat::Zip)
        {
            return Err(UpdateError::verification(
                "the Windows update must be a ZIP",
            ));
        }
        Ok(outcome)
    }
}

// Keep the browser fallback fixed: ignore any setup URL in the manifest.
impl Feed for ZipFeed {
    fn id(&self) -> &str {
        self.0.id()
    }

    fn check(&self, ctx: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        Self::zip_only(self.0.check(ctx)?)
    }
}

fn verify_manifest(path: &Path) -> Result<(), String> {
    let keys =
        public_keys(PRIMARY, SPARE).ok_or("configure two distinct Windows update public keys")?;
    let body = fs::read_to_string(path).map_err(|why| why.to_string())?;
    let feed = Arc::new(ZipFeed::new(FEED));
    let transport = Arc::new(UreqTransport::new());
    let ctx = CheckCtx {
        transport: transport.as_ref(),
        platform: WINDOWS,
        current_version: "",
        installed_sha256: None,
        build_channel: BuildChannel::Stable,
        feed_channel: CHANNEL,
        rollout_bucket: 0,
        preferred_targets: &[TARGET],
        cache: None,
    };
    let result = feed
        .0
        .parse_body(&body, &ctx, false)
        .and_then(ZipFeed::zip_only)
        .map_err(|why| why.to_string())?;
    let FeedOutcome::Available(candidate) = result else {
        return Err("manifest has no Windows x64 ZIP update".into());
    };
    if candidate.offer.version != VERSION {
        return Err(format!("manifest version must match Nesso {VERSION}"));
    }
    UpdateEngine::new(
        UpdaterConfig::new("Nesso Next", VERSION).with_trust(trust(keys)),
        feed,
        transport,
        Arc::new(MemoryUpdateStore::default()),
    )
    .verify_candidate(&candidate, None)
    .map_err(|why| why.to_string())
}

pub(super) fn platform(config: &UpdaterConfig) -> (MakePlatform, Option<Arc<dyn UpdateStore>>) {
    let Some(dir) = updates_dir() else {
        return (Box::new(|| None), None);
    };
    let mut config = config
        .clone()
        .with_updates_dir(&dir)
        .with_helper_prefix("nesso-update-helper-");
    config.prewarm = false;
    let store = Arc::new(FileUpdateStore::new(dir.join("updater-store.json")));
    let shared = store.clone();
    let make = Box::new(move || {
        let (url, keys) = credentials()?;
        config.trust = trust(keys);
        let engine = Arc::new(UpdateEngine::new(
            config,
            Arc::new(ZipFeed::new(&url)),
            Arc::new(UreqTransport::new()),
            shared,
        ));
        let exe = env::current_exe().ok()?;
        if let Some(root) = owned_install(&exe) {
            let opts = WindowsOptions {
                external_installer_url: Some(RELEASES.into()),
                ..WindowsOptions::default()
            };
            if let Some(platform) =
                WindowsPlatform::with_engine(&root.join(EXE), engine.clone(), None, opts)
            {
                return Some(platform as Arc<dyn Platform>);
            }
        }
        Some(Arc::new(Browser(engine)) as Arc<dyn Platform>)
    });
    (make, Some(store))
}

fn credentials() -> Option<(String, [[u8; 32]; 2])> {
    #[cfg(debug_assertions)]
    if let Some(port) = test_port() {
        let keys = env::var("NESSO_TEST_UPDATE_KEYS").ok()?;
        let (primary, spare) = keys.split_once(',')?;
        return Some((
            format!("http://127.0.0.1:{port}/latest-windows.json"),
            public_keys(primary, spare)?,
        ));
    }
    Some((FEED.into(), public_keys(PRIMARY, SPARE)?))
}

// Never construct Rune's Windows backend for a portable copy: unsigned mode assumes it owns its root.
struct Browser(Arc<UpdateEngine>);

impl Platform for Browser {
    fn version(&self) -> &str {
        VERSION
    }

    fn check(&self) -> Result<Option<Target>, String> {
        match self
            .0
            .check_feed_required(WINDOWS, &[TARGET])
            .map_err(|why| why.to_string())?
        {
            FeedOutcome::Available(candidate) => Ok(Some(Target::External {
                version: candidate.offer.version,
                url: RELEASES.into(),
            })),
            _ => Ok(None),
        }
    }

    fn stage(&self, _: Report<'_>) -> Result<(), String> {
        Err("Nesso must be installed with Setup before it can stage an update".into())
    }

    fn install(&self) -> Result<(), String> {
        Err("Nesso must be installed with Setup before it can apply an update".into())
    }

    fn external(&self) -> bool {
        true
    }
}

#[cfg(debug_assertions)]
fn test_port() -> Option<u16> {
    env::var("NESSO_TEST_UPDATE_PORT")
        .ok()?
        .parse()
        .ok()
        .filter(|port| *port != 0)
}
