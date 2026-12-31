//! The number on a taskbar button (LLP 1271.008 D14).
use crate::modules::{Context, Fields, Json, Service};

/// The notification package can link the badge alone or together with toasts.
pub struct Badges<F>(pub F, pub Option<Box<dyn Service>>);

impl<F: FnMut(u32) -> Result<(), String> + Send> Service for Badges<F> {
    fn invoke(
        &mut self,
        context: &Context,
        operation: &str,
        args: &Fields,
    ) -> Result<Json, String> {
        let count = match operation {
            "clearAppBadge" => 0,
            "setAppBadge" => args
                .get("count")
                .and_then(Json::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("Missing badge count")?,
            _ => {
                return self
                    .1
                    .as_mut()
                    .ok_or("Missing toast provider")?
                    .invoke(context, operation, args)
            }
        };
        if context.cancelled() {
            return Err("Cancelled".into());
        }
        (self.0)(count)?;
        Ok(Json::Null)
    }
}

#[cfg(all(windows, feature = "taskbar-badge"))]
pub use crate::win32::taskbar::set;
