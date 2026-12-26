use core::ffi::c_void;
use std::{
    mem::size_of,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
pub mod displays;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WAIT_OBJECT_0},
        Graphics::{
            Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
            Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
                MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
            },
        },
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Registry::{
                HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
                RegGetValueW,
            },
            Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::{
                FindWindowW, GetShellWindow, GetSystemMetrics, SM_SHUTTINGDOWN,
                SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
            },
        },
    },
    core::{BOOL, Owned, PCWSTR, s, w},
};

const WIN10_HOST_BACKDROP_MIN_BUILD: u32 = 18362;
const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_HOSTBACKDROP: i32 = 5;

const WIN10_BACKDROP_UNKNOWN: u8 = 0;
const WIN10_BACKDROP_SUPPORTED: u8 = 1;
const WIN10_BACKDROP_FAILED: u8 = 2;

const SHELL_EVENT_WAIT: Duration = Duration::from_secs(15);
const SHELL_WINDOWS_WAIT_AFTER_LOGON: Duration = Duration::from_secs(5);
const SHELL_WINDOWS_WAIT_WARM: Duration = Duration::from_secs(3);
const SHELL_POLL_STEP: Duration = Duration::from_millis(100);

/// Result of waiting for the Windows desktop shell (`explorer.exe`) at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellWaitOutcome {
    /// `explorer.exe` has signaled readiness and created both the desktop
    /// shell window (`Progman`) and primary taskbar (`Shell_TrayWnd`).
    Ready,
    /// Bounded wait elapsed before the shell finished starting.
    TimedOut,
    /// Windows is shutting down or signing out; startup should abort cleanly.
    ShuttingDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadyEventState {
    Absent,
    AlreadySignaled,
    SignaledAfterWait,
    TimedOut,
}

/// Returns `true` when `explorer.exe` has created both the desktop shell window
/// (`GetShellWindow`, i.e. `Progman`) and the primary taskbar (`Shell_TrayWnd`).
#[must_use]
pub fn shell_windows_ready() -> bool {
    // SAFETY: Read-only window handle queries with a static class name.
    unsafe { !GetShellWindow().is_invalid() && FindWindowW(w!("Shell_TrayWnd"), None).is_ok() }
}

fn session_shutting_down() -> bool {
    // SAFETY: Read-only system metrics query.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

fn wait_on_shell_ready_event(timeout: Duration) -> ReadyEventState {
    // SAFETY: Opens Winlogon/Explorer's per-session readiness event with
    // SYNCHRONIZE-only access; `Owned` closes the handle on every exit path.
    let event = match unsafe {
        OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("Local\\ShellReadyEvent"),
        )
    } {
        Ok(event) => event,
        Err(_) => return ReadyEventState::Absent,
    };
    let event = unsafe { Owned::new(event) };
    // Fast-path: already signaled on any normal launch after logon.
    if unsafe { WaitForSingleObject(*event, 0) } == WAIT_OBJECT_0 {
        return ReadyEventState::AlreadySignaled;
    }
    let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    if unsafe { WaitForSingleObject(*event, ms) } == WAIT_OBJECT_0 {
        ReadyEventState::SignaledAfterWait
    } else {
        ReadyEventState::TimedOut
    }
}

fn wait_for_shell_ready_with(
    mut shutting_down: impl FnMut() -> bool,
    mut wait_event: impl FnMut(Duration) -> ReadyEventState,
    mut windows_ready: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration),
) -> ShellWaitOutcome {
    if shutting_down() {
        return ShellWaitOutcome::ShuttingDown;
    }
    let event_state = wait_event(SHELL_EVENT_WAIT);
    if shutting_down() {
        return ShellWaitOutcome::ShuttingDown;
    }
    if windows_ready() {
        return ShellWaitOutcome::Ready;
    }
    let window_budget = match event_state {
        ReadyEventState::SignaledAfterWait | ReadyEventState::Absent => {
            SHELL_WINDOWS_WAIT_AFTER_LOGON
        }
        ReadyEventState::AlreadySignaled => SHELL_WINDOWS_WAIT_WARM,
        ReadyEventState::TimedOut => Duration::ZERO,
    };
    let mut waited = Duration::ZERO;
    while waited < window_budget {
        sleep(SHELL_POLL_STEP);
        waited += SHELL_POLL_STEP;
        if shutting_down() {
            return ShellWaitOutcome::ShuttingDown;
        }
        if windows_ready() {
            return ShellWaitOutcome::Ready;
        }
    }
    ShellWaitOutcome::TimedOut
}

