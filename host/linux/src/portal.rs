//! One request to the desktop portal, bound to the portal process that shows it to the person
//! (<https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Request.html>).
use futures_util::StreamExt;
use gtk4::{
    gio::{self, prelude::*, DBusCallFlags, DBusConnection},
    glib::{
        self,
        variant::{ObjectPath, ToVariant},
        Variant,
    },
};
use std::{collections::BTreeMap, time::Duration};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
pub(crate) const PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// How long a person has to answer.
const LIMIT: Duration = Duration::from_secs(120);
pub(crate) type Options = BTreeMap<String, Variant>;

pub(crate) struct Portal {
    pub bus: DBusConnection,
    pub owner: glib::GString,
    interface: &'static str,
}

struct Prompt<'a> {
    portal: &'a Portal,
    path: String,
    pending: bool,
}

impl Drop for Prompt<'_> {
    fn drop(&mut self) {
        if self.pending {
            self.portal.bus.call(
                Some(&self.portal.owner),
                &self.path,
                REQUEST,
                "Close",
                None,
                None,
                DBusCallFlags::NONE,
                5000,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
}

impl Portal {
    pub async fn connect(interface: &'static str) -> Option<Self> {
        let proxy = gio::DBusProxy::for_bus_future(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_CONNECT_SIGNALS,
            None,
            DESKTOP,
            PATH,
            interface,
        )
        .await
        .ok()?;
        Some(Self {
            bus: proxy.connection(),
            owner: proxy.name_owner()?,
            interface,
        })
    }

    /// Call `method` with the arguments that `arguments` makes of the options, and return what
    /// the portal answers once the person has decided. None if the person or the portal refused.
    pub async fn ask(
        &self,
        method: &str,
        options: Options,
        arguments: impl FnOnce(Options) -> Variant,
    ) -> Option<Options> {
        glib::future_with_timeout(LIMIT, self.request(method, options, arguments))
            .await
            .ok()?
    }

    async fn request(
        &self,
        method: &str,
        mut options: Options,
        arguments: impl FnOnce(Options) -> Variant,
    ) -> Option<Options> {
        let sender = self.bus.unique_name()?.strip_prefix(':')?.replace('.', "_");
        let token = format!("exact_{}", glib::uuid_string_random().replace('-', ""));
        let mut prompt = Prompt {
            portal: self,
            path: format!("{PATH}/request/{sender}/{token}"),
            pending: true,
        };
        // A portal may reply before the method call has returned its handle.
        let mut responses = self.bus.receive_signal(
            Some(&self.owner),
            Some(REQUEST),
            Some("Response"),
            Some(&prompt.path),
            None,
            gio::DBusSignalFlags::NONE,
            |signal| signal.parameters.get::<(u32, Options)>(),
        );
        options.insert("handle_token".into(), token.to_variant());
        let reply = self
            .bus
            .call_future(
                Some(&self.owner),
                PATH,
                self.interface,
                method,
                Some(&arguments(options)),
                None,
                DBusCallFlags::NONE,
                10000,
            )
            .await
            .ok()?;
        let (path,) = reply.get::<(ObjectPath,)>()?;
        if path.as_str() != prompt.path {
            return None;
        }
        let (status, results) = responses.next().await??;
        prompt.pending = false;
        (status == 0).then_some(results)
    }
}
