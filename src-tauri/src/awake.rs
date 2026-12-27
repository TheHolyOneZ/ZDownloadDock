use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

const LET_GO_AFTER: Duration = Duration::from_secs(20);

pub struct Awake(Sender<bool>);

impl Awake {
    pub fn start() -> Self {
        let (sender, wishes) = channel();
        let started = std::thread::Builder::new().name("awake".into()).spawn(move || work(&wishes));
        if let Err(error) = started {
            tracing::warn!(%error, "the computer may fall asleep during a download");
        }
        Self(sender)
    }

    pub fn wish(&self, awake: bool) {
        let _ = self.0.send(awake);
    }
}

fn work(wishes: &Receiver<bool>) {
    let mut held: Option<system::Hold> = None;
    let mut wanted = false;
    loop {
        let next = if held.is_some() && !wanted {
            wishes.recv_timeout(LET_GO_AFTER)
        } else {
            wishes.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(true) => {
                wanted = true;
                if held.is_none() {
                    held = system::Hold::take();
                }
            }
            Ok(false) => wanted = false,
            Err(RecvTimeoutError::Timeout) => held = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use zbus::{Connection, OwnedFd, block_on};

    const NAME: &str = "ZDownloadDock";
    const WHY: &str = "Downloading";
    const SUSPEND: u32 = 4;

    pub enum Hold {
        Desktop(Connection, u32),
        Gnome(Connection, u32),
        System(#[allow(dead_code)] OwnedFd),
    }

    impl Hold {
        pub fn take() -> Option<Self> {
            Self::session().or_else(Self::system)
        }

        fn session() -> Option<Self> {
            let bus = block_on(Connection::session()).ok()?;
            let desktop = block_on(bus.call_method(
                Some("org.freedesktop.PowerManagement"),
                "/org/freedesktop/PowerManagement/Inhibit",
                Some("org.freedesktop.PowerManagement.Inhibit"),
                "Inhibit",
                &(NAME, WHY),
            ));
            if let Ok(answer) = desktop
                && let Ok(cookie) = answer.body().deserialize::<u32>()
            {
                return Some(Self::Desktop(bus, cookie));
            }
            let gnome = block_on(bus.call_method(
                Some("org.gnome.SessionManager"),
                "/org/gnome/SessionManager",
                Some("org.gnome.SessionManager"),
                "Inhibit",
                &(NAME, 0u32, WHY, SUSPEND),
            ));
            let cookie = gnome.ok()?.body().deserialize::<u32>().ok()?;
            Some(Self::Gnome(bus, cookie))
        }

        fn system() -> Option<Self> {
            let bus = block_on(Connection::system()).ok()?;
            let answer = block_on(bus.call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                Some("org.freedesktop.login1.Manager"),
                "Inhibit",
                &("idle", NAME, WHY, "block"),
            ));
            answer.ok()?.body().deserialize::<OwnedFd>().ok().map(Self::System)
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            let _ = match self {
                Self::Desktop(bus, cookie) => block_on(bus.call_method(
                    Some("org.freedesktop.PowerManagement"),
                    "/org/freedesktop/PowerManagement/Inhibit",
                    Some("org.freedesktop.PowerManagement.Inhibit"),
                    "UnInhibit",
                    &*cookie,
                )),
                Self::Gnome(bus, cookie) => block_on(bus.call_method(
                    Some("org.gnome.SessionManager"),
                    "/org/gnome/SessionManager",
                    Some("org.gnome.SessionManager"),
                    "Uninhibit",
                    &*cookie,
                )),
                Self::System(_) => return,
            };
        }
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};

    pub struct Hold;

    impl Hold {
        pub fn take() -> Option<Self> {
            (unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } != 0).then_some(Self)
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }
}
