//! CoreWLAN, the repo's dedicated-unsafe module for it (same shape as
//! `coreaudio.rs`). Two uses: signal strength (`rssiValue`: unlike the
//! SSID/BSSID, which macOS 14+ redacts without Location Services, JOURNAL
//! 2026-08-16, RSSI needs no permission and no prompt) and joining a network
//! with a password (`associate`), so the password stays in-process instead of
//! on `networksetup`'s argv. Dynamic class lookup plus one framework link — no
//! binding crate for a handful of messages.

use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

#[link(name = "CoreWLAN", kind = "framework")]
unsafe extern "C" {}

/// Received signal strength of the current association in dBm (typically
/// -30 … -90), or None when there is no Wi-Fi interface / association.
pub fn rssi() -> Option<i32> {
    let cls = AnyClass::get(c"CWWiFiClient")?;
    // SAFETY: documented CoreWLAN class methods and plain getters — a shared
    // singleton, its default interface (nullable), and an NSInteger. Nothing
    // is retained past this call. Callable from any thread.
    unsafe {
        let client: *mut AnyObject = objc2::msg_send![cls, sharedWiFiClient];
        if client.is_null() {
            return None;
        }
        let iface: *mut AnyObject = objc2::msg_send![client, interface];
        if iface.is_null() {
            return None;
        }
        let value: isize = objc2::msg_send![iface, rssiValue];
        // 0 is "not associated", never a real reading.
        (value != 0).then_some(value as i32)
    }
}

/// Join `ssid` with `password` through CoreWLAN: scan for networks with that
/// name, take the strongest hit, `associateToNetwork:password:error:`. The
/// password crosses no process boundary scuttler controls (it goes to the
/// Wi-Fi daemon over XPC, as System Settings' does). Errors are CoreWLAN's
/// own `localizedDescription`; the password is never in them.
pub fn associate(ssid: &str, password: &str) -> Result<(), String> {
    let cls = AnyClass::get(c"CWWiFiClient").ok_or("CoreWLAN unavailable")?;
    let name = NSString::from_str(ssid);
    let secret = NSString::from_str(password);
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: documented CoreWLAN messages with their documented types:
        // `sharedWiFiClient` and `interface` return nullable objects (checked);
        // `scanForNetworksWithName:error:` takes an NSString and an `NSError **`
        // out-param and returns a nullable autoreleased NSSet<CWNetwork *>;
        // `allObjects`/`count`/`objectAtIndex:` are NSSet/NSArray getters with
        // the index bounded by `count`; `rssiValue` is an NSInteger. Every
        // object read here is autoreleased and used only inside this pool;
        // `name` and `secret` outlive it. Callable from any thread.
        unsafe {
            let client: *mut AnyObject = objc2::msg_send![cls, sharedWiFiClient];
            if client.is_null() {
                return Err("no Wi-Fi client".to_owned());
            }
            let iface: *mut AnyObject = objc2::msg_send![client, interface];
            if iface.is_null() {
                return Err("no Wi-Fi interface".to_owned());
            }
            let mut error: *mut AnyObject = std::ptr::null_mut();
            let found: *mut AnyObject = objc2::msg_send![
                iface,
                scanForNetworksWithName: &*name,
                error: &mut error as *mut *mut AnyObject
            ];
            if found.is_null() {
                return Err(describe(error, "scan failed"));
            }
            let all: *mut AnyObject = objc2::msg_send![found, allObjects];
            let count: usize = objc2::msg_send![all, count];
            let mut best: *mut AnyObject = std::ptr::null_mut();
            let mut best_rssi = isize::MIN;
            for i in 0..count {
                let network: *mut AnyObject = objc2::msg_send![all, objectAtIndex: i];
                let rssi: isize = objc2::msg_send![network, rssiValue];
                if best.is_null() || rssi > best_rssi {
                    best = network;
                    best_rssi = rssi;
                }
            }
            if best.is_null() {
                return Err(format!("{ssid} not found nearby"));
            }
            let mut error: *mut AnyObject = std::ptr::null_mut();
            let joined: bool = objc2::msg_send![
                iface,
                associateToNetwork: best,
                password: &*secret,
                error: &mut error as *mut *mut AnyObject
            ];
            if joined {
                Ok(())
            } else {
                Err(describe(error, "could not join"))
            }
        }
    })
}

/// An `NSError *` out-param as text: its `localizedDescription`, or `fallback`
/// when CoreWLAN left it nil.
///
/// # Safety
/// `error` must be null or a valid `NSError *` alive for the call.
unsafe fn describe(error: *mut AnyObject, fallback: &str) -> String {
    if error.is_null() {
        return fallback.to_owned();
    }
    // SAFETY: the caller guarantees a live NSError; `localizedDescription` is
    // a non-null NSString getter on it, borrowed only for this copy.
    unsafe {
        let text: *mut NSString = objc2::msg_send![error, localizedDescription];
        match text.as_ref() {
            Some(text) => text.to_string(),
            None => fallback.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2::runtime::{AnyClass, Sel};

    /// The selectors `associate` sends exist on CWInterface with the argument
    /// and return types it passes. Introspection only: nothing is scanned or
    /// joined.
    #[test]
    fn associate_selectors_match_corewlan() {
        let iface = AnyClass::get(c"CWInterface").expect("CoreWLAN linked");
        let types = |name: &std::ffi::CStr| {
            let method = iface
                .instance_method(Sel::register(name))
                .unwrap_or_else(|| panic!("{name:?} missing"));
            let args: Vec<String> = (0..method.arguments_count())
                .map(|i| {
                    method
                        .argument_type(i)
                        .map(|t| t.to_string_lossy().into_owned())
                        .unwrap_or_default()
                        // `o^@` is `^@` with the `out` qualifier: a hint, not a type.
                        .trim_start_matches(['r', 'n', 'N', 'o', 'O', 'R', 'V'])
                        .to_owned()
                })
                .collect();
            (method.return_type().to_string_lossy().into_owned(), args)
        };
        let (ret, args) = types(c"scanForNetworksWithName:error:");
        assert_eq!(ret, "@");
        assert_eq!(args[2..], ["@".to_string(), "^@".to_string()]);
        let (ret, args) = types(c"associateToNetwork:password:error:");
        assert!(ret == "B" || ret == "c", "BOOL return, got {ret}");
        assert_eq!(
            args[2..],
            ["@".to_string(), "@".to_string(), "^@".to_string()]
        );
        assert!(iface.instance_method(Sel::register(c"rssiValue")).is_some());
    }
}
