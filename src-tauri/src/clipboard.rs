use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Manager};
use zdd_core::ClipboardWatch;

use crate::Backend;

type Seen = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Default)]
pub struct Watch(Mutex<Option<system::Watcher>>);

pub fn follow(app: &AppHandle, wanted: ClipboardWatch) {
    let state = app.state::<Watch>();
    let mut current = state.0.lock().unwrap_or_else(PoisonError::into_inner);
    if wanted == ClipboardWatch::Off {
        current.take();
    } else if current.is_none() {
        let handle = app.clone();
        let seen: Seen = Arc::new(move |text| {
            let backend = handle.state::<Backend>();
            let result = backend.engine().and_then(|engine| engine.see_clipboard(&text));
            if let Err(error) = result {
                tracing::warn!(%error, "a copied link could not be used");
            }
        });
        *current = system::Watcher::start(app, seen);
    }
}

#[cfg(target_os = "linux")]
mod system {
    use tauri::AppHandle;

    use super::{Seen, desktop, wayland};

    pub enum Watcher {
        Wayland { _watch: wayland::Watcher },
        Desktop { _watch: desktop::Watcher },
    }

    impl Watcher {
        pub fn start(app: &AppHandle, seen: Seen) -> Option<Self> {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                match wayland::Watcher::start(std::sync::Arc::clone(&seen)) {
                    Ok(watch) => return Some(Self::Wayland { _watch: watch }),
                    Err(error) => tracing::info!(error, "copied links are only seen while the window is in front"),
                }
            }
            Some(Self::Desktop { _watch: desktop::Watcher::start(app, seen) })
        }
    }
}

#[cfg(target_os = "linux")]
mod desktop {
    use std::cell::RefCell;

    use gtk::gdk::{Atom, SELECTION_CLIPBOARD};
    use gtk::glib::SignalHandlerId;
    use gtk::prelude::*;
    use tauri::AppHandle;

    use super::Seen;

    const SECRET: &str = "x-kde-passwordManagerHint";

    thread_local! {
        static HANDLER: RefCell<Option<SignalHandlerId>> = const { RefCell::new(None) };
    }

    pub struct Watcher(AppHandle);

