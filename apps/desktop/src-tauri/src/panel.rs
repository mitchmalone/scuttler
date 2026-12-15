use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, LogicalPosition, Manager};
use tauri_nspanel::{
    tauri_panel, CollectionBehavior, ManagerExt, Panel, PanelLevel, StyleMask, WebviewWindowExt,
};

use crate::error::{CmdError, CmdResult};

pub const PANEL_WIDTH: f64 = 640.0;
/// The widest a tenant may ask for (`resize`); the scratchpad's 860 is the only wide one.
const PANEL_WIDTH_MAX: f64 = 1200.0;

/// The tenant showing asked to outlive a click elsewhere (the scratchpad: notes are
/// pasted between apps, DECISIONS 2026-12-15). While set, losing key status does not
/// hide the panel; Esc and the hotkeys still do. Cleared by every hide and by the
/// next `resize` that does not ask for it, so it never outlasts its tenant.
static PINNED: AtomicBool = AtomicBool::new(false);

tauri_panel! {
    panel!(ScuttlerPanel {
        config: {
            can_become_key_window: true,
            is_floating_panel: true
        }
    })

    panel_event!(ScuttlerPanelEvents {
        window_did_resign_key(notification: &NSNotification) -> ()
    })
}

/// Make a freshly converted panel non-activating: it can show, and take key status if its
/// class allows, without scuttler becoming the active app (invariant 6). Shared by the
/// launcher, the bars and the loupe so all three fail the same way.
///
/// AppKit can refuse a style mask by raising; tauri-nspanel hands that back as an error
/// instead of aborting the process. Replacing the mask is what scuttler has always done,
/// so it goes first. If AppKit rejects the replacement, adding the one flag to whatever
/// mask the window already has is the gentler ask. If both fail the window stays as Tauri
/// built it and the app carries on: a panel that activates on click is a focus regression
/// the log names, a missing launcher is no app at all.
pub fn set_nonactivating(panel: &dyn Panel, who: &str) {
    let mask = StyleMask::empty().nonactivating_panel();
    let Err(replace) = panel.set_style_mask(mask.into()) else {
        return;
    };
    eprintln!("[scuttler {who}] nonactivating style mask rejected, adding it instead: {replace}");
    if let Err(add) = panel.add_style_mask(mask.into()) {
        eprintln!("[scuttler {who}] nonactivating style mask not applied, may take focus: {add}");
    }
}

/// Convert the main window into the non-activating floating panel. The whole product hangs
/// on this dance: the panel takes key status (so typing lands in it) without ever activating
/// scuttler, so dismissing it hands focus straight back to whatever was frontmost.
pub fn init(app: &AppHandle) -> CmdResult<()> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| CmdError::Internal("main window missing".into()))?;

    let panel = window
        .to_panel::<ScuttlerPanel>()
        .map_err(|e| CmdError::Internal(format!("to_panel failed: {e}")))?;

    panel.set_level(PanelLevel::Status.value());
    set_nonactivating(panel.as_ref(), "panel");
    panel.set_collection_behavior(
        CollectionBehavior::new()
            .full_screen_auxiliary()
            .can_join_all_spaces()
            .into(),
    );
    panel.set_hides_on_deactivate(false);

    // Click-outside dismiss: losing key status hides the panel.
    let events = ScuttlerPanelEvents::new();
    let handle = app.clone();
    events.window_did_resign_key(move |_notification| {
        if PINNED.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(panel) = handle.get_webview_panel("main") {
            if panel.is_visible() {
                panel.hide();
                let _ = handle.emit("panel-hidden", crate::timing::stamp());
            }
        }
    });
    panel.set_event_handler(Some(events.as_ref()));
    // NSWindow delegates are weak references; the handler must outlive the panel.
    std::mem::forget(events);

    Ok(())
}

pub fn toggle(app: &AppHandle) {
    let Ok(panel) = app.get_webview_panel("main") else {
        return;
    };
    // A pinned tenant is on screen but is not the prompt: the summon hotkey swaps it
    // for a fresh prompt instead of hiding it.
    if panel.is_visible() && !PINNED.load(Ordering::Relaxed) {
        hide(app);
    } else {
        show(app);
    }
}

