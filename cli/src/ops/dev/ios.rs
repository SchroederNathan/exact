//! Build simulator bundles for apps with linked Swift providers.
use super::{dev_cache, stamped_bundle_id};
use crate::ops::release;
use exact_apple_stamp::{
    plist::declared_bundle_id,
    stamp::{assemble, StampRequest, StampedProduct, Tools},
    SdkTarget,
};
use exact_apple_tool::{
    build::{actor, dev_host, module_pack, resident::InteractiveHost},
    sign, Result,
};
use std::path::{Path, PathBuf};

/// The identifier under which this host installs the app. An app linked whole keeps its own.
pub(super) fn bundle_id(app: &Path, host: &InteractiveHost) -> Option<String> {
    if !matches!(host, InteractiveHost::Standalone(_)) {
        return stamped_bundle_id(app);
    }
    let manifest = contract::Manifest::read(app).ok()?;
    declared_bundle_id(&manifest).map(str::to_owned)
}

#[derive(Default)]
pub(super) struct Modules {
    checkout_pack: Option<PathBuf>,
    executable: module_pack::SimulatorLink,
}

impl Modules {
    /// The bundle for a host that is made for the app, and its identifier.
    pub fn build(
        &mut self,
        host: &InteractiveHost,
        app: &Path,
        out: &Path,
    ) -> Result<(PathBuf, String)> {
        let id = bundle_id(app, host).ok_or("Set app.id in app.json for the simulator build.")?;
        if matches!(host, InteractiveHost::Standalone(_)) {
            // Unlike `out`, this folder stays. The next build reads its last link there.
            let kept = dev_cache(app, "dev-ios").join("standalone");
            let product = actor::link_interactive(app, &kept)?;
            return Ok((product.bundle, product.identifier));
        }
        let product = self.stamp(app, &id, out)?;
        Ok((product.bundle, product.identifier))
    }

    fn stamp(&mut self, app: &Path, id: &str, out: &Path) -> Result<StampedProduct> {
        let sdk = SdkTarget::Simulator;
        let (pack, commit, pin) = if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
            release::installed_host_pack(app, sdk, |_| {})?
        } else {
            // One run keeps its pack. Another run may take it away after an edit of the checkout.
            let kept = self.checkout_pack.take().filter(|pack| pack.is_dir());
            let pack = kept.map_or_else(
                || {
                    dev_host::checkout_pack(app, || {
                        module_pack::check_sources(app)?;
                        eprintln!(
                            "exact dev (iOS): preparing the simulator module SDK from source..."
                        );
                        Ok(())
                    })
                },
                Ok,
            )?;
            self.checkout_pack = Some(pack.clone());
            (pack, None, None)
        };
        let result = assemble(
            &StampRequest {
                app_dir: app,
                host_pack_dir: &pack,
                out_dir: out,
                sdk,
                host_target: release::current_target(),
                host_env: exact_apple_tool::build::resident::simulator_environment(),
                expected_commit: commit.as_deref(),
                allow_unpinned_host_pack: false,
                bundle_id_override: Some(id),
                version_override: None,
                build_number_override: None,
                part_pin: pin.as_ref(),
            },
            |_| {},
            Tools {
                link: Some(&|input| self.executable.link(input)),
                icons: Some(module_pack::stamp_icons),
                prepare_signer: Some(&|_| sign::simulator(true)),
                archive: false,
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(result.product)
    }
}
