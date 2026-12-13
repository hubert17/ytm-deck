use tauri::WebviewWindow;

#[cfg(any(not(target_os = "macos"), test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticalWindowState {
    pub y: i32,
    pub inner_height: u32,
}

#[cfg(any(not(target_os = "macos"), test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticalToggleResult {
    pub next_y: i32,
    pub next_inner_height: u32,
    pub saved_restore: Option<VerticalWindowState>,
}

#[cfg(any(not(target_os = "macos"), test))]
const VERTICAL_MATCH_TOLERANCE_PX: i32 = 8;

/// Compute the next vertical position/height for a vertical-only maximize toggle,
/// keeping the window's horizontal X coordinate and width unchanged.
#[cfg(any(not(target_os = "macos"), test))]
pub fn compute_vertical_maximize_toggle(
    outer_y: i32,
    outer_height: u32,
    inner_height: u32,
    work_area_y: i32,
    work_area_height: u32,
    saved_restore: Option<VerticalWindowState>,
) -> VerticalToggleResult {
    let chrome_height = outer_height.saturating_sub(inner_height);
    let max_inner_height = work_area_height.saturating_sub(chrome_height).max(1);

    let at_top = (outer_y - work_area_y).abs() <= VERTICAL_MATCH_TOLERANCE_PX;
    let at_full_height =
        (outer_height as i64 - work_area_height as i64).abs() <= i64::from(VERTICAL_MATCH_TOLERANCE_PX);

    if at_top && at_full_height {
        if let Some(prev) = saved_restore {
            return VerticalToggleResult {
                next_y: prev.y,
                next_inner_height: prev.inner_height.max(1),
                saved_restore: None,
            };
        }
    }

    VerticalToggleResult {
        next_y: work_area_y,
        next_inner_height: max_inner_height,
        saved_restore: Some(VerticalWindowState {
            y: outer_y,
            inner_height,
        }),
    }
}

