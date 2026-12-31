//! Compiled app code (`app.rs`, `app.c`, `app.swift`) inside the Apple account-origin host
//! (LLP 1279). Calls exported by compiled libraries run on their library thread; remaining calls
//! stay with `app.ts` / `dataActor`. Each change of login resets open libraries immediately.
use exact_auth_door::DoorCapability;
use exact_engine_api::{Call, Engine, Reply};
pub use exact_library_session::AppLibraries;
#[cfg(not(exact_app_http))]
use exact_library_session::NoNetwork;
use exact_library_session::{abi, Libraries as SessionLibraries};
use std::sync::Arc;

type Scope = (u64, u64);

pub(crate) struct Libraries {
    inner: SessionLibraries<DoorCapability>,
    scope: Option<Scope>,
    #[cfg(exact_app_http)]
    http: Arc<std::sync::OnceLock<exact_apple_session::library_http::Hooks>>,
}

impl Libraries {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let weak = Arc::downgrade(&wake);
        Self {
            inner: SessionLibraries::new(move || {
                if let Some(wake) = weak.upgrade() {
                    wake();
                }
            }),
            scope: None,
            #[cfg(exact_app_http)]
            http: Arc::default(),
        }
    }

    pub fn set_plan(&mut self, plan: &exact_plan::Plan) {
        self.inner.set_plan(plan);
    }

    /// # Safety
    /// `app` is what the build linked or loaded for this app.
    pub unsafe fn install(&mut self, app: &AppLibraries) -> Result<(), String> {
        #[cfg(exact_app_http)]
        {
            let http = self.http.clone();
            self.inner.install(app, &abi::Platform::NONE, |grants| {
                let http = http.clone();
                exact_library_session::network::Network::new(
                    grants,
                    Arc::new(move || {
                        let hooks = http.get().ok_or("the host installed no HTTP pool")?;
                        hooks.open_client()
                    }),
                )
            })
        }
        #[cfg(not(exact_app_http))]
        {
            self.inner
                .install(app, &abi::Platform::NONE, |_| Ok((NoNetwork, ())))
        }
    }

    #[cfg(exact_app_http)]
    pub fn send_with(&self, hooks: exact_apple_session::library_http::Hooks) {
        let _ = self.http.set(hooks);
    }

    pub fn follow(&mut self, scope: Scope) {
        if self.scope.is_some_and(|prior| prior != scope) {
            self.inner.reset("the account changed");
        }
        self.scope = Some(scope);
    }

    pub fn take(&mut self, calls: &mut Vec<Call<DoorCapability>>) {
        self.inner.take(calls, |cap| {
            exact_auth_door::AccountEngine::info(cap.engine()).ticket
        });
    }

    pub fn answers(&mut self) -> Vec<(DoorCapability, Reply)> {
        self.inner.answers()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_origin_app_code_resets_when_scope_changes() {
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = woken.clone();
        let mut libs = Libraries::new(Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        libs.follow((1, 0));
        assert_eq!(libs.scope, Some((1, 0)));
        libs.follow((1, 0));
        assert_eq!(libs.scope, Some((1, 0)));
        libs.follow((2, 0));
        assert_eq!(libs.scope, Some((2, 0)));
        assert!(libs.answers().is_empty());
    }
}