/// Waits for `explorer.exe` to finish initializing the desktop shell before
/// Muelle allocates graphics resources, spawns workers or touches `Shell_TrayWnd`
/// (issue #189).
///
/// Uses the kernel `Local\ShellReadyEvent` (`0%` CPU while waiting at logon)
/// and returns immediately (`< 0.1 ms`, zero sleeps) on normal launches once
/// the desktop session is already running.
#[must_use]
pub fn wait_for_shell_ready() -> (ShellWaitOutcome, Duration) {
    let started = Instant::now();
    let outcome = wait_for_shell_ready_with(
        session_shutting_down,
        wait_on_shell_ready_event,
        shell_windows_ready,
        std::thread::sleep,
    );
    (outcome, started.elapsed())
}

static WIN10_BACKDROP_STATE: AtomicU8 = AtomicU8::new(WIN10_BACKDROP_UNKNOWN);

fn next_win10_state(current: u8, ok: bool) -> u8 {
    if ok {
        WIN10_BACKDROP_SUPPORTED
    } else if current == WIN10_BACKDROP_UNKNOWN {
        WIN10_BACKDROP_FAILED
    } else {
        current
    }
}

#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: u32,
    gradient_color: u32,
    animation_id: i32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

fn set_window_composition_attribute_fn() -> Option<SetWindowCompositionAttributeFn> {
    static FN: OnceLock<Option<SetWindowCompositionAttributeFn>> = OnceLock::new();
    *FN.get_or_init(|| {
        // SAFETY: `user32.dll` is always loaded in GUI processes; `GetProcAddress`
        // resolves `SetWindowCompositionAttribute` by exact ASCII export name and
        // its signature matches `SetWindowCompositionAttributeFn`.
        unsafe {
            let module = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc_addr = GetProcAddress(module, s!("SetWindowCompositionAttribute"))?;
            Some(core::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetWindowCompositionAttributeFn,
            >(proc_addr))
        }
    })
}

/// Returns `true` if Windows uses the light theme for the taskbar and shell.
///
/// Assumes the dark theme on read failure (the Windows 11 shell default).
#[must_use]
pub fn uses_light_theme() -> bool {
    personalize(w!("SystemUsesLightTheme")).is_some_and(|value| value != 0)
}

/// Returns `true` while Windows draws see-through surfaces: "Transparency
/// effects" is on, energy saver is off (it turns them off), and the host OS
/// supports `CreateHostBackdropBrush`. Otherwise the system backdrop brush
/// stops blurring and shows up black, so glass has to be drawn solid.
#[must_use]
pub fn transparency_enabled() -> bool {
    if !host_backdrop_supported() {
        return false;
    }
    // Missing means never changed, and the default is on.
    !energy_saver_on() && personalize(w!("EnableTransparency")) != Some(0)
}

fn host_backdrop_supported_for(build: Option<u32>, has_wca: bool, win10_failed: bool) -> bool {
    match build {
        None | Some(22000..) => true,
        Some(b) => b >= WIN10_HOST_BACKDROP_MIN_BUILD && has_wca && !win10_failed,
    }
}

/// Returns `true` when this Windows version can feed the desktop background into
/// `CreateHostBackdropBrush` (natively via DWM on Windows 11, or via
/// `SetWindowCompositionAttribute` on Windows 10 1903+), regardless of whether
/// an earlier boot-time attempt failed transiently.
#[must_use]
pub fn host_backdrop_capable() -> bool {
    host_backdrop_supported_for(
        windows_build_cached(),
        set_window_composition_attribute_fn().is_some(),
        false,
    )
}

/// Returns `true` when this Windows version supports host backdrops and Windows
/// currently allows transparency effects (transparency is on and energy saver
/// is off). Used to decide whether recovering a Dock surface should recreate
/// its composition window even if an early boot attempt failed transiently.
#[must_use]
pub fn wants_host_backdrop() -> bool {
    host_backdrop_capable()
        && !energy_saver_on()
        && personalize(w!("EnableTransparency")) != Some(0)
}

/// Returns `true` when this Windows version can feed the desktop background into
/// `CreateHostBackdropBrush` (natively via DWM on Windows 11, or via
/// `SetWindowCompositionAttribute` on Windows 10 1903+).
#[must_use]
pub fn host_backdrop_supported() -> bool {
    host_backdrop_supported_for(
        windows_build_cached(),
        set_window_composition_attribute_fn().is_some(),
        WIN10_BACKDROP_STATE.load(Ordering::Relaxed) == WIN10_BACKDROP_FAILED,
    )
}