pub(crate) fn setup_main_window(window: &WebviewWindow) {
    platform::setup(window);
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{compute_vertical_maximize_toggle, VerticalWindowState};
    use std::sync::{Arc, Mutex};
    use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        HTCAPTION, WM_NCDESTROY, WM_NCLBUTTONDBLCLK,
    };

    const SUBCLASS_ID: usize = 0x5954_4D44;

    struct SubclassContext {
        app: AppHandle,
        restore_state: Arc<Mutex<Option<VerticalWindowState>>>,
    }

    fn apply_vertical_maximize(win: &WebviewWindow, restore_state: &Mutex<Option<VerticalWindowState>>) {
        if win.is_maximized().unwrap_or(false) {
            let _ = win.unmaximize();
        }
        let Some(monitor) = win
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| win.primary_monitor().ok().flatten())
        else {
            return;
        };
        let work_area = monitor.work_area();
        let Ok(outer_pos) = win.outer_position() else {
            return;
        };
        let Ok(outer_size) = win.outer_size() else {
            return;
        };
        let Ok(inner_size) = win.inner_size() else {
            return;
        };

        let saved = *restore_state.lock().unwrap_or_else(|e| e.into_inner());
        let res = compute_vertical_maximize_toggle(
            outer_pos.y,
            outer_size.height,
            inner_size.height,
            work_area.position.y,
            work_area.size.height,
            saved,
        );
        *restore_state.lock().unwrap_or_else(|e| e.into_inner()) = res.saved_restore;

        let _ = win.set_position(PhysicalPosition::new(outer_pos.x, res.next_y));
        let _ = win.set_size(PhysicalSize::new(inner_size.width, res.next_inner_height));
    }

    fn toggle_vertical_maximize(app: &AppHandle, restore_state: &Mutex<Option<VerticalWindowState>>) {
        let Some(win) = app.get_webview_window("main") else {
            return;
        };
        apply_vertical_maximize(&win, restore_state);
    }

    unsafe extern "system" fn titlebar_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        subclass_id: usize,
        ref_data: usize,
    ) -> LRESULT {
        if msg == WM_NCLBUTTONDBLCLK && wparam.0 as u32 == HTCAPTION && ref_data != 0 {
            let ctx = &*(ref_data as *const SubclassContext);
            let app = ctx.app.clone();
            let restore_state = ctx.restore_state.clone();
            let app_for_closure = app.clone();
            let _ = app.run_on_main_thread(move || {
                toggle_vertical_maximize(&app_for_closure, &restore_state);
            });
            return LRESULT(0);
        }

        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(titlebar_subclass_proc), subclass_id);
            if ref_data != 0 {
                drop(Box::from_raw(ref_data as *mut SubclassContext));
            }
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }

        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn setup(window: &WebviewWindow) {
        let restore_state = Arc::new(Mutex::new(None));
        apply_vertical_maximize(window, &restore_state);

        let Ok(hwnd) = window.hwnd() else {
            return;
        };
        let ctx = Box::new(SubclassContext {
            app: window.app_handle().clone(),
            restore_state,
        });
        let raw = Box::into_raw(ctx);
        let ok = unsafe {
            SetWindowSubclass(hwnd, Some(titlebar_subclass_proc), SUBCLASS_ID, raw as usize)
        };
        if !ok.as_bool() {
            unsafe {
                drop(Box::from_raw(raw));
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::ffi::c_char;
    use std::sync::Once;
    use tauri::WebviewWindow;

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn object_getClass(obj: *const AnyObject) -> *const AnyClass;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn class_addMethod(
            cls: *mut AnyClass,
            name: Sel,
            imp: Imp,
            types: *const c_char,
        ) -> Bool;
    }

    pub(super) fn vertical_maximize_rect(current: NSRect, visible: NSRect) -> NSRect {
        NSRect::new(
            NSPoint::new(current.origin.x, visible.origin.y),
            NSSize::new(current.size.width, visible.size.height),
        )
    }

    unsafe extern "C" fn window_will_use_standard_frame(
        _this: *mut AnyObject,
        _cmd: Sel,
        window: *mut AnyObject,
        new_frame: NSRect,
    ) -> NSRect {
        let current: NSRect = msg_send![window, frame];
        vertical_maximize_rect(current, new_frame)
    }

    static INSTALL_ONCE: Once = Once::new();

    pub(super) fn setup(window: &WebviewWindow) {
        let Ok(ns_win_ptr) = window.ns_window() else {
            return;
        };
        if ns_win_ptr.is_null() {
            return;
        }
        INSTALL_ONCE.call_once(|| unsafe {
            let ns_win = ns_win_ptr as *const AnyObject;
            let delegate: *const AnyObject = msg_send![ns_win, delegate];
            if delegate.is_null() {
                return;
            }
            let delegate_cls = object_getClass(delegate) as *mut AnyClass;
            if delegate_cls.is_null() {
                return;
            }
            let sel = sel_registerName(b"windowWillUseStandardFrame:defaultFrame:\0".as_ptr() as *const c_char);
            let types = b"{CGRect={CGPoint=dd}{CGSize=dd}}@:@{CGRect={CGPoint=dd}{CGSize=dd}}\0"
                .as_ptr() as *const c_char;
            let imp: Imp = std::mem::transmute(
                window_will_use_standard_frame
                    as unsafe extern "C" fn(*mut AnyObject, Sel, *mut AnyObject, NSRect) -> NSRect,
            );
            let _ = class_addMethod(delegate_cls, sel, imp, types);
        });

        unsafe {
            let ns_win = ns_win_ptr as *mut AnyObject;
            let mut screen: *const AnyObject = msg_send![ns_win, screen];
            if screen.is_null() {
                if let Some(ns_screen_cls) = AnyClass::get(c"NSScreen") {
                    screen = msg_send![ns_screen_cls, mainScreen];
                }
            }
            if !screen.is_null() {
                let visible: NSRect = msg_send![screen, visibleFrame];
                if visible.size.height > 0.0 {
                    let current: NSRect = msg_send![ns_win, frame];
                    let target = vertical_maximize_rect(current, visible);
                    let _: () = msg_send![ns_win, setFrame: target, display: Bool::YES];
                }
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::compute_vertical_maximize_toggle;
    use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

    pub(super) fn setup(window: &WebviewWindow) {
        let Some(monitor) = window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| window.primary_monitor().ok().flatten())
        else {
            return;
        };
        let work_area = monitor.work_area();
        let Ok(outer_pos) = window.outer_position() else {
            return;
        };
        let Ok(outer_size) = window.outer_size() else {
            return;
        };
        let Ok(inner_size) = window.inner_size() else {
            return;
        };

        let res = compute_vertical_maximize_toggle(
            outer_pos.y,
            outer_size.height,
            inner_size.height,
            work_area.position.y,
            work_area.size.height,
            None,
        );
        let _ = window.set_position(PhysicalPosition::new(outer_pos.x, res.next_y));
        let _ = window.set_size(PhysicalSize::new(inner_size.width, res.next_inner_height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_maximize_expands_height_and_restores_on_second_toggle() {
        let first = compute_vertical_maximize_toggle(120, 740, 700, 0, 1040, None);
        assert_eq!(first.next_y, 0);
        assert_eq!(first.next_inner_height, 1000);
        assert_eq!(
            first.saved_restore,
            Some(VerticalWindowState {
                y: 120,
                inner_height: 700,
            })
        );

        let second = compute_vertical_maximize_toggle(
            first.next_y,
            1040,
            first.next_inner_height,
            0,
            1040,
            first.saved_restore,
        );
        assert_eq!(second.next_y, 120);
        assert_eq!(second.next_inner_height, 700);
        assert_eq!(second.saved_restore, None);
    }

    #[test]
    fn vertical_maximize_re_maximizes_if_user_moved_or_resized_window() {
        let prev = Some(VerticalWindowState {
            y: 120,
            inner_height: 700,
        });
        let next = compute_vertical_maximize_toggle(200, 820, 780, 0, 1040, prev);
        assert_eq!(next.next_y, 0);
        assert_eq!(next.next_inner_height, 1000);
        assert_eq!(
            next.saved_restore,
            Some(VerticalWindowState {
                y: 200,
                inner_height: 780,
            })
        );
    }

    #[test]
    fn initial_load_maximizes_height_respecting_nonzero_work_area_offset() {
        let on_load = compute_vertical_maximize_toggle(120, 880, 840, 48, 1032, None);
        assert_eq!(on_load.next_y, 48);
        assert_eq!(on_load.next_inner_height, 992);
        assert_eq!(
            on_load.saved_restore,
            Some(VerticalWindowState {
                y: 120,
                inner_height: 840,
            })
        );

        let already_full_without_restore =
            compute_vertical_maximize_toggle(48, 1032, 992, 48, 1032, None);
        assert_eq!(already_full_without_restore.next_y, 48);
        assert_eq!(already_full_without_restore.next_inner_height, 992);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_vertical_maximize_rect_preserves_x_and_width() {
        use objc2_foundation::{NSPoint, NSRect, NSSize};

        let current = NSRect::new(NSPoint::new(160.0, 120.0), NSSize::new(1280.0, 840.0));
        let visible = NSRect::new(NSPoint::new(0.0, 70.0), NSSize::new(1728.0, 1010.0));
        let target = super::platform::vertical_maximize_rect(current, visible);

        assert_eq!(target.origin.x, 160.0);
        assert_eq!(target.origin.y, 70.0);
        assert_eq!(target.size.width, 1280.0);
        assert_eq!(target.size.height, 1010.0);
    }
}
