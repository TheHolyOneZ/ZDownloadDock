use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use zdd_core::Moment;

#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> (i64, Moment) + Send + Sync>);

impl Clock {
    pub fn system() -> Self {
        Self(Arc::new(|| (unix_milliseconds(), local_moment())))
    }

    pub fn from_fn(read: impl Fn() -> (i64, Moment) + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    pub(crate) fn now(&self) -> i64 {
        (self.0)().0
    }

    pub(crate) fn moment(&self) -> Moment {
        (self.0)().1
    }
}

fn unix_milliseconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).ok().and_then(|age| i64::try_from(age.as_millis()).ok()).unwrap_or(0)
}

fn local_moment() -> Moment {
    let now = jiff::ZonedDateTime::now();
    let weekday = u8::try_from(now.weekday().to_monday_zero_offset()).unwrap_or(0);
    let minute = i32::from(now.hour()) * 60 + i32::from(now.minute());
    Moment { weekday, minute: u16::try_from(minute).unwrap_or(0) }
}
