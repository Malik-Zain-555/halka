//! What pages have to ask for.

use super::read;
use browser_core::sites::{Permission, site_of};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, SetPermissionStateCompletedHandler};
use windows::core::{HSTRING, Interface, Result};

const KINDS: [(Permission, COREWEBVIEW2_PERMISSION_KIND); 10] = [
    (Permission::Microphone, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE),
    (Permission::Camera, COREWEBVIEW2_PERMISSION_KIND_CAMERA),
    (Permission::Location, COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION),
    (Permission::Notifications, COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS),
    (Permission::Clipboard, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ),
    (Permission::Sensors, COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS),
    (Permission::Downloads, COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS),
    (Permission::Fonts, COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS),
    (Permission::Windows, COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT),
    (Permission::Midi, COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES),
];

/// `None` for what the engine doesn't know, because this browser decides it alone.
pub(crate) fn kind(p: Permission) -> Option<COREWEBVIEW2_PERMISSION_KIND> {
    KINDS.iter().find(|(known, _)| *known == p).map(|(_, k)| *k)
}

pub(crate) fn state(may: Option<bool>) -> COREWEBVIEW2_PERMISSION_STATE {
    match may {
        None => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
        Some(true) => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        Some(false) => COREWEBVIEW2_PERMISSION_STATE_DENY,
    }
}

pub(crate) fn change(
    profile: &ICoreWebView2Profile4,
    list: &ICoreWebView2PermissionSettingCollectionView,
    site: Option<&str>,
    which: Option<Permission>,
    may: Option<bool>,
) -> Result<()> {
    let mut count = 0;
    unsafe { list.Count(&mut count)? };
    for i in 0..count {
        unsafe {
            let entry = list.GetValueAtIndex(i)?;
            let mut what = COREWEBVIEW2_PERMISSION_KIND::default();
            entry.PermissionKind(&mut what)?;
            let origin = read(|out| entry.PermissionOrigin(out))?;
            let ours = which.map_or_else(|| KINDS.iter().any(|(_, k)| *k == what), |p| kind(p) == Some(what));
            if ours && site.is_none_or(|s| site_of(&origin).as_deref() == Some(s)) {
                let done = SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(())));
                profile.SetPermissionState(what, &HSTRING::from(origin), state(may), &done)?;
            }
        }
    }
    Ok(())
}

/// A page waits for an answer. Dropping this without one refuses, this time only.
pub struct PermissionRequest {
    args: ICoreWebView2PermissionRequestedEventArgs3,
    deferral: ICoreWebView2Deferral,
    pub permission: Permission,
    /// The address of what asks: the page, or a frame in it.
    pub url: String,
}

impl PermissionRequest {
    /// `None` for kinds the engine asks about itself: changing files, where its question names the file, and autoplay.
    pub(crate) fn from(args: ICoreWebView2PermissionRequestedEventArgs) -> Result<Option<PermissionRequest>> {
        unsafe {
            let mut asked = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut asked)?;
            let Some((permission, _)) = KINDS.iter().find(|(_, k)| *k == asked) else { return Ok(None) };
            let args: ICoreWebView2PermissionRequestedEventArgs3 = args.cast()?;
            // Refused unless answered, and nothing is written down by accident.
            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
            args.SetSavesInProfile(false)?;
            args.SetHandled(true)?;
            let url = read(|out| args.Uri(out))?;
            Ok(Some(PermissionRequest { deferral: args.GetDeferral()?, args, permission: *permission, url }))
        }
    }

    /// With `keep`, the engine uses the answer for later visits too and no longer asks for this origin.
    pub fn answer(self, allow: bool, keep: bool) {
        unsafe {
            // First, so that nothing is allowed for longer than meant if this fails.
            if self.args.SetSavesInProfile(keep).is_ok() {
                let _ = self.args.SetState(state(Some(allow)));
            }
        }
    }
}

impl Drop for PermissionRequest {
    fn drop(&mut self) {
        let _ = unsafe { self.deferral.Complete() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_has_its_kind() {
        for p in Permission::ALL {
            assert_eq!(kind(p).is_none(), p == Permission::Popups);
        }
    }
}
