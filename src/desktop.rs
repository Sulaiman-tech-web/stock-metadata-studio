//! Windows desktop shell: a native window (WebView2) hosting the local UI.
//! The HTTP server runs on a background Tokio runtime; closing the window exits the app.

use std::path::PathBuf;
use std::sync::mpsc;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, WindowBuilder},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, SW_SHOWNORMAL},
    },
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

const APP_TITLE: &str = "Stock Metadata Studio";
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn message_box(text: &str, error: bool) {
    let (t, c) = (wide(text), wide(APP_TITLE));
    let flags = MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) };
}

/// Open a URL in the user's default browser without flashing a console window.
pub fn open_external(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return; // never hand arbitrary schemes (file:, ms-*, …) to the shell
    }
    let (verb, target) = (wide("open"), wide(url));
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

/// One instance per user session: a second launch would start a second server/window.
fn already_running() -> bool {
    let name = wide("Local\\StockMetadataStudio.SingleInstance");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        // The handle is intentionally leaked: it must live as long as the process.
        !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    }
}

/// %LOCALAPPDATA%\StockMetadataStudio — writable even when installed under Program Files.
pub fn local_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("StockMetadataStudio")
}

pub fn run() {
    if already_running() {
        message_box("Stock Metadata Studio sudah berjalan.\nCek taskbar Anda.", false);
        return;
    }

    // Start the HTTP server on a background runtime and wait for the bound port.
    let (tx, rx) = mpsc::channel::<Result<u16, String>>();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                let _ = tx.send(Err(format!("Gagal menyiapkan runtime: {e}")));
                return;
            }
        };
        rt.block_on(async move {
            match crate::bind(crate::DESKTOP_PORT).await {
                Ok((listener, port)) => {
                    let _ = tx.send(Ok(port));
                    crate::serve(listener, port).await;
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        });
    });
    let port = match rx.recv() {
        Ok(Ok(port)) => port,
        Ok(Err(e)) => return message_box(&e, true),
        Err(_) => return message_box("Server lokal gagal dijalankan.", true),
    };
    let origin = format!("http://127.0.0.1:{port}");

    let event_loop = EventLoopBuilder::new().build();
    let icon = Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();
    let window = match WindowBuilder::new()
        .with_title(APP_TITLE)
        .with_inner_size(LogicalSize::new(1360.0, 900.0))
        .with_min_inner_size(LogicalSize::new(880.0, 620.0))
        .with_window_icon(icon)
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => return message_box(&format!("Gagal membuat jendela: {e}"), true),
    };

    // Own data folder: localStorage (saved results) survives updates and works from Program Files.
    let mut context = WebContext::new(Some(local_data_dir().join("WebView2")));
    let nav_origin = origin.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&origin)
        .with_background_color((244, 245, 247, 255))
        .with_devtools(cfg!(debug_assertions))
        // Links with target=_blank (API key pages, docs) open in the real browser.
        .with_new_window_req_handler(|url, _features| {
            open_external(&url);
            NewWindowResponse::Deny
        })
        // Keep the app window on our own origin; anything else goes to the browser.
        .with_navigation_handler(move |url| {
            let internal = url.starts_with(&nav_origin) || url.starts_with("about:") || url.starts_with("blob:") || url.starts_with("data:");
            if !internal {
                open_external(&url);
            }
            internal
        })
        // NOTE: no drag_drop_handler on purpose — setting one disables HTML5 file drops in WebView2.
        .build(&window);

    let _webview = match webview {
        Ok(wv) => wv,
        Err(e) => {
            // Most likely the Microsoft Edge WebView2 Runtime is missing: fall back to the browser.
            drop(window);
            open_external(&origin);
            message_box(
                &format!(
                    "Tampilan aplikasi tidak bisa dibuat ({e}).\n\n\
                     Kemungkinan \"Microsoft Edge WebView2 Runtime\" belum terpasang \
                     (unduh gratis dari situs Microsoft).\n\n\
                     Sementara itu aplikasi dibuka di browser: {origin}\n\
                     Klik OK untuk menutup aplikasi."
                ),
                true,
            );
            return;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    });
}
