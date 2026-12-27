//! Allow-list for stderr. No input strings or host displays cross this boundary.
use std::io::{self, Write};

use evidence_index::{
    BackupWarning, DocumentIssue, Error, FormatIssue, HandoffIssue, PrimaryIssue, SnapshotFile,
    SourceOp, StateOp, StoreOp, UpdateMode,
};
use meros_proto::{GraphError, JsonError, RecordError};

use super::Usage;

#[derive(Default, serde::Serialize)]
pub(super) struct Diagnostic {
    outcome: &'static str,
    code: &'static str,
    stage: &'static str,
    action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    publication: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secondary: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    backup_warning: Option<Box<Diagnostic>>,
}

fn format_code(issue: FormatIssue) -> &'static str {
    match issue {
        FormatIssue::Truncated => "truncated",
        FormatIssue::Checksum => "checksum_mismatch",
        FormatIssue::Magic => "unsupported_format",
        FormatIssue::Generation => "invalid_generation",
        FormatIssue::Root => "invalid_root",
        FormatIssue::Utf8 => "invalid_state_utf8",
        FormatIssue::TombstoneId => "invalid_tombstone_id",
        FormatIssue::DuplicateTombstone => "duplicate_tombstone",
    }
}

fn json_cause(error: &io::Error) -> Option<&JsonError> {
    error.get_ref()?.downcast_ref()
}

impl Diagnostic {
    pub(super) fn emit(&self) {
        let mut stderr = io::stderr().lock();
        if meros_proto::write_json(&mut stderr, self, 1024).is_ok() {
            let _ = writeln!(stderr);
        }
    }

    pub(super) fn usage(problem: Usage) -> Self {
        Self {
            outcome: "error",
            stage: "arguments",
            action: "check_usage",
            code: match problem {
                Usage::InvalidEncoding => "invalid_argument_utf8",
                Usage::MissingCommand => "missing_command",
                Usage::UnknownCommand => "unknown_command",
                Usage::UnexpectedArgument => "unexpected_argument",
                Usage::MissingValue => "missing_value",
                Usage::DuplicateOption => "duplicate_option",
                Usage::MissingOption => "missing_option",
            },
            ..Self::default()
        }
    }

    pub(super) fn backup(warning: BackupWarning) -> Self {
        let (code, offset) = match warning.primary {
            PrimaryIssue::Missing => ("primary_missing", None),
            PrimaryIssue::Format { issue, offset } => (format_code(issue), Some(offset)),
            PrimaryIssue::Csr { offset } => ("invalid_csr", Some(offset)),
            PrimaryIssue::Validation => ("inconsistent_state", None),
        };
        Self {
            outcome: "warning",
            stage: "recover",
            action: "verify_backup",
            file: Some("primary"),
            generation: Some(warning.generation),
            code,
            offset,
            ..Self::default()
        }
    }

