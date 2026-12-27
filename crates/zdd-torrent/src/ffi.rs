#[cxx::bridge(namespace = "zdd")]
pub(crate) mod raw {
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    struct Tuning {
        listen: String,
        outgoing: String,
        agent: String,
        download_limit: i32,
        upload_limit: i32,
        connections: i32,
        dht: bool,
        local_peers: bool,
        port_mapping: bool,
        utp: bool,
        encryption: u8,
        proxy_kind: u8,
        proxy_host: String,
        proxy_port: u16,
        proxy_user: String,
        proxy_password: String,
    }

    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    struct FileRow {
        path: String,
        size: i64,
        done: i64,
        priority: u8,
    }

    #[derive(Debug, Clone, Default)]
    struct Preview {
        hash: String,
        name: String,
        total: i64,
        is_private: bool,
        files: Vec<FileRow>,
    }

    #[derive(Debug, Clone, Default)]
    struct PeerRow {
        address: String,
        client: String,
        down: i32,
        up: i32,
        progress: u32,
        seed: bool,
        encrypted: bool,
        utp: bool,
        incoming: bool,
    }

    #[derive(Debug, Clone, Default)]
    struct TrackerRow {
        url: String,
        tier: u8,
        working: bool,
        tried: bool,
        seeds: i32,
        peers: i32,
        message: String,
    }

    #[derive(Debug, Clone, Default)]
    struct StatusRow {
        hash: String,
        name: String,
        state: u8,
        paused: bool,
        has_metadata: bool,
        finished: bool,
        total: i64,
        done: i64,
        uploaded: i64,
        received: i64,
        down: i32,
        up: i32,
        peers: i32,
        seeds: i32,
        checked: u32,
        seeding_seconds: i64,
        error: String,
    }

    #[derive(Debug, Clone, Default)]
    struct Event {
        kind: u8,
        hash: String,
        text: String,
        data: Vec<u8>,
    }

    unsafe extern "C++" {
        include!("bridge.h");

        type Session;

        fn open_session(state: &[u8], tuning: &Tuning) -> Result<UniquePtr<Session>>;
        fn inspect(torrent: &[u8]) -> Result<Preview>;
        fn magnet_hash(uri: &str) -> Result<Preview>;

        fn tune(self: &Session, tuning: &Tuning) -> Result<()>;
        fn add(
            self: &Session,
            uri: &str,
            torrent: &[u8],
            resume: &[u8],
            folder: &str,
            priorities: &[u8],
            root: &str,
        ) -> Result<String>;
        fn begin(self: &Session, hash: &str, folder: &str, priorities: &[u8], root: &str) -> Result<()>;
        fn pause(self: &Session, hash: &str) -> Result<()>;
        fn resume(self: &Session, hash: &str) -> Result<()>;
        fn remove(self: &Session, hash: &str, files: bool) -> Result<()>;
        fn recheck(self: &Session, hash: &str) -> Result<()>;
        fn announce(self: &Session, hash: &str) -> Result<()>;
        fn limit(self: &Session, hash: &str, down: i32, up: i32) -> Result<()>;
        fn sequential(self: &Session, hash: &str, on: bool) -> Result<()>;
        fn choose(self: &Session, hash: &str, priorities: &[u8]) -> Result<()>;
        fn trackers_set(self: &Session, hash: &str, urls: &[String]) -> Result<()>;
        fn peer_add(self: &Session, hash: &str, address: &str, port: u16) -> Result<()>;
        fn files(self: &Session, hash: &str) -> Result<Vec<FileRow>>;
        fn peers(self: &Session, hash: &str) -> Result<Vec<PeerRow>>;
        fn trackers(self: &Session, hash: &str) -> Result<Vec<TrackerRow>>;
        fn pieces(self: &Session, hash: &str) -> Result<Vec<u8>>;
        fn statuses(self: &Session) -> Vec<StatusRow>;
        fn save(self: &Session, hash: &str) -> Result<()>;
        fn events(self: &Session, wait: u32) -> Vec<Event>;
        fn state(self: &Session) -> Vec<u8>;
        fn port(self: &Session) -> u16;
    }
}
