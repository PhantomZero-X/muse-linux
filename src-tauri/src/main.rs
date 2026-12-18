//! Muse for Linux (unofficial).
//!
//! Meta ships Muse desktop apps for macOS and Windows, but not Linux,
//! and there is no public API for the personal-agent chat. This is a
//! thin native shell: a Rust/Tauri window using the system WebKitGTK
//! renderer, loading https://muse.ai. It is not made by Meta, has
//! no device pairing, and cannot receive push notifications while
//! closed. Closing the window hides it to the tray; Quit actually quits.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod nav;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{DownloadEvent, NewWindowResponse, PermissionKind, PermissionResponse};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::DialogExt as _;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt as _, Modifiers, Shortcut, ShortcutState};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HOME_URL: &str = "https://muse.ai";
/// A current Chrome-on-Linux UA. WebKitGTK's default UA gets treated as
/// an unknown/ancient browser by some sign-in pages; this avoids that
/// without pretending to be a different platform.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static POPUP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct ZoomState(Mutex<f64>);

fn print_help() {
    println!(
        "muse-linux {VERSION} — unofficial Muse desktop shell for Linux\n\
         \n\
         Usage: muse-linux [OPTIONS]\n\
         \n\
         Options:\n\
         \x20 --hidden    Start hidden in the system tray\n\
         \x20 -h, --help  Print this help and exit\n\
         \x20 -V, --version  Print version and exit\n\
         \n\
         In-app: Ctrl+Alt+Space toggles the window from anywhere (X11;\n\
         Wayland compositors may block global shortcuts). Closing the\n\
         window hides it to the tray; use Quit to actually exit.\n\
         \n\
         Not made by Meta. No device pairing, no push notifications\n\
         while closed. Your login is stored locally by WebKitGTK under\n\
         ~/.local/share/ai.muse.linux.unofficial/"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut start_hidden = false;
    for arg in &args {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "-V" | "--version" => {
                println!("muse-linux {VERSION}");
                return;
            }
            "--hidden" => start_hidden = true,
            other => {
                eprintln!("muse-linux: unknown argument '{other}' (try --help)");
                std::process::exit(2);
            }
        }
    }

    tauri::Builder::default()
        // Second launch focuses the running window instead of spawning
        // a duplicate. A second `--hidden` launch (e.g. autostart
        // racing a manual start) leaves the window as it is.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--hidden") {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::new()
            .with_state_flags(
                tauri_plugin_window_state::StateFlags::SIZE
                    | tauri_plugin_window_state::StateFlags::POSITION
                    | tauri_plugin_window_state::StateFlags::MAXIMIZED
                    | tauri_plugin_window_state::StateFlags::FULLSCREEN,
            )
            .build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let toggle = Shortcut::new(
                        Some(Modifiers::CONTROL | Modifiers::ALT),
                        Code::Space,
                    );
                    if event.state == ShortcutState::Pressed && shortcut == &toggle {
                        toggle_main(app);
                    }
                })
                .build(),
        )
        .manage(ZoomState(Mutex::new(1.0)))
        .on_menu_event(|app, event| handle_menu_event(app, event.id().as_ref()))
        .setup(move |app| {
            let handle = app.handle().clone();

            // Ctrl+Alt+Space, mirroring the official Windows app's
            // quick-chat shortcut. Best-effort: another app may own it,
            // and Wayland compositors often refuse global grabs.
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
            if let Err(e) = app.global_shortcut().register(shortcut) {
                eprintln!("muse-linux: could not register Ctrl+Alt+Space: {e}");
            }

            build_main_window(&handle, start_hidden)?;
            build_tray(&handle)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running muse-linux");
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false) {
            let _ = window.hide();
        } else {
            show_main(app);
        }
    }
}

fn open_external(url: &url::Url) {
    if let Err(e) = tauri_plugin_opener::open_url(url.as_str(), None::<&str>) {
        eprintln!("muse-linux: failed to open {url} in browser: {e}");
    }
}

