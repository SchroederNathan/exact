//! Bind both steps to the portal process that answered the user.
use crate::portal::{Options, Portal, PATH};
use gtk4::{
    gio::{self, prelude::*, DBusCallFlags},
    glib::variant::Handle,
};
use std::os::fd::OwnedFd;

const CAMERA: &str = "org.freedesktop.portal.Camera";

pub(super) struct Permission(Portal);

impl Permission {
    pub(super) async fn request(eligible: impl Fn() -> bool) -> Option<Self> {
        let portal = Portal::connect(CAMERA).await?;
        if !eligible() {
            return None;
        }
        let arguments = |options| (options,).to_variant();
        portal
            .ask("AccessCamera", Options::new(), arguments)
            .await?;
        Some(Self(portal))
    }

    pub(super) async fn open(self) -> Option<OwnedFd> {
        let (reply, descriptors) = self
            .0
            .bus
            .call_with_unix_fd_list_future(
                Some(&self.0.owner),
                PATH,
                CAMERA,
                "OpenPipeWireRemote",
                Some(&(Options::new(),).to_variant()),
                None,
                DBusCallFlags::NONE,
                10000,
                None::<&gio::UnixFDList>,
            )
            .await
            .ok()?;
        let (Handle(index),) = reply.get::<(Handle,)>()?;
        let list = descriptors?;
        if index < 0 || index >= list.length() {
            return None;
        }
        list.get(index).ok()
    }
}
