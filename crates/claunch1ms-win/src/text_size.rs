//! "Text size" in Windows' accessibility settings. Unlike the scale of a
//! screen, Windows leaves it to each program to heed it.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegGetValueW,
    RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows::core::{PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Accessibility");

/// How much larger than usual text is to be, 1 to 2.25.
pub fn scale() -> f32 {
    let (mut percent, mut bytes) = (100u32, size_of::<u32>() as u32);
    // SAFETY: writes one u32, whose size `bytes` gives.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            w!("TextScaleFactor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut percent).cast()),
            Some(&mut bytes),
        )
    };
    // It is not there until it is changed for the first time.
    if status == ERROR_SUCCESS { percent.clamp(100, 225) as f32 / 100.0 } else { 1.0 }
}

/// Call `changed` whenever it is changed, on a thread of its own that sleeps
/// meanwhile, for as long as the process lives.
pub fn watch(changed: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("text size".into()).spawn(move || {
        let mut key = HKEY::default();
        // SAFETY: `key` receives the opened key, which stays open for good.
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, KEY, None, KEY_NOTIFY, &mut key) } != ERROR_SUCCESS {
            return;
        }
        let mut last = scale();
        // SAFETY: the key is open; returns when a value in it was changed.
        while unsafe { RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, None, false) }
            == ERROR_SUCCESS
        {
            let now = scale();
            if now != last {
                last = now;
                changed();
            }
        }
    });
}
