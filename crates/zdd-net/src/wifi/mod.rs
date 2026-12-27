#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{join, leave, look};
#[cfg(windows)]
pub use windows::{join, leave, look};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub strength: u8,
    pub locked: bool,
    pub needs_account: bool,
    pub saved: bool,
    pub joined: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wifi {
    pub has_adapter: bool,
    pub is_on: bool,
    pub places: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WifiError {
    #[error("The network service of this system was not found.")]
    NoService,
    #[error("This computer has no Wi-Fi adapter.")]
    NoAdapter,
    #[error("This network is no longer in reach.")]
    OutOfReach,
    #[error("The password is not right.")]
    WrongPassword,
    #[error("The network did not answer in time.")]
    TooSlow,
    #[error("The system did not allow it.")]
    NotAllowed,
    #[error("The connection did not work: {0}")]
    Other(String),
}

pub type WifiResult<T> = Result<T, WifiError>;

fn tidy(mut places: Vec<Place>) -> Vec<Place> {
    places.retain(|place| !place.name.trim().is_empty());
    places.sort_by(|a, b| {
        (&a.name, !a.joined, std::cmp::Reverse(a.strength)).cmp(&(&b.name, !b.joined, std::cmp::Reverse(b.strength)))
    });
    places.dedup_by(|other, kept| {
        let same = other.name == kept.name;
        if same {
            kept.saved |= other.saved;
        }
        same
    });
    places.sort_by(|a, b| {
        (!a.joined, !a.saved, std::cmp::Reverse(a.strength), &a.name).cmp(&(
            !b.joined,
            !b.saved,
            std::cmp::Reverse(b.strength),
            &b.name,
        ))
    });
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, strength: u8, saved: bool, joined: bool) -> Place {
        Place { name: name.into(), strength, locked: true, needs_account: false, saved, joined }
    }

    #[test]
    fn one_line_for_each_network() {
        let all = vec![
            place("Cafe", 40, false, false),
            place("Home", 30, true, false),
            place("", 99, false, false),
            place("Cafe", 80, false, false),
            place("Home", 20, true, true),
            place("Loud", 95, false, false),
        ];
        let names: Vec<_> = tidy(all).into_iter().map(|place| (place.name, place.strength, place.joined)).collect();
        assert_eq!(names, [("Home".into(), 20, true), ("Loud".into(), 95, false), ("Cafe".into(), 80, false)]);
    }
}