/// Download destination: ~/Downloads, de-duplicated with " (n)".
fn download_destination(url: &url::Url, suggested: &std::path::Path) -> PathBuf {
    let dir = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);

    let file_name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .or_else(|| {
            url.path_segments()
                .and_then(|mut s| s.next_back())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "download".to_string());
    // Never let a server-suggested name escape ~/Downloads.
    let file_name = file_name.replace(['/', '\\'], "_");

    let mut candidate = dir.join(&file_name);
    if candidate.exists() {
        let stem = candidate
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".to_string());
        let ext = candidate
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        for n in 1.. {
            candidate = dir.join(format!("{stem} ({n}){ext}"));
            if !candidate.exists() {
                break;
            }
        }
    }
    candidate
}

fn on_download(_webview: tauri::Webview, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            *destination = download_destination(&url, destination);
            eprintln!("muse-linux: downloading {url} -> {}", destination.display());
        }
        DownloadEvent::Finished { url, path, success } => {
            eprintln!("muse-linux: download {url} -> {path:?} success={success}");
        }
        _ => {}
    }
    true
}

/// Shared builder settings for the main window and auth popups.
fn decorate<'a>(
    builder: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
    app: &AppHandle,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let app_for_new_window = app.clone();
    builder
        .user_agent(USER_AGENT)
        .enable_clipboard_access()
        .on_navigation(|url| {
            if nav::is_allowed_in_app(url) {
                true
            } else {
                // Arbitrary external links open in the real browser.
                open_external(url);
                false
            }
        })
        .on_new_window(move |url, features| {
            if !nav::is_allowed_in_app(&url) {
                open_external(&url);
                return NewWindowResponse::Deny;
            }
            // Sign-in popups (window.open) get a real child window so
            // the opener/postMessage handshake keeps working. Building
            // it on about:blank lets the webview drive it to `url`.
            let n = POPUP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let label = format!("popup-{n}");
            let builder = WebviewWindowBuilder::new(
                &app_for_new_window,
                label,
                WebviewUrl::External("about:blank".parse().unwrap()),
            )
            .title("Muse")
            .inner_size(560.0, 760.0)
            .min_inner_size(360.0, 480.0)
            .window_features(features);
            let builder = decorate(builder, &app_for_new_window);
            match builder.build() {
                Ok(window) => NewWindowResponse::Create { window },
                Err(e) => {
                    eprintln!("muse-linux: failed to create popup window: {e}");
                    NewWindowResponse::Deny
                }
            }
        })
        .on_download(on_download)
        .on_permission_request(|_webview, kind| match kind {
            // Web notifications while the app is running, plus mic/camera
            // for voice features. Everything else gets the webview default.
            PermissionKind::Notifications
            | PermissionKind::Microphone
            | PermissionKind::Camera => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
}

fn build_main_window(app: &AppHandle, start_hidden: bool) -> tauri::Result<WebviewWindow> {
    let menu = build_app_menu(app)?;
    let builder = WebviewWindowBuilder::new(
        app,
        "main",
        WebviewUrl::External(HOME_URL.parse().unwrap()),
    )
    .title("Muse")
    .inner_size(1280.0, 860.0)
    .min_inner_size(720.0, 520.0)
    .center()
    .visible(!start_hidden)
    .menu(menu);
    let window = decorate(builder, app).build()?;
    // Close button hides to the tray instead of quitting (verified
    // under Xvfb/openbox with a real click on the X button; note
    // `xdotool windowclose` kills the client instead of sending a
    // polite WM_DELETE, so don't test it that way).
    let window_clone = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window_clone.hide();
        }
    });
    Ok(window)
}