/// Enables host backdrop sampling on a top-level composition `HWND`.
///
/// Windows 11 uses `DWMWA_USE_HOSTBACKDROPBRUSH`. Windows 10 (1903+) falls back
/// to `SetWindowCompositionAttribute(WCA_ACCENT_POLICY, ACCENT_ENABLE_HOSTBACKDROP)`
/// so `CreateHostBackdropBrush` samples and blurs the desktop instead of
/// rendering black. On Windows 10, call this once when creating the window
/// (before attaching `DesktopWindowTarget`), not repeatedly on live
/// composition surfaces; an initial failure marks Win10 host backdrop
/// unsupported so the caller falls back cleanly to solid materials.
pub fn enable_host_backdrop(hwnd: isize) -> bool {
    enable_host_backdrop_inner(hwnd, false)
}

/// Like [`enable_host_backdrop`], for a newly created recovery `HWND` (before
/// attaching `DesktopWindowTarget`). On Windows 10 (1903+), retries even if an
/// early-boot attempt failed before DWM was ready; a subsequent success promotes
/// the cached state back to supported.
pub fn enable_host_backdrop_for_recovery(hwnd: isize) -> bool {
    enable_host_backdrop_inner(hwnd, true)
}

/// Forces DWM on Windows 11 to drop any stale cached `DWMWA_USE_HOSTBACKDROPBRUSH`
/// state on an existing `HWND` by toggling the attribute off and back on.
/// Returns `false` on Windows 10, where live composition HWNDs must not be
/// re-attributed in place (recreate the composition `HWND` instead).
pub fn reset_host_backdrop(hwnd: isize) -> bool {
    if hwnd == 0 || !is_windows_11() {
        return false;
    }
    let hwnd = HWND(hwnd as *mut _);
    let disable = BOOL::from(false);
    let enable = BOOL::from(true);
    // SAFETY: The caller owns this live HWND and both BOOLs outlive the calls.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const disable).cast(),
            size_of::<BOOL>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const enable).cast(),
            size_of::<BOOL>() as u32,
        )
        .is_ok()
    }
}

fn enable_host_backdrop_inner(hwnd: isize, allow_retry: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    let hwnd = HWND(hwnd as *mut _);
    if is_windows_11() {
        let enable = BOOL::from(true);
        // SAFETY: The caller owns this live HWND and `enable` outlives the call.
        return unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const enable).cast(),
                size_of::<BOOL>() as u32,
            )
        }
        .is_ok();
    }
    let eligible = if allow_retry {
        host_backdrop_capable()
    } else {
        host_backdrop_supported()
    };
    if !eligible {
        return false;
    }
    let Some(func) = set_window_composition_attribute_fn() else {
        return false;
    };
    let mut accent = AccentPolicy {
        state: ACCENT_ENABLE_HOSTBACKDROP,
        flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        data: (&raw mut accent).cast(),
        size: size_of::<AccentPolicy>(),
    };
    // SAFETY: `hwnd` is a live window owned by the caller and `data` points to
    // `accent` for the duration of the synchronous call.
    let ok = unsafe { func(hwnd, &raw mut data) }.as_bool();
    let mut current = WIN10_BACKDROP_STATE.load(Ordering::Relaxed);
    loop {
        let next = next_win10_state(current, ok);
        if next == current {
            break;
        }
        match WIN10_BACKDROP_STATE.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
    ok
}

/// `true` while energy saver (battery saver on Windows 10) is on.
#[must_use]
pub fn energy_saver_on() -> bool {
    if let Some(on) = crate::power::notified_saver_state() {
        return on;
    }
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    const SAVER_ON: u8 = 1;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid structure the call fills in.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.SystemStatusFlag & SAVER_ON != 0
}

/// The input language of the window in front as two capital letters
/// ("ES", "EN"), or `None` with a single language installed: the Windows
/// taskbar only shows its language indicator when there is a choice.
/// Korean, Japanese and Chinese add the IME input mode ("KO:한", "JA:あ",
/// "JA:A"), even as the only language: their IME has a choice of its own,
/// and the same letters type differently in each mode.
#[must_use]
pub fn input_language() -> Option<String> {
    use windows::Win32::{
        Globalization::LCIDToLocaleName, UI::Input::KeyboardAndMouse::GetKeyboardLayoutList,
    };
    // Each thread has its own layout: the one that matters is in front.
    let context = crate::keyboard::Context::current()?;
    let glyph = context
        .ime_mode()
        .and_then(|mode| crate::keyboard::ime_glyph(context.layout, mode));
    // SAFETY: Read-only queries; `name` is a valid buffer for the locale name.
    unsafe {
        if glyph.is_none() && GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        let language = (context.layout as usize & 0xFFFF) as u32;
        let mut name = [0u16; 85];
        let len = usize::try_from(LCIDToLocaleName(language, Some(&mut name), 0)).ok()?;
        let tag = String::from_utf16_lossy(name.get(..len.checked_sub(1)?)?);
        let code = tag.split('-').next()?.to_uppercase();
        match glyph {
            Some(glyph) if code.is_empty() => Some(glyph.to_owned()),
            Some(glyph) => Some(format!("{code}:{glyph}")),
            None => (!code.is_empty()).then_some(code),
        }
    }
}

