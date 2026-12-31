use crate::host::HostSession;
use crate::store::StoreScope;
use crate::{Blob, Delivery, DeliveryBootstrap, EmbeddedBundle, Result, Schema};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

impl HostSession {
    /// Reads and verifies `name` from the store's selected active release (an installed staged
    /// update when active and compatible with this binary, otherwise the embedded bundle) without
    /// recording a UI boot attempt or arming a crash marker (`LLP 1266.003` D2).
    pub fn read_active_bootstrap_asset_json(
        bootstrap_json: &[u8],
        store_root: PathBuf,
        embedded_dir: PathBuf,
        embedded_assets_json: &[u8],
        name: &str,
    ) -> Result<Vec<u8>> {
        let assets: BTreeMap<String, Blob> =
            serde_json::from_slice(if embedded_assets_json.is_empty() {
                b"{}"
            } else {
                embedded_assets_json
            })?;
        let (bootstrap, _) = DeliveryBootstrap::parse_for_launch(bootstrap_json)?;
        let sv = bootstrap.schema_version;
        let schema = Schema {
            min_read: bootstrap.min_schema_version.unwrap_or(sv),
            max_read: sv,
            writes: sv,
        };
        let config = bootstrap.into_host_config(store_root, embedded_dir, schema, assets);
        let embedded = EmbeddedBundle {
            directory: config.embedded_dir,
            schema: config.embedded_schema,
            assets: Arc::new(config.embedded_assets),
        };
        let (mut store, lock, before) = Delivery::open_locked(
            &config.store_root,
            config.envelope,
            embedded,
            config.bootstrap.into_trust_state(),
            StoreScope::Bundled,
        )?;
        let (lock, boot, binary) = store.check_binary(lock, before, Some(config.schema_version))?;
        let active = store.launch_selection(&boot, &binary);
        drop(lock);
        store.open_generation(active)?.asset_bytes(name)
    }
}
