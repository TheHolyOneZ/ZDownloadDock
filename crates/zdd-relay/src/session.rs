use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;
use url::Url;
use zdd_http::{Dialer, Origin, RelayOpened, RelayWish, TransferError, Visit};

const TRIES: u32 = 6;

#[derive(Default)]
struct Shelf {
    low: u64,
    high: u64,
    keep: u64,
    blocks: VecDeque<(u64, Bytes)>,
    problem: Option<String>,
}

pub(crate) struct Session {
    pub(crate) total: u64,
    window: u64,
    shelf: Mutex<Shelf>,
    room: Notify,
    news: watch::Sender<u64>,
    used: Mutex<Instant>,
    pub(crate) visitors: std::sync::atomic::AtomicUsize,
    pub(crate) stop: CancellationToken,
}

struct Work {
    dialer: Dialer,
    link: Url,
    headers: Vec<(hyper::header::HeaderName, hyper::header::HeaderValue)>,
    only_public: bool,
    validator: Option<String>,
}

pub(crate) enum Piece {
    Data(Bytes),
    Gone,
    Broken(String),
}

impl Work {
    async fn visit(&self, start: u64) -> Result<Origin, TransferError> {
        let visit = Visit {
            link: &self.link,
            headers: &self.headers,
            start,
            validator: self.validator.as_deref().filter(|_| start > 0),
            only_public: self.only_public,
        };
        let origin = Origin::open(&self.dialer, &visit).await?;
        if origin.start != start && origin.start != 0 {
            return Err(TransferError::Nonsense("a different part than asked for"));
        }
        Ok(origin)
    }
}

fn refused(error: &TransferError) -> RelayOpened {
    let status = match error {
        TransferError::Status(status) | TransferError::Busy { status, .. } => Some(*status),
        _ => None,
    };
    let problem = status.is_none().then(|| error.to_string());
    RelayOpened { status, problem, ..RelayOpened::default() }
}

pub(crate) async fn open(
    dialer: Dialer,
    wish: RelayWish,
    window: u64,
    only_public: bool,
    stop: CancellationToken,
) -> (RelayOpened, Option<Arc<Session>>) {
    let no = |why: &str| (RelayOpened { problem: Some(why.to_owned()), ..RelayOpened::default() }, None);
    let Ok(link) = Url::parse(&wish.link) else { return no("this is not a link") };
    let mut headers = Vec::new();
    for (name, value) in &wish.headers {
        match (name.parse(), value.parse()) {
            (Ok(name), Ok(value)) => headers.push((name, value)),
            _ => return no("a header is not valid"),
        }
    }
    let mut work = Work { dialer, link, headers, only_public, validator: wish.validator };
    let origin = match work.visit(wish.from).await {
        Ok(origin) => origin,
        Err(error) => return (refused(&error), None),
    };
    let Some(total) = origin.total.filter(|total| *total > wish.from) else {
        return no("the server does not tell how large the file is");
    };
    let opened = RelayOpened {
        link: origin.link().to_string(),
        name: origin.name(),
        etag: origin.etag(),
        modified: origin.modified(),
        total,
        window,
        ..RelayOpened::default()
    };
    work.validator = opened.etag.clone().filter(|tag| !tag.starts_with("W/")).or_else(|| opened.modified.clone());
    let shelf = Shelf { low: wish.from, high: wish.from, keep: wish.from, ..Shelf::default() };
    let session = Arc::new(Session {
        total,
        window,
        shelf: Mutex::new(shelf),
        room: Notify::new(),
        news: watch::Sender::new(wish.from),
        used: Mutex::new(Instant::now()),
        visitors: std::sync::atomic::AtomicUsize::new(0),
        stop,
    });
    let filling = Arc::clone(&session);
    tokio::spawn(async move {
        tokio::select! {
            () = filling.stop.cancelled() => {}
            () = filling.fill(&work, origin) => {}
        }
        filling.close();
    });
    (opened, Some(session))
}

