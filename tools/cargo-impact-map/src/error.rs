//! Keep original causes in process. Both CLI formats expose only trusted
//! profile names, validated local IDs, numeric positions and static hints.
use meros_graph::{GraphError, RecordError};
use serde::Serialize;
use std::{fmt, io};

#[derive(Debug, Clone, Copy)]
pub enum Side {
    Old,
    New,
}

pub enum Error {
    InvalidArgument,
    EmptyFocus,
    LocalFocus,
    MissingPackage,
    MalformedPackage,
    Read(io::Error),
    InputLimit,
    Decode(serde_json::Error),
    Metadata(crate::metadata::Issue),
    Graph(GraphError),
    RootCount,
    ControlCharacter(Box<str>),
    InvalidLabel(Box<str>),
    NoPackages,
    SnapshotRequired,
    DuplicateLabel(Box<str>),
    Snapshot(Side, Box<Error>),
    PackageNotFound,
    AmbiguousPackage,
    AmbiguousFocus,
    Encode(serde_json::Error),
    OutputLimit,
    Write(io::Error),
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) | Self::Write(e) => Some(e),
            Self::Decode(e) | Self::Encode(e) => Some(e),
            Self::Graph(e) => Some(e),
            Self::Metadata(e) => Some(e),
            Self::Snapshot(_, e) => Some(e.as_ref()),
            _ => None,
        }
    }
}

#[derive(Serialize, Default)]
pub struct Diagnostic<'a> {
    code: String,
    stage: &'static str,
    action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    argument: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    side: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<usize>,
    #[serde(skip)]
    hint: &'static str,
}

impl Error {
    pub fn diagnostic(&self) -> Diagnostic<'_> {
        use Error::*;
        let mut d = Diagnostic::default();
        let (code, stage, action, hint) = match self {
            Snapshot(side, source) => {
                let mut d = source.diagnostic();
                d.side = Some(match side {
                    Side::Old => "old",
                    Side::New => "new",
                });
                return d;
            }
            InvalidArgument => (
                "invalid_argument",
                "arguments",
                "check_usage",
                "invalid arguments, see --help",
            ),
            EmptyFocus | LocalFocus | MissingPackage | MalformedPackage => {
                d.argument = Some("package");
                let (action, message) = match self {
                    EmptyFocus => (
                        "omit_or_name_focus",
                        "omit the empty diff focus or specify a package",
                    ),
                    LocalFocus => (
                        "use_name_or_versioned_name",
                        "local IDs are snapshot-specific, use NAME or NAME@VERSION for diff",
                    ),
                    MalformedPackage => (
                        "use_name_or_versioned_name",
                        "use NAME or NAME@VERSION with a nonempty name and version separated by a single '@'",
                    ),
                    _ => (
                        "name_package",
                        "provide a nonempty package name or local ID",
                    ),
                };
                ("invalid_argument", "arguments", action, message)
            }
            Read(_) => (
                "read_failed",
                "read",
                "check_stdin",
                "could not read standard input",
            ),
            InputLimit => (
                "input_limit",
                "read",
                "reduce_input",
                "use at most 64 MiB per input",
            ),
            Decode(e) => {
                d.line = Some(e.line());
                d.column = Some(e.column());
                use serde_json::error::Category;
                let (code, message) = match e.classify() {
                    Category::Data => ("invalid_shape", "check the JSON fields and their types"),
                    Category::Eof => ("incomplete_json", "provide a complete JSON object"),
                    Category::Syntax => ("invalid_json", "check JSON syntax and input count"),
                    Category::Io => ("read_failed", "could not read the JSON input"),
                };
                (code, "decode", "check_input", message)
            }
            Metadata(issue) => {
                let (code, message) = issue.description();
                (code, "metadata", "check_resolution", message)
            }
            Graph(e) => {
                let (code, action, hint) = d.graph(e);
                (code, "validate", action, hint)
            }
            RootCount => (
                "root_count",
                "validate",
                "check_roots",
                "expected one root on a projection and none on a snapshot",
            ),
            ControlCharacter(id) => {
                d.record = Some(id);
                (
                    "control_character",
                    "validate",
                    "fix_label",
                    "remove control characters from the label",
                )
            }
            InvalidLabel(id) => {
                d.record = Some(id);
                (
                    "invalid_package_label",
                    "validate",
                    "fix_label",
                    "use a package label of the form name@version",
                )
            }
            NoPackages => (
                "no_packages",
                "validate",
                "check_packages",
                "include at least one package",
            ),
            SnapshotRequired => (
                "snapshot_required",
                "validate",
                "use_snapshot",
                "supply a full snapshot",
            ),
            DuplicateLabel(id) => {
                d.record = Some(id);
                (
                    "duplicate_package_label",
                    "validate",
                    "check_sources",
                    "diff requires unique name@version labels within each snapshot",
                )
            }
            PackageNotFound => (
                "package_not_found",
                "select",
                "list_packages",
                "package not found, use list",
            ),
            AmbiguousPackage => (
                "ambiguous_package",
                "select",
                "choose_local_id",
                "ambiguous package, use list and choose '#local_id'",
            ),
            AmbiguousFocus => (
                "ambiguous_package",
                "select",
                "specify_version",
                "ambiguous diff focus, use name@version",
            ),
            Encode(e) if e.io_error_kind() == Some(io::ErrorKind::FileTooLarge) => {
                return OutputLimit.diagnostic();
            }
            Encode(_) => (
                "encode_failed",
                "encode",
                "check_report",
                "could not encode the report",
            ),
            OutputLimit => (
                "output_limit",
                "encode",
                "reduce_report",
                "report exceeds 64 MiB",
            ),
            Write(_) => (
                "write_failed",
                "write",
                "check_stdout",
                "standard output failed, discard any partial report",
            ),
        };
        d.code = format!("impact.{code}");
        d.stage = stage;
        d.action = action;
        d.hint = hint;
        d
    }
}

