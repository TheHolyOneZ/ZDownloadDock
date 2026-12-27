mod archive;
pub mod download;
mod file_kind;
pub mod file_name;
mod found;
pub mod options;
pub mod ranges;
mod rule;
pub mod schedule;
pub mod settings;
mod system;
mod torrent;

pub use archive::{
    ArchiveProblem, ArchiveSettings, ArchiveTrouble, Extraction, ExtractionId, ExtractionProgress, ExtractionState,
    OwnFolder,
};
pub use download::{
    Download, DownloadId, DownloadKind, Failure, FailureKind, InvalidTransition, Priority, ServerFacts, Status,
};
pub use file_kind::{FileKind, KIND_ENDINGS};
pub use found::{Found, FoundFile, FoundSite, FoundVersion};
pub use options::{Checksum, ChecksumKind, Header, Options, OptionsProblem, StreamWish};
pub use ranges::{ByteRange, RangeSet};
pub use rule::{
    Action, Activity, Category, CategoryId, CategoryPlan, Change, Condition, Field, Rule, RuleId, RulePlan,
    RuleProblem, Test, TextMatch, clean_tags,
};
pub use schedule::{Mode, Moment, Outside, Schedule};
pub use settings::{
    Appearance, ClipboardWatch, NetworkRole, NetworkRule, NetworkSettings, ProxyKind, ProxySettings, RelaySettings,
    RelayUse, Settings,
};
pub use system::{ApiSettings, HookEvent, SystemSettings, Webhook};
pub use torrent::{Encryption, TorrentFile, TorrentSettings};