impl Session {
    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn touch(&self) {
        *self.used.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    pub(crate) fn idle_for(&self) -> Duration {
        self.used.lock().unwrap_or_else(PoisonError::into_inner).elapsed()
    }

    fn close(&self) {
        if self.stop.is_cancelled() {
            let mut shelf = self.shelf();
            shelf.blocks.clear();
            shelf.problem.get_or_insert_with(|| "this download has ended".into());
        }
        self.news.send_modify(|_| {});
    }

    async fn fill(&self, work: &Work, mut origin: Origin) {
        let mut failures = 0;
        loop {
            let error = match self.pour(&mut origin).await {
                Ok(()) => return,
                Err(error) => error,
            };
            let at = self.shelf().high;
            tracing::debug!(%error, at, "the line to the server was lost");
            loop {
                failures += 1;
                if failures > TRIES {
                    self.shelf().problem = Some(error.to_string());
                    return;
                }
                tokio::time::sleep(Duration::from_millis(300) * 2u32.pow(failures)).await;
                match work.visit(at).await {
                    Ok(again) if again.total == Some(self.total) => {
                        origin = again;
                        break;
                    }
                    Ok(_) => {
                        self.shelf().problem = Some("the file changed on the server".into());
                        return;
                    }
                    Err(error) if error.is_temporary() => {}
                    Err(error) => {
                        self.shelf().problem = Some(error.to_string());
                        return;
                    }
                }
            }
        }
    }

    async fn pour(&self, origin: &mut Origin) -> Result<(), TransferError> {
        let mut at = origin.start;
        loop {
            loop {
                let room = self.room.notified();
                {
                    let shelf = self.shelf();
                    if shelf.high >= self.total {
                        return Ok(());
                    }
                    if shelf.high < shelf.keep + self.window {
                        break;
                    }
                }
                room.await;
            }
            let Some(data) = origin.chunk().await? else {
                return Err(TransferError::Network("the server closed the connection too early".into()));
            };
            let start = at;
            at += data.len() as u64;
            let high = {
                let mut shelf = self.shelf();
                if at <= shelf.high {
                    continue;
                }
                let skip = shelf.high.saturating_sub(start) as usize;
                let end = data.len().min((self.total - start) as usize);
                let block = Bytes::copy_from_slice(&data[skip..end]);
                let place = shelf.high;
                shelf.high += block.len() as u64;
                shelf.blocks.push_back((place, block));
                shelf.high
            };
            self.news.send_replace(high);
        }
    }

    pub(crate) fn keep_from(&self, keep: u64) {
        let mut shelf = self.shelf();
        if keep <= shelf.keep || keep > self.total {
            return;
        }
        shelf.keep = keep;
        while shelf.blocks.front().is_some_and(|(start, block)| start + block.len() as u64 <= keep) {
            if let Some((start, block)) = shelf.blocks.pop_front() {
                shelf.low = start + block.len() as u64;
            }
        }
        drop(shelf);
        self.room.notify_waiters();
        self.room.notify_one();
    }

    pub(crate) async fn read(&self, at: u64, end: u64) -> Piece {
        let mut news = self.news.subscribe();
        loop {
            news.borrow_and_update();
            {
                let shelf = self.shelf();
                if at < shelf.low {
                    return Piece::Gone;
                }
                if at < shelf.high {
                    let index = shelf.blocks.partition_point(|(start, block)| start + block.len() as u64 <= at);
                    if let Some((start, block)) = shelf.blocks.get(index) {
                        let from = (at - start) as usize;
                        let until = ((end - start) as usize).min(block.len());
                        return Piece::Data(block.slice(from..until));
                    }
                }
                if let Some(problem) = &shelf.problem {
                    return Piece::Broken(problem.clone());
                }
            }
            if news.changed().await.is_err() {
                return Piece::Gone;
            }
        }
    }

    pub(crate) fn held(&self) -> u64 {
        self.shelf().blocks.iter().map(|(_, block)| block.len() as u64).sum()
    }
}
