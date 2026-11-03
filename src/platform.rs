//! The small seam between app behavior and the desktop operating system.

/// Read on appearance changes and window activation, outside rendering.
pub fn system_accent() -> Option<gpui_kit::Rgba> {
    // Fixtures keep a reproducible palette regardless of the developer's settings.
    if cfg!(test) || (cfg!(feature = "snapshot") && std::env::var_os("RECON_SNAPSHOT").is_some()) {
        return None;
    }
    #[cfg(target_os = "macos")]
    return native_control_accent();
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(target_os = "macos")]
fn native_control_accent() -> Option<gpui_kit::Rgba> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    let colour =
        NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(gpui_kit::Rgba {
        r: colour.redComponent().clamp(0.0, 1.0) as f32,
        g: colour.greenComponent().clamp(0.0, 1.0) as f32,
        b: colour.blueComponent().clamp(0.0, 1.0) as f32,
        a: 1.0,
    })
}

/// The window background for the translucent setting: Liquid Glass supplies its own
/// backdrop, so the window only needs to be transparent; elsewhere GPUI blurs it.
pub fn window_background(translucent: bool) -> gpui_kit::WindowBackgroundAppearance {
    if !translucent {
        gpui_kit::WindowBackgroundAppearance::Opaque
    } else if liquid_glass_available() {
        gpui_kit::WindowBackgroundAppearance::Transparent
    } else {
        gpui_kit::WindowBackgroundAppearance::Blurred
    }
}

/// Whether the system offers Liquid Glass (macOS 26 and later).
pub fn liquid_glass_available() -> bool {
    if cfg!(test) || (cfg!(feature = "snapshot") && std::env::var_os("RECON_SNAPSHOT").is_some()) {
        return false;
    }
    #[cfg(target_os = "macos")]
    return glass::class().is_some();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Put Liquid Glass behind the window's content, or take it away. Call after the
/// background appearance from [`window_background`] is applied.
pub fn set_liquid_glass(window: &gpui_kit::Window, enabled: bool) {
    #[cfg(target_os = "macos")]
    if liquid_glass_available() {
        glass::set(window, enabled);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, enabled);
}

#[cfg(target_os = "macos")]
mod glass {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub(super) fn class() -> Option<&'static AnyClass> {
        AnyClass::get(c"NSGlassEffectView")
    }

    pub(super) fn set(window: &gpui_kit::Window, enabled: bool) {
        let Some(class) = class() else { return };
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return;
        };
        // SAFETY: the handle's view is GPUI's live NSView for this window, used on the main
        // thread; every message below is a documented NSView / NSWindow method.
        unsafe {
            let view = handle.ns_view.as_ptr() as *mut AnyObject;
            let ns_window: *mut AnyObject = msg_send![view, window];
            if ns_window.is_null() {
                return;
            }
            let content: *mut AnyObject = msg_send![ns_window, contentView];
            if content.is_null() {
                return;
            }
            let subviews: *mut AnyObject = msg_send![content, subviews];
            let count: usize = msg_send![subviews, count];
            let mut existing: *mut AnyObject = std::ptr::null_mut();
            for index in 0..count {
                let child: *mut AnyObject = msg_send![subviews, objectAtIndex: index];
                let is_glass: bool = msg_send![child, isKindOfClass: class];
                if is_glass {
                    existing = child;
                    break;
                }
            }
            match (enabled, existing.is_null()) {
                (true, true) => {
                    // The same placement GPUI uses for its blur: below the rendered layer,
                    // filling and following the content view.
                    let bounds: objc2_core_foundation::CGRect = msg_send![content, bounds];
                    let glass: *mut AnyObject = msg_send![class, alloc];
                    let glass: *mut AnyObject = msg_send![glass, initWithFrame: bounds];
                    // NSViewWidthSizable | NSViewHeightSizable
                    let _: () = msg_send![glass, setAutoresizingMask: 2usize | 16usize];
                    // NSWindowBelow, relative to no sibling: underneath everything.
                    let _: () = msg_send![
                        content,
                        addSubview: glass,
                        positioned: -1isize,
                        relativeTo: std::ptr::null_mut::<AnyObject>()
                    ];
                    let _: () = msg_send![glass, release];
                }
                (false, false) => {
                    let _: () = msg_send![existing, removeFromSuperview];
                }
                _ => {}
            }
        }
    }
}

/// Record panics in `<state>/crash.log` before the default hook runs. A panic inside an
/// AppKit callback aborts the process, and an app opened from Finder has no terminal, so
/// without this the message and source location are lost.
pub fn install_crash_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = crate::paths::state_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join("crash.log");
            // Keep the log bounded: start over once it passes 1 MiB.
            let fresh = std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 1 << 20);
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(!fresh)
                .write(true)
                .truncate(fresh)
                .open(&path);
            if let Ok(mut file) = file {
                use std::io::Write as _;
                let when = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs())
                    .unwrap_or_default();
                let thread = std::thread::current();
                let _ = writeln!(
                    file,
                    "--- {} Recon {} on {} (unix {when})\n{info}\n{}",
                    thread.name().unwrap_or("unnamed"),
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::backtrace::Backtrace::force_capture(),
                );
            }
        }
        previous(info);
    }));
}

pub const SHELL: &str = if cfg!(windows) {
    "Windows PowerShell 5.1"
} else {
    "/bin/sh"
};

pub const fn file_manager_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in file manager"
    }
}

pub fn binding(source: &str) -> String {
    if !cfg!(target_os = "macos") {
        source
            .replace("alt-cmd-shift-r", "alt-shift-r")
            .replace("alt-cmd-r", "alt-r")
            .replace("ctrl-cmd", "ctrl-alt")
            .replace("cmd", "ctrl")
    } else {
        source.to_owned()
    }
}

pub fn shortcut(source: &str) -> String {
    if cfg!(target_os = "macos") {
        return source.to_owned();
    }
    let mut modifiers = Vec::new();
    if source.contains('⌘') || source.contains('⌃') {
        modifiers.push("Ctrl");
    }
    if source.contains('⌃') || source.contains('⌥') {
        // Wrap shortcuts use Alt+R to avoid Ctrl+Alt+R (follow redirect).
        if source.contains('⌥') && source.contains('R') && !source.contains('⌃') {
            modifiers.retain(|modifier| *modifier != "Ctrl");
        }
        modifiers.push("Alt");
    }
    if source.contains('⇧') {
        modifiers.push("Shift");
    }
    let key = source
        .replace(['⌘', '⌃', '⌥', '⇧'], "")
        .replace('↵', "Enter")
        .replace('⌫', "Backspace");
    modifiers.push(&key);
    modifiers.join("+")
}