    impl Watcher {
        pub fn start(app: &AppHandle, seen: Seen) -> Self {
            let listen = move || {
                let clipboard = gtk::Clipboard::get(&SELECTION_CLIPBOARD);
                let handler = clipboard.connect_owner_change(move |clipboard, _| {
                    let seen = seen.clone();
                    clipboard.request_contents(&Atom::intern("TARGETS"), move |clipboard, answer| {
                        let secret = answer
                            .targets()
                            .is_some_and(|kinds| kinds.iter().any(|kind| kind.name().as_str() == SECRET));
                        if secret {
                            return;
                        }
                        let seen = seen.clone();
                        clipboard.request_text(move |_, text| {
                            if let Some(text) = text.map(ToOwned::to_owned) {
                                let seen = seen.clone();
                                std::thread::spawn(move || seen(text));
                            }
                        });
                    });
                });
                HANDLER.with_borrow_mut(|kept| *kept = Some(handler));
            };
            if let Err(error) = app.run_on_main_thread(listen) {
                tracing::warn!(%error, "the clipboard cannot be watched");
            }
            Self(app.clone())
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            let _ = self.0.run_on_main_thread(|| {
                if let Some(handler) = HANDLER.with_borrow_mut(Option::take) {
                    gtk::Clipboard::get(&SELECTION_CLIPBOARD).disconnect(handler);
                }
            });
        }
    }
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::collections::HashMap;
    use std::os::fd::{AsFd, OwnedFd};
    use std::time::{Duration, Instant};

    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use rustix::io::read;
    use rustix::pipe::{PipeFlags, pipe_with};
    use wayland_client::backend::ObjectId;
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child};
    use wayland_protocols::ext::data_control::v1::client::{
        ext_data_control_device_v1, ext_data_control_manager_v1::ExtDataControlManagerV1, ext_data_control_offer_v1,
    };
    use wayland_protocols_wlr::data_control::v1::client::{
        zwlr_data_control_device_v1, zwlr_data_control_manager_v1::ZwlrDataControlManagerV1, zwlr_data_control_offer_v1,
    };

    use super::Seen;

    const SECRET: &str = "x-kde-passwordManagerHint";
    const KINDS: [&str; 4] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING"];
    const MOST: usize = 256 * 1024;
    const PATIENCE: Duration = Duration::from_secs(2);

    #[derive(Clone)]
    enum Offer {
        Ext(ext_data_control_offer_v1::ExtDataControlOfferV1),
        Wlr(zwlr_data_control_offer_v1::ZwlrDataControlOfferV1),
    }

    impl Offer {
        fn receive(&self, kind: &str, into: &OwnedFd) {
            match self {
                Self::Ext(offer) => offer.receive(kind.to_owned(), into.as_fd()),
                Self::Wlr(offer) => offer.receive(kind.to_owned(), into.as_fd()),
            }
        }

        fn destroy(&self) {
            match self {
                Self::Ext(offer) => offer.destroy(),
                Self::Wlr(offer) => offer.destroy(),
            }
        }
    }

    #[derive(Default)]
    struct State {
        kinds: HashMap<ObjectId, Vec<String>>,
        fresh: Option<(Offer, Vec<String>)>,
        ended: bool,
    }

    impl State {
        fn selected(&mut self, offer: Option<(ObjectId, Offer)>) {
            let Some((id, offer)) = offer else { return };
            let kinds = self.kinds.remove(&id).unwrap_or_default();
            if let Some((before, _)) = self.fresh.replace((offer, kinds)) {
                before.destroy();
            }
        }

        fn unused(&mut self, offer: Option<(ObjectId, Offer)>) {
            if let Some((id, offer)) = offer {
                self.kinds.remove(&id);
                offer.destroy();
            }
        }
    }

    impl Dispatch<WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wayland_client::protocol::wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    delegate_noop!(State: ignore WlSeat);
    delegate_noop!(State: ignore ExtDataControlManagerV1);
    delegate_noop!(State: ignore ZwlrDataControlManagerV1);

    macro_rules! listen {
        ($device:ident, $device_type:ident, $offer:ident, $offer_type:ident, $wrap:ident) => {
            impl Dispatch<$offer::$offer_type, ()> for State {
                fn event(
                    state: &mut Self,
                    offer: &$offer::$offer_type,
                    event: $offer::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    if let $offer::Event::Offer { mime_type } = event {
                        state.kinds.entry(offer.id()).or_default().push(mime_type);
                    }
                }
            }

            impl Dispatch<$device::$device_type, ()> for State {
                fn event(
                    state: &mut Self,
                    _: &$device::$device_type,
                    event: $device::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    let wrapped = |offer: Option<$offer::$offer_type>| {
                        offer.map(|offer| (offer.id(), Offer::$wrap(offer)))
                    };
                    match event {
                        $device::Event::Selection { id } => state.selected(wrapped(id)),
                        $device::Event::PrimarySelection { id } => state.unused(wrapped(id)),
                        $device::Event::Finished => state.ended = true,
                        _ => {}
                    }
                }

                event_created_child!(State, $device::$device_type, [
                    $device::EVT_DATA_OFFER_OPCODE => ($offer::$offer_type, ())
                ]);
            }
        };
    }

    listen!(ext_data_control_device_v1, ExtDataControlDeviceV1, ext_data_control_offer_v1, ExtDataControlOfferV1, Ext);
    listen!(
        zwlr_data_control_device_v1,
        ZwlrDataControlDeviceV1,
        zwlr_data_control_offer_v1,
        ZwlrDataControlOfferV1,
        Wlr
    );

    pub struct Watcher {
        _stop: OwnedFd,
    }

    impl Watcher {
        pub fn start(seen: Seen) -> Result<Self, String> {
            let words = |error: &dyn std::fmt::Display| error.to_string();
            let connection = Connection::connect_to_env().map_err(|error| words(&error))?;
            let (globals, queue) = registry_queue_init::<State>(&connection).map_err(|error| words(&error))?;
            let handle = queue.handle();
            let seat: WlSeat = globals.bind(&handle, 1..=1, ()).map_err(|error| words(&error))?;
            let modern: Result<ExtDataControlManagerV1, _> = globals.bind(&handle, 1..=1, ());
            if let Ok(manager) = modern {
                manager.get_data_device(&seat, &handle, ());
            } else {
                let older: ZwlrDataControlManagerV1 =
                    globals.bind(&handle, 1..=2, ()).map_err(|error| words(&error))?;
                older.get_data_device(&seat, &handle, ());
            }
            let (heard, stop) = pipe_with(PipeFlags::CLOEXEC).map_err(|error| words(&error))?;
            std::thread::Builder::new()
                .name("clipboard".into())
                .spawn(move || {
                    if let Err(error) = work(&connection, queue, &heard, &seen) {
                        tracing::warn!(error, "the clipboard is no longer watched");
                    }
                })
                .map_err(|error| words(&error))?;
            Ok(Self { _stop: stop })
        }
    }

    fn work(connection: &Connection, mut queue: EventQueue<State>, stop: &OwnedFd, seen: &Seen) -> Result<(), String> {
        let mut state = State::default();
        queue.roundtrip(&mut state).map_err(|error| error.to_string())?;
        if let Some((offer, _)) = state.fresh.take() {
            offer.destroy();
        }
        while !state.ended {
            queue.dispatch_pending(&mut state).map_err(|error| error.to_string())?;
            if let Some((offer, kinds)) = state.fresh.take() {
                let secret = kinds.iter().any(|kind| kind == SECRET);
                let kind = KINDS.iter().find(|known| kinds.iter().any(|kind| kind == *known));
                if let Some(kind) = kind.filter(|_| !secret)
                    && let Some(text) = fetch(connection, &offer, kind)
                {
                    seen(text);
                }
                offer.destroy();
                continue;
            }
            connection.flush().map_err(|error| error.to_string())?;
            let Some(guard) = queue.prepare_read() else { continue };
            let ready = {
                let socket = guard.connection_fd();
                let mut both = [
                    PollFd::new(&socket, PollFlags::IN | PollFlags::ERR | PollFlags::HUP),
                    PollFd::new(stop, PollFlags::IN | PollFlags::ERR | PollFlags::HUP),
                ];
                match poll(&mut both, None) {
                    Ok(_) => {}
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(error) => return Err(error.to_string()),
                }
                if !both[1].revents().is_empty() {
                    return Ok(());
                }
                !both[0].revents().is_empty()
            };
            if ready {
                guard.read().map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    fn fetch(connection: &Connection, offer: &Offer, kind: &str) -> Option<String> {
        let (from, into) = pipe_with(PipeFlags::CLOEXEC).ok()?;
        offer.receive(kind, &into);
        drop(into);
        connection.flush().ok()?;
        let started = Instant::now();
        let mut text = Vec::new();
        let mut buffer = [0u8; 8192];
        while text.len() < MOST {
            let left = PATIENCE.checked_sub(started.elapsed())?;
            let wait = Timespec {
                tv_sec: i64::try_from(left.as_secs()).unwrap_or(0),
                tv_nsec: i64::from(left.subsec_nanos()),
            };
            let mut one = [PollFd::new(&from, PollFlags::IN | PollFlags::HUP)];
            if poll(&mut one, Some(&wait)).ok()? == 0 {
                return None;
            }
            match read(&from, &mut buffer).ok()? {
                0 => return String::from_utf8(text).ok(),
                amount => text.extend_from_slice(&buffer[..amount]),
            }
        }
        None
    }
}

#[cfg(windows)]
mod system {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use tauri::AppHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::core::w;

    use super::Seen;

    const TEXT: u32 = 13;
    const MOST: usize = 256 * 1024;
    const LOOK_EVERY: Duration = Duration::from_millis(500);

    pub struct Watcher(Arc<AtomicBool>);

    impl Watcher {
        pub fn start(_: &AppHandle, seen: Seen) -> Option<Self> {
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = Arc::clone(&stop);
            let started = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
                let mut last = unsafe { GetClipboardSequenceNumber() };
                while !stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(LOOK_EVERY);
                    let now = unsafe { GetClipboardSequenceNumber() };
                    if now != last {
                        last = now;
                        if let Some(text) = copied() {
                            seen(text);
                        }
                    }
                }
            });
            started.ok().map(|_| Self(stop))
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    struct Opened;

    impl Drop for Opened {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }

    fn copied() -> Option<String> {
        let secret = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")]
            .into_iter()
            .any(|name| unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) } != 0);
        if secret || unsafe { IsClipboardFormatAvailable(TEXT) } == 0 {
            return None;
        }
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return None;
        }
        let _opened = Opened;
        let data: HANDLE = unsafe { GetClipboardData(TEXT) };
        if data.is_null() {
            return None;
        }
        let start = unsafe { GlobalLock(data) }.cast::<u16>();
        if start.is_null() {
            return None;
        }
        let units = unsafe { GlobalSize(data) } / 2;
        let text = (units <= MOST).then(|| {
            let all = unsafe { std::slice::from_raw_parts(start, units) };
            let end = all.iter().position(|unit| *unit == 0).unwrap_or(units);
            String::from_utf16_lossy(&all[..end])
        });
        unsafe { GlobalUnlock(data) };
        text
    }
}