fn build_app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let reload = MenuItem::with_id(app, "reload", "Reload", true, Some("CmdOrCtrl+R"))?;
    let hide = MenuItem::with_id(app, "hide", "Hide to Tray", true, Some("CmdOrCtrl+W"))?;
    let quit = MenuItem::with_id(app, "quit", "Quit Muse", true, Some("CmdOrCtrl+Q"))?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&reload)
        .separator()
        .item(&hide)
        .item(&quit)
        .build()?;

    let zoom_in = MenuItem::with_id(app, "zoom-in", "Zoom In", true, Some("CmdOrCtrl+="))?;
    let zoom_out = MenuItem::with_id(app, "zoom-out", "Zoom Out", true, Some("CmdOrCtrl+-"))?;
    let zoom_reset = MenuItem::with_id(app, "zoom-reset", "Reset Zoom", true, Some("CmdOrCtrl+0"))?;
    let fullscreen = MenuItem::with_id(app, "fullscreen", "Fullscreen", true, Some("F11"))?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&zoom_in)
        .item(&zoom_out)
        .item(&zoom_reset)
        .separator()
        .item(&fullscreen)
        .build()?;

    let about = MenuItem::with_id(app, "about", "About Muse for Linux", true, None::<&str>)?;
    let open_browser = MenuItem::with_id(
        app,
        "open-browser",
        "Open muse.ai in Browser",
        true,
        None::<&str>,
    )?;
    let help = SubmenuBuilder::new(app, "Help")
        .item(&about)
        .item(&open_browser)
        .build()?;

    Menu::with_items(app, &[&file, &view, &help])
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "tray-toggle", "Open / Hide Muse", true, None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "Reload", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Launch at Login",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    let about = MenuItem::with_id(app, "about", "About", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle,
            &reload,
            &separator,
            &autostart,
            &about,
            &separator2,
            &quit,
        ],
    )?;

    let autostart_item = autostart.clone();
    let mut tray = TrayIconBuilder::with_id("main-tray")
        .tooltip("Muse (unofficial) — Ctrl+Alt+Space to toggle")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| {
            if event.id().as_ref() == "autostart" {
                let manager = app.autolaunch();
                let now_enabled = if manager.is_enabled().unwrap_or(false) {
                    let _ = manager.disable();
                    false
                } else {
                    let _ = manager.enable();
                    manager.is_enabled().unwrap_or(false)
                };
                let _ = autostart_item.set_checked(now_enabled);
            } else {
                handle_menu_event(app, event.id().as_ref());
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn set_zoom(app: &AppHandle, factor: f64) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_zoom(factor);
    }
}

fn handle_menu_event(app: &AppHandle, id: &str) {
    match id {
        "tray-toggle" => toggle_main(app),
        "hide" => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
        "reload" => {
            show_main(app);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.eval("window.location.reload()");
            }
        }
        "zoom-in" | "zoom-out" | "zoom-reset" => {
            let state = app.state::<ZoomState>();
            let mut zoom = state.0.lock().unwrap();
            *zoom = match id {
                "zoom-in" => (*zoom * 1.1).min(3.0),
                "zoom-out" => (*zoom / 1.1).max(0.4),
                _ => 1.0,
            };
            set_zoom(app, *zoom);
        }
        "fullscreen" => {
            if let Some(window) = app.get_webview_window("main") {
                let is_full = window.is_fullscreen().unwrap_or(false);
                let _ = window.set_fullscreen(!is_full);
            }
        }
        "open-browser" => open_external(&HOME_URL.parse().unwrap()),
        "about" => {
            app.dialog()
                .message(format!(
                    "Muse for Linux {VERSION} (unofficial)\n\n\
                     A lightweight native shell (Rust + Tauri + WebKitGTK) \
                     around https://muse.ai, built because Meta ships \
                     Muse desktop apps for macOS and Windows but not Linux.\n\n\
                     Not made by, endorsed by, or affiliated with Meta. \
                     No device pairing and no push notifications while \
                     closed — those need Meta's own app.\n\n\
                     Ctrl+Alt+Space toggles the window. Closing hides to \
                     the tray; Quit actually exits."
                ))
                .title("About Muse for Linux")
                .show(|_| {});
        }
        "quit" => app.exit(0),
        _ => {}
    }
}
