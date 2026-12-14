use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::tunnel::TunnelStatus;
use crate::web_server::WebServerStatus;
use crate::{web_server, AppState};

const TRAY_ID: &str = "ytm-deck-tray";
const MENU_STATUS_ID: &str = "tray_status";
const MENU_SHOW_ID: &str = "tray_show";
const MENU_TOGGLE_SERVER_ID: &str = "tray_toggle_server";
const MENU_COPY_URL_ID: &str = "tray_copy_url";
const MENU_QUIT_ID: &str = "tray_quit";

pub(crate) fn show_main_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub(crate) fn hide_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

pub(crate) fn quit_app_cleanly(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.is_quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        state.downloader.force_kill_all_sync();
        if tokio::time::timeout(std::time::Duration::from_secs(3), state.tunnel.stop())
            .await
            .is_err()
        {
            state.tunnel.force_kill_sync();
        }
        web_server::shutdown_web_server_graceful(&app, std::time::Duration::from_secs(1)).await;
        app.exit(0);
    });
}

fn tunnel_suffix(status: TunnelStatus) -> &'static str {
    match status {
        TunnelStatus::Connected => " · Tunnel Live",
        TunnelStatus::Starting => " · Tunnel Connecting...",
        TunnelStatus::Downloading => " · Downloading cloudflared...",
        TunnelStatus::Error => " · Tunnel Error",
        TunnelStatus::Disabled | TunnelStatus::Stopped => "",
    }
}

fn build_tray_menu(app: &AppHandle, status: &WebServerStatus) -> Result<Menu<Wry>, tauri::Error> {
    let suffix = tunnel_suffix(status.tunnel.status);
    let status_label = if status.running {
        format!("Web Server: Running (:{}){}", status.port, suffix)
    } else if !suffix.is_empty() {
        format!("Web Server: Stopped{}", suffix)
    } else {
        "Web Server: Stopped".to_string()
    };

    let toggle_label = if status.running {
        "Stop Web Server"
    } else {
        "Start Web Server"
    };

    let has_copyable_url = status
        .effective_tunnel_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
        || status.lan_url.is_some()
        || status.local_url.is_some();

    let status_item = MenuItemBuilder::with_id(MENU_STATUS_ID, status_label)
        .enabled(false)
        .build(app)?;
    let show_item = MenuItemBuilder::with_id(MENU_SHOW_ID, "Show YTM-Deck").build(app)?;
    let toggle_item = MenuItemBuilder::with_id(MENU_TOGGLE_SERVER_ID, toggle_label).build(app)?;
    let copy_item = MenuItemBuilder::with_id(MENU_COPY_URL_ID, "Copy Server URL")
        .enabled(has_copyable_url)
        .build(app)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItemBuilder::with_id(MENU_QUIT_ID, "Quit YTM-Deck").build(app)?;

    MenuBuilder::new(app)
        .items(&[
            &status_item,
            &sep1,
            &show_item,
            &toggle_item,
            &copy_item,
            &sep2,
            &quit_item,
        ])
        .build()
}

pub(crate) fn refresh_tray_menu(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let state = app.state::<AppState>();
        let status = state.web_server_status();
        if let Ok(menu) = build_tray_menu(app, &status) {
            let _ = tray.set_menu(Some(menu));
        }
        let suffix = tunnel_suffix(status.tunnel.status);
        let tooltip = if status.running {
            format!("YTM-Deck — Web Server Running (:{}){}", status.port, suffix)
        } else if !suffix.is_empty() {
            format!("YTM-Deck{}", suffix)
        } else {
            "YTM-Deck".to_string()
        };
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}

fn copy_text_to_clipboard(text: &str) {
    if text.trim().is_empty() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(mut child) = Command::new("clip")
            .stdin(Stdio::piped())
            .creation_flags(0x0800_0000)
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
}

pub(crate) fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let app_handle = app.handle();
    let status = app_handle.state::<AppState>().web_server_status();
    let menu = build_tray_menu(app_handle, &status)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("YTM-Deck")
        .show_menu_on_left_click(true);

    #[cfg(target_os = "macos")]
    {
        if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png")) {
            builder = builder.icon_templated(icon);
        } else if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
    }

    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW_ID => {
                show_main_window(app);
            }
            MENU_TOGGLE_SERVER_ID => {
                let app_clone = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app_clone.state::<AppState>();
                    if state.web_host.is_running() {
                        let _ = web_server::stop_web_server(app_clone.clone()).await;
                    } else {
                        let config = state.web_host.last_config();
                        let _ = web_server::start_web_server(app_clone.clone(), config).await;
                    }
                    refresh_tray_menu(&app_clone);
                });
            }
            MENU_COPY_URL_ID => {
                let state = app.state::<AppState>();
                let status = state.web_server_status();
                let target = status
                    .effective_tunnel_url
                    .filter(|s| !s.trim().is_empty())
                    .or(status.lan_url)
                    .or(status.local_url)
                    .unwrap_or_default();
                if !target.trim().is_empty() {
                    tauri::async_runtime::spawn_blocking(move || copy_text_to_clipboard(&target));
                }
            }
            MENU_QUIT_ID => {
                quit_app_cleanly(app.clone());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            } else if let TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}
