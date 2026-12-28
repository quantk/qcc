//! What the user chose for the desktop app. The daemon only keeps it, checks it
//! against the slots and the blocks the app published, and tells watchers of a
//! change; what each setting means is the app's business.
//!
//! Screen settings (zoom, widths) are kept for each device apart: the desktop app
//! on this computer is one device, each paired remote device another. A device that
//! set none has the app's defaults, not another device's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use qcc_protocol::desktop::ScreenSettings;
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    DESKTOP_DEVICE, DESKTOP_UPDATED, DesktopCatalog, DesktopDevice, DesktopGetParams,
    DesktopPublishParams, DesktopResult, DesktopSetParams, DesktopSettings,
    DesktopUpdatedNotification, Empty,
};
use serde::{Deserialize, Serialize};

use super::{Core, notify};
use crate::user_file::UserFile;

/// The contents of `desktop.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Stored {
    /// The settings every device shares.
    #[serde(default)]
    settings: DesktopSettings,
    /// Screen settings by device id; a device without any is left out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    devices: BTreeMap<String, ScreenSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog: Option<DesktopCatalog>,
}

impl Stored {
    /// Before screen settings were kept by device, there was one device: the screen
    /// settings of an earlier version's file are the desktop app's.
    pub(super) fn open(path: PathBuf) -> (UserFile<Self>, Self) {
        let (file, mut stored) = UserFile::open(path, |text| serde_json::from_str::<Self>(text));
        let screen = stored.settings.screen();
        if !screen.is_empty() {
            stored.settings = stored.settings.shared();
            stored.devices.entry(DESKTOP_DEVICE.to_owned()).or_insert(screen);
        }
        (file, stored)
    }

    fn view(&self, device: &str) -> DesktopSettings {
        let screen = self.devices.get(device).copied().unwrap_or_default();
        self.settings.clone().with_screen(screen)
    }
}

fn save_error(error: std::io::Error) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, format!("cannot save the desktop settings: {error}"))
}

impl Core {
    fn connection_device(&self, connection: u64) -> &str {
        self.connection_devices.get(&connection).map_or(DESKTOP_DEVICE, String::as_str)
    }

    /// The device asked for by id or name, or else the connection's own.
    fn desktop_device(
        &self,
        connection: u64,
        asked: Option<&str>,
    ) -> Result<DesktopDevice, RpcError> {
        let id = asked.unwrap_or_else(|| self.connection_device(connection));
        if id == DESKTOP_DEVICE {
            return Ok(DesktopDevice { id: id.to_owned(), name: "this computer".to_owned() });
        }
        let device = self.remote.device(id)?;
        Ok(DesktopDevice { id: device.id.clone(), name: device.name.clone() })
    }

    fn desktop_result(&self, device: DesktopDevice) -> DesktopResult {
        DesktopResult {
            settings: self.desktop.view(&device.id),
            device,
            catalog: self.desktop.catalog.clone(),
        }
    }

    pub(super) fn desktop_get(
        &self,
        connection: u64,
        p: DesktopGetParams,
    ) -> Result<DesktopResult, RpcError> {
        let device = self.desktop_device(connection, p.device.as_deref())?;
        Ok(self.desktop_result(device))
    }

    pub(super) fn desktop_set(
        &mut self,
        connection: u64,
        p: DesktopSetParams,
    ) -> Result<DesktopResult, RpcError> {
        let DesktopSetParams { settings: next, device } = p;
        let device = self.desktop_device(connection, device.as_deref())?;
        next.check(self.desktop.catalog.as_ref())
            .map_err(|message| RpcError::new(codes::INVALID_PARAMS, message))?;
        let shared = next.shared();
        let screen = next.screen();
        let shared_changed = shared != self.desktop.settings;
        let screen_changed =
            screen != self.desktop.devices.get(&device.id).copied().unwrap_or_default();
        if shared_changed || screen_changed {
            let mut stored = self.desktop.clone();
            stored.settings = shared;
            if screen.is_empty() {
                stored.devices.remove(&device.id);
            } else {
                stored.devices.insert(device.id.clone(), screen);
            }
            self.desktop_file.save(&stored).map_err(save_error)?;
            self.desktop = stored;
            let (desktop, devices) = (&self.desktop, &self.connection_devices);
            self.watchers.retain(|watcher| {
                let watcher_device =
                    devices.get(&watcher.connection).map_or(DESKTOP_DEVICE, String::as_str);
                if !shared_changed && watcher_device != device.id {
                    return true;
                }
                let params = DesktopUpdatedNotification {
                    subscription: watcher.subscription,
                    settings: desktop.view(watcher_device),
                };
                notify(&watcher.out, DESKTOP_UPDATED, params)
            });
        }
        Ok(self.desktop_result(device))
    }

    pub(super) fn desktop_publish(&mut self, p: DesktopPublishParams) -> Result<Empty, RpcError> {
        if self.desktop.catalog.as_ref() == Some(&p.catalog) {
            return Ok(Empty {});
        }
        let stored = Stored { catalog: Some(p.catalog), ..self.desktop.clone() };
        self.desktop_file.save(&stored).map_err(save_error)?;
        self.desktop = stored;
        Ok(Empty {})
    }

    /// A revoked device's screen settings go with it.
    pub(super) fn desktop_forget(&mut self, device: &str) {
        if !self.desktop.devices.contains_key(device) {
            return;
        }
        let mut stored = self.desktop.clone();
        stored.devices.remove(device);
        match self.desktop_file.save(&stored) {
            Ok(()) => self.desktop = stored,
            Err(error) => {
                tracing::warn!(%error, device, "cannot forget a device's screen settings")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_files_screen_settings_become_the_desktops() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.json");
        std::fs::write(&path, r#"{"settings":{"zoom":125,"sidebar_width":300,"editor":"code"}}"#)
            .unwrap();
        let (_, stored) = Stored::open(path);
        assert_eq!(
            stored.settings,
            DesktopSettings { editor: Some("code".into()), ..Default::default() }
        );
        let desktop = stored.view(DESKTOP_DEVICE);
        assert_eq!((desktop.zoom, desktop.sidebar_width), (Some(125), Some(300)));
        assert_eq!(desktop.editor.as_deref(), Some("code"));
        let phone = stored.view("a1b2c3");
        assert_eq!((phone.zoom, phone.sidebar_width), (None, None));
        assert_eq!(phone.editor.as_deref(), Some("code"));
    }
}
