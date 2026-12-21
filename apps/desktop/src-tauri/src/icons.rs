use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Emitter, Manager};

use crate::indexer::{IndexItem, ItemKind};

/// Cache filename for an app's icon: content-addressed by bundle path + mtime, so an app
/// update naturally invalidates its icon (PRD keys by bundle id + version; path+mtime is the
/// same property with less plist parsing).
fn cache_name(app_path: &str) -> Option<String> {
    let mtime = fs::metadata(app_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())?;
    let mut hasher = DefaultHasher::new();
    app_path.hash(&mut hasher);
    mtime.hash(&mut hasher);
    Some(format!("{:016x}.png", hasher.finish()))
}

pub fn icon_path(icon_dir: &Path, app_path: &str) -> Option<PathBuf> {
    cache_name(app_path).map(|n| icon_dir.join(n))
}

/// Fill `icon` for items whose cached PNG already exists on disk (apps and link favicons).
pub fn annotate_cached(items: &mut [IndexItem], icon_dir: &Path) {
    for item in items.iter_mut() {
        let cached = match item.kind {
            ItemKind::App => icon_path(icon_dir, &item.path),
            ItemKind::Link => Some(crate::favicon::link_icon_path(icon_dir, &item.path)),
            _ => None,
        };
        if let Some(p) = cached {
            // Zero-byte files are failed-extraction markers, not icons.
            if fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false) {
                item.icon = Some(p.to_string_lossy().into_owned());
            }
        }
    }
}

/// Extract any missing icons, then re-annotate state and notify. The actual extraction runs
/// in a throwaway child process (`scuttler --extract-icons <dir>`): AppKit's icon machinery
/// keeps whatever it rasterizes in a shared cache that nothing in-process gives back, so the
/// app's own footprint never carries it. `native_icon_png` keeps that cache small (one
/// 128 px rendition per icon); exiting the child drops it (LEARNINGS, 2026-11-30).
pub fn extract_missing(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<crate::AppState>();
        let icon_dir = state.icon_dir.clone();
        let _ = fs::create_dir_all(&icon_dir);

        let missing = {
            let index = state.index.read().unwrap();
            index
                .iter()
                .filter(|i| i.kind == ItemKind::App && i.icon.is_none())
                // Failed-extraction markers exist on disk; only truly-unattempted apps count.
                .filter(|i| icon_path(&icon_dir, &i.path).is_none_or(|p| !p.exists()))
                .count()
        };
        if missing == 0 {
            return;
        }

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let ok = std::process::Command::new(exe)
            .arg("--extract-icons")
            .arg(&icon_dir)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("[scuttler] icon extraction subprocess failed");
        }

        let mut index = state.index.write().unwrap();
        annotate_cached(&mut index, &icon_dir);
        drop(index);
        let _ = app.emit("icons-updated", ());
    });
}

/// Entry point for the `--extract-icons <dir>` child process: extract every missing app
/// icon into the cache directory, then exit (taking AppKit's icon caches with it).
pub fn extract_cli(icon_dir: &Path) {
    let _ = fs::create_dir_all(icon_dir);
    for item in crate::indexer::scan(&[], false) {
        if item.kind != ItemKind::App {
            continue;
        }
        if let Some(dest) = icon_path(icon_dir, &item.path) {
            if !dest.exists() && !extract_icon(&item.path, &dest) {
                // Zero-byte marker: don't retry this app version on every index refresh.
                let _ = fs::write(&dest, []);
            }
        }
    }
}

const ICON_SIZE: isize = 128;

/// NSWorkspace icon -> 128px PNG on disk. Returns false (and stays quiet) on any
/// failure — a missing icon is cosmetic.
fn extract_icon(app_path: &str, dest: &Path) -> bool {
    native_icon_png(app_path).is_some_and(|png| fs::write(dest, png).is_ok())
}

/// Render the app's icon straight into a 128px bitmap and return it as PNG bytes.
///
/// Why drawing and not `TIFFRepresentation`: the icon NSWorkspace hands back is a lazy,
/// resolution-independent image, and asking it for a TIFF makes it rasterize *every*
/// representation it carries (16 px to 1024 px @2x) and keep those rasters in its shared
/// icon cache, which neither an autorelease pool nor `recache()` empties. That was about
/// 24 MB per app and 3.5 GB peak for one pass over 145 apps (2026-11-30). Drawing into a
/// 128 px context asks for one small rendition (64 KB of pixels), so there is nothing big
/// to cache and no full-size PNG to decode and downscale afterwards.
fn native_icon_png(app_path: &str) -> Option<Vec<u8>> {
    use objc2::AllocAnyThread;
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
        NSGraphicsContext, NSWorkspace,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    // One pool per icon, so the image, the context and the PNG data go as each icon ends.
    objc2::rc::autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(app_path));
        // SAFETY: a null planes pointer asks AppKit to allocate and own the pixel buffer;
        // the rest describes a valid meshed 8-bit RGBA layout (4 samples with alpha, row
        // and pixel strides 0 so AppKit computes them). NSDeviceRGBColorSpace is an
        // immutable AppKit constant, only read here.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                ICON_SIZE,
                ICON_SIZE,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        let side = ICON_SIZE as f64;
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side));
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        // A zero source rect means the whole image.
        image.drawInRect_fromRect_operation_fraction(
            rect,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
        );
        ctx.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();
        // SAFETY: an empty NSDictionary is a valid properties argument (no options).
        let data = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        Some(data.to_vec())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rss_mb() -> f64 {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<f64>()
            .unwrap()
            / 1024.0
    }

    /// Stage probe (run with --ignored): does the objc side alone leak?
    #[test]
    #[ignore]
    fn bulk_native_png_only_probe() {
        let apps = crate::indexer::scan(&[], false);
        let before = rss_mb();
        let mut n = 0;
        for app in apps.iter().filter(|a| a.kind == ItemKind::App) {
            if native_icon_png(&app.path).is_some() {
                n += 1;
            }
        }
        eprintln!("native png x{n}: RSS {before:.0} MB -> {:.0} MB", rss_mb());
    }

    /// Diagnostic (run with --ignored): RSS of a whole in-process pass. With the
    /// TIFFRepresentation path this read multi-GB (about 24 MB an icon); drawing at
    /// 128 px keeps it in the tens of MB. A jump back up means a full-size rasterization
    /// crept back in.
    #[test]
    #[ignore]
    fn bulk_extraction_in_process_rss() {
        let dir = std::env::temp_dir().join("scuttler-icon-bulk");
        let _ = fs::create_dir_all(&dir);
        let apps = crate::indexer::scan(&[], false);
        let before = rss_mb();
        let mut n = 0;
        for app in apps.iter().filter(|a| a.kind == ItemKind::App) {
            let dest = dir.join(format!("{n}.png"));
            if extract_icon(&app.path, &dest) {
                n += 1;
            }
        }
        eprintln!(
            "extracted {n} icons in-process, RSS {before:.0} MB -> {:.0} MB",
            rss_mb()
        );
    }

    #[test]
    fn extracts_a_real_app_icon_as_png() {
        let dir = std::env::temp_dir().join("scuttler-icon-test");
        let _ = fs::create_dir_all(&dir);
        let dest = dir.join("calculator.png");
        let _ = fs::remove_file(&dest);
        assert!(extract_icon("/System/Applications/Calculator.app", &dest));
        let bytes = fs::read(&dest).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR width and height: rendered at the cache size, never the full raster.
        assert_eq!(&bytes[16..24], &[0, 0, 0, 128, 0, 0, 0, 128]);
    }
}
