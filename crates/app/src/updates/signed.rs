//! What proves an update on Windows and Linux: the manifest is signed with a key of ours.

use rune_update::{
    feed::StaticJsonFeed,
    model::Checksum,
    store::{FileUpdateStore, UpdateStore},
    trust::{SignatureMode, TrustPolicy, WindowsPublisherPolicy},
};
#[cfg(debug_assertions)]
use std::env;
use std::{path::Path, sync::Arc};

pub(super) const APP: &str = "nesso-next";
pub(super) const ARTIFACT: &str = "desktop";
const CHANNEL: &str = "stable";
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

pub(super) fn feed(url: &str) -> StaticJsonFeed {
    StaticJsonFeed::new(url)
        .with_expected_identity(APP, ARTIFACT, CHANNEL)
        .with_require_rollout_percent(true)
}

pub(super) fn trust(keys: [[u8; 32]; 2]) -> TrustPolicy {
    TrustPolicy {
        signature_mode: SignatureMode::Required,
        ed25519_public_keys: keys.into(),
        windows_publisher: WindowsPublisherPolicy::Disabled,
        enforce_monotonic_sequence: true,
        ..TrustPolicy::default()
    }
}

pub(super) fn store(dir: &Path) -> Arc<dyn UpdateStore> {
    Arc::new(FileUpdateStore::new(dir.join("updater-store.json")))
}

/// Where the manifest with this name is, and the keys that can sign it. None until there are keys.
pub(super) fn credentials(manifest: &str) -> Option<(String, [[u8; 32]; 2])> {
    #[cfg(debug_assertions)]
    if let Ok(keys) = env::var("NESSO_TEST_UPDATE_KEYS") {
        let (primary, spare) = keys.split_once(',')?;
        return Some((
            format!("http://127.0.0.1:18902/{manifest}"),
            public_keys(primary, spare)?,
        ));
    }
    Some((
        format!("{RELEASES}/latest/download/{manifest}"),
        public_keys(PRIMARY, SPARE)?,
    ))
}
