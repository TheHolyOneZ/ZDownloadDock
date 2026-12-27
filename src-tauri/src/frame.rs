use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};
use tauri_specta::Event;

const GROUND: Color = Color(22, 22, 22, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Page,
    System,
    Square,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, Event)]
pub struct ShapeChanged(pub Shape);

pub fn create(app: &App) -> Result<WebviewWindow, Box<dyn std::error::Error>> {
    let config = app.config().app.windows.first().ok_or("the window is missing from the configuration")?;
    let builder = WebviewWindowBuilder::from_config(app.handle(), config)?;
    let own_corners = system::page_draws_corners();
    let builder = if own_corners {
        builder.transparent(true).shadow(false)
    } else {
        builder.background_color(GROUND).shadow(true)
    };
    let window = builder.build()?;
    system::dress(&window)?;
    Ok(window)
}

pub use system::shape;

#[cfg(target_os = "linux")]
mod system {
    use gtk::gdk::WindowState;
    use gtk::glib::Propagation;
    use gtk::prelude::*;
    use tauri::WebviewWindow;
    use tauri_specta::Event;

    use super::{Shape, ShapeChanged};

    const NAME: &str = "zdownloaddock";
    const STYLE: &str = "
        #zdownloaddock { background: transparent; }
        #zdownloaddock decoration {
            margin: 12px;
            border: none;
            border-radius: 20px;
            background: transparent;
            box-shadow: 0 10px 28px rgba(0, 0, 0, 0.42), 0 2px 8px rgba(0, 0, 0, 0.30);
        }
        #zdownloaddock decoration:backdrop {
            box-shadow: 0 10px 28px rgba(0, 0, 0, 0.26), 0 2px 8px rgba(0, 0, 0, 0.20);
        }
        #zdownloaddock.maximized decoration,
        #zdownloaddock.fullscreen decoration {
            margin: 0;
            border-radius: 0;
            box-shadow: none;
        }
        #zdownloaddock.tiled decoration,
        #zdownloaddock.tiled-top decoration,
        #zdownloaddock.tiled-right decoration,
        #zdownloaddock.tiled-bottom decoration,
        #zdownloaddock.tiled-left decoration {
            border-radius: 0;
            box-shadow: 0 0 0 12px transparent;
        }
        #zdownloaddock.solid-csd decoration {
            margin: 0;
            padding: 4px;
            border-radius: 0;
            background: #2e2e2e;
            box-shadow: none;
        }
    ";

    pub fn page_draws_corners() -> bool {
        true
    }

    pub fn dress(window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
        let frame = window.gtk_window()?;
        frame.set_widget_name(NAME);
        if frame.titlebar().is_none() {
            frame.set_titlebar(Some(&gtk::EventBox::new()));
        }
        let style = gtk::CssProvider::new();
        style.load_from_data(STYLE.as_bytes())?;
        if let Some(screen) = GtkWindowExt::screen(&frame) {
            gtk::StyleContext::add_provider_for_screen(&screen, &style, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            let changed = window.clone();
            screen.connect_composited_changed(move |_| tell(&changed));
        }
        frame.set_decorated(true);
        let changed = window.clone();
        frame.connect_window_state_event(move |_, _| {
            tell(&changed);
            Propagation::Proceed
        });
        Ok(())
    }

    fn tell(window: &WebviewWindow) {
        if let Err(error) = ShapeChanged(shape(window)).emit(window) {
            tracing::warn!(%error, "the page was not told about the window's shape");
        }
    }

    pub fn shape(window: &WebviewWindow) -> Shape {
        let Ok(frame) = window.gtk_window() else { return Shape::Square };
        let composited = GtkWindowExt::screen(&frame).is_some_and(|screen| screen.is_composited());
        let state = frame.window().map(|inner| inner.state()).unwrap_or_else(WindowState::empty);
        let filling = WindowState::MAXIMIZED
            | WindowState::FULLSCREEN
            | WindowState::TILED
            | WindowState::TOP_TILED
            | WindowState::RIGHT_TILED
            | WindowState::BOTTOM_TILED
            | WindowState::LEFT_TILED;
        if composited && !state.intersects(filling) { Shape::Page } else { Shape::Square }
    }
}

#[cfg(windows)]
mod system {
    use tauri::{WebviewWindow, WindowEvent};
    use tauri_specta::Event;
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};

    use super::{Shape, ShapeChanged};

    const WINDOWS_11: u32 = 22_000;

    fn system_rounds_corners() -> bool {
        windows_version::OsVersion::current().build >= WINDOWS_11
    }

    pub fn page_draws_corners() -> bool {
        !system_rounds_corners()
    }

    pub fn dress(window: &WebviewWindow) -> Result<(), Box<dyn std::error::Error>> {
        if system_rounds_corners() {
            let wanted = DWMWCP_ROUND;
            let size = u32::try_from(size_of_val(&wanted))?;
            let handle = window.hwnd()?.0;
            let result = unsafe {
                DwmSetWindowAttribute(
                    handle.cast(),
                    DWMWA_WINDOW_CORNER_PREFERENCE.unsigned_abs(),
                    std::ptr::from_ref(&wanted).cast(),
                    size,
                )
            };
            if result != 0 {
                tracing::warn!(result, "Windows did not accept rounded corners");
            }
            return Ok(());
        }
        let changed = window.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Resized(_))
                && let Err(error) = ShapeChanged(shape(&changed)).emit(&changed)
            {
                tracing::warn!(%error, "the page was not told about the window's shape");
            }
        });
        Ok(())
    }

    pub fn shape(window: &WebviewWindow) -> Shape {
        if system_rounds_corners() {
            Shape::System
        } else if window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
            Shape::Square
        } else {
            Shape::Page
        }
    }
}
