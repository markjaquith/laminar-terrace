//! Frontmost application lookup.
//!
//! `NSWorkspace` only refreshes `frontmostApplication` when the main run loop
//! processes its notifications, so this must run on the main thread and spins
//! the run loop once (non-blocking, ~0.3ms) before reading.

use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};

use crate::config::AppInfo;

pub fn frontmost_app() -> Option<AppInfo> {
    // SAFETY: kCFRunLoopDefaultMode is an immutable static CFString.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::run_in_mode(mode, 0.0, false);
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(AppInfo {
        bundle_id: app.bundleIdentifier().map(|s| s.to_string()),
        name: app.localizedName().map(|s| s.to_string()),
    })
}