/// A tenant's own hotkey (the scratchpad's, shortcut.rs): hide it if it is the pinned
/// tenant on screen, otherwise summon straight into it, as `open_panel` does.
pub fn toggle_tenant(app: &AppHandle, id: &str) {
    let Ok(panel) = app.get_webview_panel("main") else {
        return;
    };
    if panel.is_visible() && PINNED.load(Ordering::Relaxed) {
        hide(app);
    } else {
        show(app);
        let _ = app.emit("open-panel", id);
    }
}

pub fn show(app: &AppHandle) {
    let started = std::time::Instant::now();
    // The hotkey handler reaches here synchronously (shortcut::handle → toggle), so this
    // is "hotkey received" for the summon timing; None unless SCUTTLER_TIMING is set.
    let received = crate::timing::stamp();
    let Ok(panel) = app.get_webview_panel("main") else {
        return;
    };
    position_on_mouse_screen(app);
    // Fresh prompt every summon (PRD §4.1): the frontend clears on this event, and
    // measures its first painted frame against the stamp (timing.rs).
    let _ = app.emit("panel-shown", received);
    panel.show_and_make_key();
    // §7 budget: hotkey → visible < 100ms. This measures the native side of that path.
    eprintln!("[scuttler perf] summon {}µs", started.elapsed().as_micros());
    crate::timing::record_show(received);
}

/// Flash a one-line confirmation ("Copied #FF6B8C to clipboard") without taking key
/// focus: the panel orders front on the mouse screen, the frontend renders the `toast`
/// row and hides itself on a short timer. Used after actions that finish while the
/// panel is already dismissed (the color sampler); a macOS notification would need a
/// granted permission (invariant 1), this needs none.
pub fn flash(app: &AppHandle, text: &str) {
    position_on_mouse_screen(app);
    let _ = app.emit("toast", text);
    // Give the webview a beat to swap the stale rows for the toast row before the
    // window orders front, so no old content flashes.
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let inner = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Ok(panel) = inner.get_webview_panel("main") {
                panel.show();
            }
        });
    });
}

pub fn hide(app: &AppHandle) {
    let Ok(panel) = app.get_webview_panel("main") else {
        return;
    };
    PINNED.store(false, Ordering::Relaxed);
    panel.hide();
    let _ = app.emit("panel-hidden", crate::timing::stamp());
}

/// Horizontally centered, ~30% down, on the screen containing the mouse pointer (PRD §4.1).
/// Geometry comes from screens.rs in CG points — Tauri's own `monitor_from_point` never
/// matches on Retina (JOURNAL 2026-08-19), which is why this used to land on the primary.
fn position_on_mouse_screen(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let (screen, _) = crate::screens::under_mouse();
    // The window's own width, not PANEL_WIDTH: a wide tenant may still be showing, and
    // `resize` narrows about the centre afterwards.
    let width = logical_width(&window).unwrap_or(PANEL_WIDTH);
    let x = screen.x + (screen.width - width) / 2.0;
    let y = screen.y + screen.height * 0.30;
    let _ = window.set_position(LogicalPosition::new(x, y));
}

fn logical_width(window: &tauri::WebviewWindow) -> Option<f64> {
    let scale = window.scale_factor().ok()?;
    Some(window.outer_size().ok()?.to_logical::<f64>(scale).width)
}

/// Resize keeping the top edge anchored (the panel grows downward as results appear).
/// `width` is for a tenant wider than the prompt; the panel widens and narrows about its
/// centre. `pinned` is that tenant asking to stay through a click elsewhere (`PINNED`).
pub fn resize(app: &AppHandle, height: f64, width: Option<f64>, pinned: bool) -> CmdResult<()> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| CmdError::Internal("main window missing".into()))?;
    PINNED.store(pinned, Ordering::Relaxed);
    let width = width
        .unwrap_or(PANEL_WIDTH)
        .clamp(PANEL_WIDTH, PANEL_WIDTH_MAX);
    let scale = window.scale_factor()?;
    let mut top_left = window.outer_position()?.to_logical::<f64>(scale);
    let current = window.outer_size()?.to_logical::<f64>(scale).width;
    top_left.x += (current - width) / 2.0;
    window.set_size(tauri::LogicalSize::new(width, height))?;
    window.set_position(top_left)?;
    Ok(())
}