fn windows_build_cached() -> Option<u32> {
    static BUILD: OnceLock<Option<u32>> = OnceLock::new();
    *BUILD.get_or_init(windows_build)
}

/// `true` on Windows 11 (build 22000 or later), `false` on Windows 10.
/// Read once: the version does not change while the dock runs.
#[must_use]
pub fn is_windows_11() -> bool {
    static WINDOWS_11: OnceLock<bool> = OnceLock::new();
    *WINDOWS_11.get_or_init(|| windows_build_cached().is_none_or(|build| build >= 22000))
}

/// The system icon font: Segoe Fluent Icons on Windows 11, Segoe MDL2
/// Assets on Windows 10, which does not have it (issue #192). The symbols
/// Muelle draws share their code points in both.
#[must_use]
pub fn icon_font() -> PCWSTR {
    if is_windows_11() {
        w!("Segoe Fluent Icons")
    } else {
        w!("Segoe MDL2 Assets")
    }
}

/// The Windows build number, e.g. 26100. Windows reports "10.0" for both
/// Windows 10 and 11; only the build tells them apart.
fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; 16];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: `buffer` and `size` describe a valid buffer for the string.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).parse().ok()
}

/// A DWORD from the user's personalization settings.
/// The accent color chosen in Settings → Personalization → Colors, as
/// red, green and blue.
#[must_use]
pub fn accent_color() -> Option<[u8; 3]> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    // Stored as 0xAABBGGRR.
    let [r, g, b, _] = value.to_le_bytes();
    Some([r, g, b])
}

fn personalize(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

/// Monitor bounds, work area, and scale in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// Full-screen bounds.
    pub screen: RECT,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    /// 1.0 = 96 DPI (100%).
    pub scale: f32,
}

/// Primary monitor. `None` only if Windows cannot describe it.
#[must_use]
pub fn primary_monitor() -> Option<Monitor> {
    // SAFETY: The origin is on the primary monitor in virtual screen coordinates.
    monitor_info(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

/// The monitor containing a screen point, with no fallback for gaps or disconnected displays.
#[must_use]
pub fn monitor_at(point: POINT) -> Option<Monitor> {
    // SAFETY: Read-only monitor lookup.
    monitor_info(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) })
}

/// The display containing most of a window. Windows uses its restore rectangle
/// when minimized, rather than the off-screen minimized coordinates. No DPI query.
#[must_use]
pub fn window_screen(window: isize) -> Option<RECT> {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    };
    if window == 0
        || !unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(HWND(window as *mut _)))
        }
        .as_bool()
    {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Read-only lookup; Windows fills this initialized structure.
    unsafe {
        let monitor = MonitorFromWindow(HWND(window as *mut _), MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcMonitor)
    }
}

/// Each connected display with its scale, the primary first, in physical
/// pixels even when the calling process is not DPI aware.
#[must_use]
pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        SetThreadDpiAwarenessContext,
    };
    struct Restore(DPI_AWARENESS_CONTEXT);
    impl Drop for Restore {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                // SAFETY: Restores this thread's previous DPI context.
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }
    // SAFETY: Changes only this thread's DPI context, restored on return.
    let _restore = Restore(unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    });
    let primary = primary_monitor();
    let mut all: Vec<Monitor> = monitor_rects()
        .into_iter()
        .filter_map(|rect| {
            monitor_at(POINT {
                x: rect.left + (rect.right - rect.left) / 2,
                y: rect.top + (rect.bottom - rect.top) / 2,
            })
        })
        .collect();
    all.sort_by_key(|monitor| primary.is_none_or(|primary| primary.screen != monitor.screen));
    all
}

/// The Windows edition, release and full build for a bug report, e.g.
/// "Windows 11 26H2 (build 26300.7171)".
#[must_use]
pub fn windows_version() -> String {
    const KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let text = |name: PCWSTR| -> Option<String> {
        let mut buffer = [0u16; 64];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: `buffer` and `size` describe a valid buffer for the string.
        unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                KEY,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
