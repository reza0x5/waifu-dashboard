//! Panel webview di dalam jendela egui: WebView2 di Windows, WebKitGTK (X11) di Linux.

use eframe::egui::Rect;
use raw_window_handle::HasWindowHandle;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{
    NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder,
};

pub struct Panel {
    view: WebView,
    _context: WebContext,
    bounds: (i32, i32, u32, u32),
    #[cfg(windows)]
    shown: bool,
}

impl Panel {
    pub fn new(parent: &impl HasWindowHandle, url: &str) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            gtk::gdk::set_allowed_backends("x11");
            gtk::init().map_err(|e| format!("GTK gagal dimulai: {e}"))?;
        }
        // Default WebView2 menulis profil di sebelah exe, yang bisa read-only.
        let mut context = WebContext::new(Some(crate::bridge::dir().join("webview")));
        let home = format!("{url}/");
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(&home)
            .with_background_color((234, 245, 255, 255))
            .with_bounds(bounds_rect((0, 0, 1, 1)))
            // Mikrofon diizinkan otomatis, jadi panel hanya boleh membuka halaman waifu.
            .with_navigation_handler(move |to| to.starts_with(&home))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_permission_handler(|kind| match kind {
                PermissionKind::Microphone => PermissionResponse::Allow,
                _ => PermissionResponse::Default,
            })
            .build_as_child(parent)
            .map_err(|e| {
                if cfg!(windows) {
                    format!("WebView2 gagal dibuat, pasang Microsoft Edge WebView2 Runtime: {e}")
                } else {
                    format!("Webview gagal dibuat: {e}")
                }
            })?;
        // WebKitGTK mematikan getUserMedia (mikrofon) secara bawaan.
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::{SettingsExt, WebViewExt};
            use wry::WebViewExtUnix;
            if let Some(settings) = view.webview().settings() {
                settings.set_enable_media_stream(true);
            }
        }
        Ok(Self {
            view,
            _context: context,
            bounds: (0, 0, 1, 1),
            #[cfg(windows)]
            shown: true,
        })
    }

    /// Hides the panel while the window is minimized. WebView2 does not notice that by itself
    /// and would keep drawing Ruka for nobody.
    #[cfg(windows)]
    pub fn set_shown(&mut self, shown: bool) {
        use wry::{MemoryUsageLevel, WebViewExtWindows};
        if shown == self.shown || self.view.set_visible(shown).is_err() {
            return;
        }
        self.shown = shown;
        // Only a hint, and old WebView2 versions do not have it.
        let _ = self.view.set_memory_usage_level(if shown {
            MemoryUsageLevel::Normal
        } else {
            MemoryUsageLevel::Low
        });
    }

    /// Menempatkan panel di `rect` (satuan egui); hanya memanggil Windows kalau berubah.
    pub fn set_rect(&mut self, rect: Rect, pixels_per_point: f32) {
        let px = |v: f32| (v * pixels_per_point).round();
        let bounds = (
            px(rect.min.x) as i32,
            px(rect.min.y) as i32,
            px(rect.width()).max(1.0) as u32,
            px(rect.height()).max(1.0) as u32,
        );
        if bounds != self.bounds && self.view.set_bounds(bounds_rect(bounds)).is_ok() {
            self.bounds = bounds;
        }
    }
}

/// Menjalankan antrean GTK; winit tidak melakukannya. Tidak perlu di Windows.
pub fn pump() {
    #[cfg(target_os = "linux")]
    if gtk::is_initialized() {
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
    }
}

fn bounds_rect((x, y, w, h): (i32, i32, u32, u32)) -> wry::Rect {
    wry::Rect {
        position: PhysicalPosition::new(x, y).into(),
        size: PhysicalSize::new(w, h).into(),
    }
}
