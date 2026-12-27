//! Local evidence for the caller. Paths and host errors require the same
//! access as the original input. The CLI projects a separate, smaller report.
use std::{fmt, io, path::PathBuf, str::Utf8Error};

use meros::{CodecError, MerosError, ObjectId, relations::ReconcileError};
use meros_proto::GraphError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceOp {
    ResolveRoot,
    Stat,
    ReadDirectory,
    ReadEntry,
    ReadDocument { document_index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateOp {
    ReadPrimary,
    ReadBackup,
    CheckLegacy,
    CreateDirectory,
    CreateTemp,
    WriteTemp,
    SyncTemp,
    Rotate,
    Publish,
    /// The rename succeeded. Visibility is known, durability is not.
    SyncDirectory {
        generation: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp {
    Register,
    Read,
    Document(ObjectId),
    Validate,
    Transaction,
    Encode,
    /// Start of the embedded CSR, not an offset inside its payload.
    Recover {
        offset: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentIssue {
    InvalidPath,
    DuplicatePath,
    Digest,
    LinkPath { index: usize },
    LinkOrder { index: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatIssue {
    Truncated,
    Checksum,
    Magic,
    Generation,
    Root,
    Utf8,
    TombstoneId,
    DuplicateTombstone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invariant {
    Generation,
    StoreId,
    Directory,
    UnindexedDocument,
    LinkSchema,
    Endpoints,
    LinkCount,
    UnexpectedLink { source: ObjectId, target: ObjectId },
    MissingLink { source: ObjectId, target: ObjectId },
    ActiveTombstone,
    TombstonePayload,
    TombstoneGeneration,
    TombstoneId,
    TombstoneCount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffIssue {
    Generation,
    InvalidPath { record_index: usize },
    DuplicatePath { record_index: usize },
    DuplicateLink { record_index: usize },
    Counts,
    UnreferencedTarget,
}

/// The selected backup retains its own generation even if an update advances it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupWarning {
    pub generation: u64,
    pub primary: PrimaryIssue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryIssue {
    Missing,
    Format { issue: FormatIssue, offset: usize },
    Csr { offset: usize },
    Validation,
}

pub enum Error {
    Source {
        op: SourceOp,
        path: PathBuf,
        source: io::Error,
    },
    InvalidPath(PathBuf),
    InvalidMarkdown {
        path: PathBuf,
        document_index: usize,
        source: Utf8Error,
    },
    Document {
        path: String,
        issue: DocumentIssue,
    },
    InvalidQueryPath,
    StateMissing,
    RootMismatch,
    StaleState,
    LegacyState,
    StateIo {
        op: StateOp,
        source: io::Error,
        cleanup: Option<io::Error>,
    },
    /// A decode error in the primary, or the backup if the primary was absent.
    /// A second failure never replaces the first.
    Snapshot {
        file: SnapshotFile,
        source: Box<Error>,
        backup: Option<Box<Error>>,
    },
    Format {
        issue: FormatIssue,
        offset: usize,
    },
    Inconsistent(Invariant),
    Store {
        op: StoreOp,
        source: Box<MerosError>,
    },
    Relation {
        op: StoreOp,
        source: Box<ReconcileError>,
    },
    Codec {
        op: StoreOp,
        source: Box<CodecError>,
    },
    Injected {
        mutations: usize,
    },
    ReadHandoff(io::Error),
    Graph(Box<GraphError>),
    Handoff(HandoffIssue),
    WriteOutput {
        source: io::Error,
        update: Option<(crate::UpdateMode, u64)>,
        /// Generation selected during recovery, before any new publication.
        backup: Option<BackupWarning>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotFile {
    Primary,
    Backup,
}

impl Error {
    pub(crate) fn state(op: StateOp, source: io::Error) -> Self {
        Self::StateIo {
            op,
            source,
            cleanup: None,
        }
    }

    pub(crate) fn store(op: StoreOp) -> impl FnOnce(MerosError) -> Self {
        move |source| Self::Store {
            op,
            source: Box::new(source),
        }
    }

    pub(crate) fn relation(op: StoreOp) -> impl FnOnce(ReconcileError) -> Self {
        move |source| Self::Relation {
            op,
            source: Box::new(source),
        }
    }

    pub(crate) fn codec(op: StoreOp) -> impl FnOnce(CodecError) -> Self {
        move |source| Self::Codec {
            op,
            source: Box::new(source),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Source { source, .. }
            | Self::StateIo { source, .. }
            | Self::ReadHandoff(source)
            | Self::WriteOutput { source, .. } => source,
            Self::InvalidMarkdown { source, .. } => source,
            Self::Store { source, .. } => source.as_ref(),
            Self::Relation { source, .. } => source.as_ref(),
            Self::Codec { source, .. } => source.as_ref(),
            Self::Graph(source) => source.as_ref(),
            Self::Snapshot { source, .. } => source.as_ref(),
            _ => return None,
        })
    }
}

// Do not implicitly render paths, object IDs, untrusted graph data or host text.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source { op, source, .. } => {
                write!(f, "source {op:?} failed ({:?})", source.kind())
            }
            Self::InvalidPath(_) => f.write_str("invalid source path"),
            Self::InvalidMarkdown { source, .. } => {
                write!(f, "invalid Markdown UTF-8 at byte {}", source.valid_up_to())
            }
            Self::Document { issue, .. } => write!(f, "invalid document ({issue:?})"),
            Self::InvalidQueryPath => f.write_str("expected an indexed Markdown path"),
            Self::StateMissing => f.write_str("no saved index"),
            Self::RootMismatch => f.write_str("index bound to another root"),
            Self::StaleState => f.write_str("refusing to overwrite a newer index"),
            Self::LegacyState => f.write_str("legacy index requires a separate rebuild"),
            Self::StateIo { op, source, .. } => {
                write!(f, "state {op:?} failed ({:?})", source.kind())
            }
            Self::Snapshot { file, source, .. } => {
                write!(f, "{file:?} snapshot rejected ({source})")
            }
            Self::Format { issue, offset } => write!(f, "{issue:?} at byte offset {offset}"),
            Self::Inconsistent(_) => f.write_str("index invariants failed"),
            Self::Store { .. } => f.write_str("store operation failed"),
            Self::Relation { .. } => f.write_str("link operation failed"),
            Self::Codec { .. } => f.write_str("index codec failed"),
            Self::Injected { mutations } => write!(f, "aborted after {mutations} mutations"),
            Self::ReadHandoff(_) => f.write_str("cannot read index delivery"),
            Self::Graph(_) => f.write_str("invalid delivery graph"),
            Self::Handoff(issue) => write!(f, "invalid delivery ({issue:?})"),
            Self::WriteOutput { .. } => f.write_str("output may be incomplete"),
        }
    }
}