    pub(super) fn failure(error: &Error) -> Self {
        let mut d = Self {
            outcome: "error",
            ..Self::default()
        };
        (d.code, d.stage, d.action) = match error {
            Error::Source { op, .. } => {
                let stage = match op {
                    SourceOp::ResolveRoot => "resolve_root",
                    SourceOp::Stat => "stat_source",
                    SourceOp::ReadDirectory => "read_directory",
                    SourceOp::ReadEntry => "read_entry",
                    SourceOp::ReadDocument { document_index } => {
                        d.document_index = Some(*document_index);
                        "read_document"
                    }
                };
                ("source_io", stage, "check_source")
            }
            Error::InvalidPath(_) => ("invalid_source_path", "scan", "check_source"),
            Error::InvalidMarkdown {
                source,
                document_index,
                ..
            } => {
                d.document_index = Some(*document_index);
                d.offset = Some(source.valid_up_to());
                ("invalid_markdown_utf8", "read_document", "fix_encoding")
            }
            Error::Document { issue, .. } => {
                let code = match issue {
                    DocumentIssue::InvalidPath => "invalid_document_path",
                    DocumentIssue::DuplicatePath => "duplicate_document_path",
                    DocumentIssue::Digest => "invalid_digest",
                    DocumentIssue::LinkPath { index } => {
                        d.link_index = Some(*index);
                        "invalid_link"
                    }
                    DocumentIssue::LinkOrder { index } => {
                        d.link_index = Some(*index);
                        "link_order"
                    }
                };
                (code, "validate_document", "check_source")
            }
            Error::StateMissing => ("state_missing", "recover", "check_state_directory"),
            Error::LegacyState => ("legacy_state", "recover", "rebuild_separately"),
            Error::RootMismatch => ("root_mismatch", "check_root", "use_bound_root"),
            Error::StaleState => ("stale_state", "save", "recover_and_compare"),
            Error::StateIo { op, cleanup, .. } => {
                d.secondary = cleanup.as_ref().map(|_| "cleanup_failed");
                let stage = match op {
                    StateOp::ReadPrimary => {
                        d.file = Some("primary");
                        "read_state"
                    }
                    StateOp::ReadBackup => {
                        d.file = Some("backup");
                        "read_state"
                    }
                    StateOp::CheckLegacy => "check_legacy",
                    StateOp::CreateDirectory => "create_directory",
                    StateOp::CreateTemp => "create_temp",
                    StateOp::WriteTemp => "write_temp",
                    StateOp::SyncTemp => "sync_temp",
                    StateOp::Rotate => "rotate",
                    StateOp::Publish => "publish",
                    StateOp::SyncDirectory { generation } => {
                        d.generation = Some(*generation);
                        d.publication = Some("visible_sync_failed");
                        "sync_directory"
                    }
                };
                let action = if matches!(op, StateOp::Publish | StateOp::SyncDirectory { .. }) {
                    "recover_and_compare"
                } else {
                    "check_state_directory"
                };
                ("state_io", stage, action)
            }
            Error::Snapshot {
                file,
                source,
                backup,
            } => {
                let mut reason = Self::failure(source);
                reason.file = Some(match file {
                    SnapshotFile::Primary => "primary",
                    SnapshotFile::Backup => "backup",
                });
                reason.secondary = backup.as_ref().map(|e| Self::failure(e).code);
                reason.action = "preserve_and_verify";
                return reason;
            }
            Error::Format { issue, offset } => {
                d.offset = Some(*offset);
                (
                    format_code(*issue),
                    "decode_snapshot",
                    "preserve_and_verify",
                )
            }
            Error::Inconsistent(_) => (
                "inconsistent_state",
                "validate_index",
                "preserve_and_verify",
            ),
            Error::Codec {
                op: StoreOp::Recover { offset },
                ..
            } => {
                d.offset = Some(*offset);
                ("invalid_csr", "recover_csr", "preserve_and_verify")
            }
            Error::Store { op, .. } | Error::Relation { op, .. } | Error::Codec { op, .. } => {
                let stage = match op {
                    StoreOp::Register => "register",
                    StoreOp::Read | StoreOp::Document(_) => "read_index",
                    StoreOp::Validate => "validate_index",
                    StoreOp::Transaction => "transaction",
                    StoreOp::Encode => "encode_snapshot",
                    StoreOp::Recover { .. } => "recover_csr",
                };
                ("meros_error", stage, "inspect_index")
            }
            Error::Injected { .. } => ("injected_failure", "transaction", "check_test"),
            Error::ReadHandoff(source) => match json_cause(source) {
                Some(JsonError::InputLimit { .. }) => {
                    ("input_limit", "read_handoff", "check_delivery")
                }
                Some(JsonError::Parse(_)) => ("invalid_json", "read_handoff", "check_delivery"),
                Some(JsonError::Decode(_)) => {
                    ("invalid_snapshot", "read_handoff", "check_delivery")
                }
                _ => ("input_io", "read_handoff", "check_input"),
            },
            Error::InvalidQueryPath => ("invalid_query_path", "arguments", "check_usage"),
            Error::Handoff(issue) => {
                let (code, index) = match issue {
                    HandoffIssue::Generation => ("invalid_generation", None),
                    HandoffIssue::InvalidPath { record_index } => {
                        ("invalid_path", Some(*record_index))
                    }
                    HandoffIssue::DuplicatePath { record_index } => {
                        ("duplicate_path", Some(*record_index))
                    }
                    HandoffIssue::DuplicateLink { record_index } => {
                        ("duplicate_link", Some(*record_index))
                    }
                    HandoffIssue::Counts => ("inconsistent_counts", None),
                    HandoffIssue::UnreferencedTarget => ("unreferenced_target", None),
                };
                d.record_index = index;
                (code, "validate_handoff", "check_delivery")
            }
            Error::Graph(source) => {
                let code = match source.as_ref() {
                    GraphError::UnknownWire => "unknown_wire",
                    GraphError::UnknownContract => "unknown_contract",
                    GraphError::RecordLimit { .. } => "record_limit",
                    GraphError::InvalidId { record_index } => {
                        d.record_index = Some(*record_index);
                        "invalid_id"
                    }
                    GraphError::Record {
                        record_index,
                        reason,
                        ..
                    } => {
                        d.record_index = Some(*record_index);
                        match reason {
                            RecordError::MissingRole { role } => {
                                d.role = Some(role);
                                "missing_role"
                            }
                            RecordError::MissingTarget { role, .. } => {
                                d.role = Some(role);
                                "missing_target"
                            }
                            RecordError::WrongTargetKind { role, .. } => {
                                d.role = Some(role);
                                "wrong_target_kind"
                            }
                            RecordError::DuplicateId => "duplicate_id",
                            _ => "invalid_record",
                        }
                    }
                };
                (code, "validate_graph", "check_delivery")
            }
            Error::WriteOutput {
                source,
                update,
                backup,
            } => {
                d.backup_warning = backup.map(Self::backup).map(Box::new);
                let code = match json_cause(source) {
                    Some(JsonError::OutputLimit { .. }) => "output_limit",
                    Some(JsonError::Encode(_)) => "encode_output",
                    Some(JsonError::Flush(_)) => "flush_output",
                    _ => "output_io",
                };
                let action = match update {
                    Some((mode, generation)) => {
                        d.generation = Some(*generation);
                        d.publication = Some(if *mode == UpdateMode::Noop {
                            "unchanged"
                        } else {
                            "published"
                        });
                        "recover_and_compare"
                    }
                    None => "discard_output",
                };
                (code, "write_output", action)
            }
        };
        d
    }
}