impl<'a> Diagnostic<'a> {
    fn graph(&mut self, error: &'a GraphError) -> (&'static str, &'static str, &'static str) {
        use GraphError::*;
        use RecordError::*;
        match error {
            UnknownWire => ("unknown_wire", "check_wire", "expected meros-trial/1"),
            UnknownContract => (
                "unknown_contract",
                "check_contract",
                "check the delivery contract",
            ),
            RecordLimit { .. } => ("record_limit", "reduce_input", "too many records"),
            InvalidId { record_index } => {
                self.record_index = Some(*record_index);
                ("invalid_id", "fix_id", "invalid local ID")
            }
            Record {
                record_index,
                id,
                reason,
            } => {
                self.record_index = Some(*record_index);
                self.record = Some(id);
                match reason {
                    DuplicateId => ("duplicate_id", "fix_id", "use a unique local ID"),
                    DuplicateProfileRole => (
                        "duplicate_profile_role",
                        "report_bug",
                        "duplicate role in application profile",
                    ),
                    UnknownKind => ("unknown_kind", "fix_kind", "unknown record kind"),
                    ExpectedName => ("expected_name", "fix_record", "expected a named record"),
                    ExpectedRoles => (
                        "expected_roles",
                        "fix_record",
                        "expected a relation with roles",
                    ),
                    EmptyName => ("empty_name", "fix_label", "provide a nonempty name"),
                    MissingRole { role } => {
                        self.role = Some(role);
                        ("missing_role", "add_role", "add the missing role")
                    }
                    UnknownRole { role_index, .. } => {
                        self.role_index = Some(*role_index);
                        (
                            "unknown_role",
                            "fix_role",
                            "remove or correct the unknown role",
                        )
                    }
                    MissingTarget { role, expected, .. } => {
                        self.role = Some(role);
                        self.expected = Some(expected);
                        (
                            "missing_target",
                            "resolve_target",
                            "referenced record is missing",
                        )
                    }
                    WrongTargetKind { role, expected, .. } => {
                        self.role = Some(role);
                        self.expected = Some(expected);
                        (
                            "wrong_target_kind",
                            "change_target",
                            "wrong target kind, change the reference",
                        )
                    }
                }
            }
        }
    }
}

// Rust also uses Debug to report a Result returned by a program. Keep
// untrusted decoder and I/O details available only through source().
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = self.diagnostic();
        if let Some(side) = d.side {
            write!(f, "{side} snapshot, ")?;
        }
        if let (Some(line), Some(column)) = (d.line, d.column) {
            write!(f, "line {line} column {column}, ")?;
        }
        if let Some(i) = d.record_index {
            write!(f, "record {} ", i + 1)?;
        }
        if let Some(id) = d.record {
            write!(f, "#{id} ")?;
        }
        if let Some(role) = d.role {
            write!(f, "role '{role}' ")?;
        }
        if let Some(i) = d.role_index {
            write!(f, "role {} in sorted order ", i + 1)?;
        }
        if d.record.is_some() || d.record_index.is_some() {
            f.write_str("— ")?;
        }
        f.write_str(d.hint)?;
        if let Some(expected) = d.expected {
            write!(f, " (expected {expected})")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn formatting_does_not_disclose_decoder_or_io_sources() {
        let decode =
            serde_json::from_slice::<meros_graph::Delivery>(br#"{"/private/source":null}"#)
                .unwrap_err();
        for error in [
            Error::Snapshot(Side::New, Box::new(Error::Decode(decode))),
            Error::Read(io::Error::other("/private/source")),
        ] {
            assert!(error.source().is_some());
            assert!(!format!("{error}").contains("/private/source"));
            assert!(!format!("{error:?}").contains("/private/source"));
        }
    }
}
