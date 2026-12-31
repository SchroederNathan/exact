//! One standalone Mac refresh with the app's kept secrets and HTTPS grants (LLP 1126.001 WP16).
use exact_js_ibex::{IbexAppCarrier, JsHttpTransport};
use exact_plan::Value;
use exact_service_secrets::SecretStore;
use std::sync::Arc;

#[path = "widget_grants.rs"]
mod widget_grants;

pub(super) fn signed_refresh(
    plan: &[u8],
    ibc: &[u8],
    now_ms: f64,
    store: Arc<dyn SecretStore>,
    transport: Arc<dyn JsHttpTransport>,
) -> Option<String> {
    let plan = super::refresh_plan(plan)?;
    let name = plan
        .str(plan.source(plan.snapshot_refresh?).name)
        .to_owned();

    widget_grants::check_module(ibc).ok()?;
    let mut carrier = IbexAppCarrier::from_plan(plan, ibc.to_vec(), super::refresh_config())
        .ok()?
        .with_secret_store(store)
        .ok()?
        .with_wake_http(&name, transport)
        .ok()?;
    let args = Value::list(vec![Value::Number(now_ms)]).to_bytes();
    let (bytes, _) = carrier.invoke_bytes(&name, &args).ok()?;
    super::timeline(carrier.plan(), Value::from_bytes(&bytes).ok()?)
}

#[cfg(all(
    feature = "ibex-carrier",
    exact_app_http,
    exact_app_secrets,
    target_os = "macos"
))]
mod mac {
    use super::*;
    use crate::url_session::{Control, Sender, Start};
    use exact_apple_keychain::{KeptStore, Security};
    use exact_service_http::HttpCalls;

    struct ReadOnly(KeptStore<Security>);

    impl SecretStore for ReadOnly {
        fn read(&self, name: &str) -> Result<Option<String>, String> {
            self.0.read_only(name)
        }

        fn write(&self, _: &str, _: Option<Option<&str>>, _: Option<&str>) -> Result<bool, String> {
            Err("A widget cannot change a kept secret".into())
        }
    }

    /// Run the extension's declared refresh without starting an app session.
    ///
    /// # Safety
    /// The buffers follow the contract of `exact_widget_refresh`. Both callbacks live for
    /// the process and implement the URLSession sender protocol.
    #[cfg_attr(not(feature = "captured-archive"), no_mangle)]
    pub unsafe extern "C" fn exact_widget_refresh_signed(
        plan: *const u8,
        plan_len: usize,
        ibc: *const u8,
        ibc_len: usize,
        now_ms: f64,
        out: *mut u8,
        capacity: usize,
        start: Start,
        control: Control,
    ) -> isize {
        super::super::run_refresh(
            (plan, plan_len),
            (ibc, ibc_len),
            now_ms,
            out,
            capacity,
            |plan, ibc, now_ms| {
                let bundle = crate::app_bundle::bundle_identifier()?;
                let app = bundle.strip_suffix(".widgets")?;
                let store = KeptStore::for_app(Security, app).ok()?;
                let calls = Arc::new(HttpCalls::default());
                calls.issue(0, ());
                let sender = Sender {
                    owner: Arc::downgrade(&calls),
                    start,
                    control,
                    #[cfg(any(exact_app_upload, test))]
                    upload: None,
                    #[cfg(any(exact_app_download, test))]
                    download: None,
                };
                signed_refresh(
                    plan,
                    ibc,
                    now_ms,
                    Arc::new(ReadOnly(store)),
                    Arc::new(sender),
                )
            },
        )
    }
}
