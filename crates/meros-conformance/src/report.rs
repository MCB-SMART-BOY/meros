use libmeros::composition::{
    self, BuildError, CapabilityProvider, CodecError, ComponentKind, MerosError,
};
use std::any::type_name;
use std::{error::Error, fmt};

/// Capability profile declared by an implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityProfile {
    /// Standard module name.
    pub standard: String,
    /// Standard version implemented.
    pub version: String,
    /// Supported profiles.
    pub profiles: Vec<String>,
}

/// A check omitted from this report. Compare names, never rendered diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skip {
    pub name: String,
    pub reason: SkipReason,
}

/// An omitted check either needs separate evidence or was blocked by a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Unverified(String),
    Capability(BuildError),
}

impl Skip {
    /// Record a check outside the scope of this suite.
    pub fn new(name: &str, reason: &str) -> Self {
        Self {
            name: name.into(),
            reason: SkipReason::Unverified(reason.into()),
        }
    }
}

impl fmt::Display for Skip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.name)?;
        match &self.reason {
            SkipReason::Unverified(reason) => f.write_str(reason),
            SkipReason::Capability(error) => write!(f, "capability: {error}"),
        }
    }
}

/// A named failure. The original implementation error is available through
/// [`Error::source`] for local inspection, outside the rendered report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub name: String,
    pub reason: FailureReason,
}

/// Distinguish broken declarations, unexpected errors and incorrect results.
#[derive(Clone, PartialEq, Eq)]
pub enum FailureReason {
    Capability(BuildError),
    Core {
        operation: &'static str,
        source: MerosError,
    },
    Codec {
        operation: &'static str,
        source: CodecError,
    },
    /// The observed behavior violated a check. The detail is for display only.
    Mismatch(String),
}

pub(crate) fn core_error(operation: &'static str) -> impl FnOnce(MerosError) -> FailureReason {
    move |source| FailureReason::Core { operation, source }
}

pub(crate) fn codec_error(operation: &'static str) -> impl FnOnce(CodecError) -> FailureReason {
    move |source| FailureReason::Codec { operation, source }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.reason {
            FailureReason::Capability(error) => Some(error),
            FailureReason::Core { source, .. } => Some(source),
            FailureReason::Codec { source, .. } => Some(source),
            FailureReason::Mismatch(_) => None,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.reason)
    }
}

// Reports are often logged with Debug. Keep backend payloads out of both forms.
impl fmt::Debug for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capability(error) => write!(f, "{error}"),
            Self::Core { operation, .. } => write!(f, "{operation} returned a core error"),
            Self::Codec { operation, .. } => write!(f, "{operation} returned a codec error"),
            Self::Mismatch(detail) => f.write_str(detail),
        }
    }
}

impl From<&'static str> for FailureReason {
    fn from(detail: &'static str) -> Self {
        Self::Mismatch(detail.into())
    }
}

/// Results for one implementation and one selected set of checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConformanceReport {
    /// Rust type, standard, version, profiles, and backend where applicable.
    /// This is a diagnostic label, not a stable type identifier.
    pub implementation: String,
    /// Checks that ran to completion.
    pub passed: Vec<String>,
    /// Failed checks with diagnostics.
    pub failed: Vec<Failure>,
    /// Checks omitted and why.
    pub skipped: Vec<Skip>,
}

type Check = (&'static str, fn() -> Result<(), FailureReason>);

impl ConformanceReport {
    /// At least one check passed, none failed, and no pass conflicts with a skip.
    /// Use [`Self::passed_all`] to require a particular coverage list.
    pub fn is_success(&self) -> bool {
        self.failed.is_empty()
            && !self.passed.is_empty()
            && !self.skipped.iter().any(|s| self.passed.contains(&s.name))
    }

    /// Require each named check exactly once, with no conflicting skip or failure.
    /// An empty requirement list cannot establish coverage.
    pub fn passed_all(&self, required: &[&str]) -> bool {
        self.is_success()
            && !required.is_empty()
            && required
                .iter()
                .all(|&name| self.passed.iter().filter(|p| *p == name).count() == 1)
    }

    pub(crate) fn declared<T: CapabilityProvider>(
        kind: ComponentKind,
        required: &[&'static str],
    ) -> Self {
        let cap = T::capability();
        let mut report = Self {
            implementation: format!(
                "{} standard={} version={} profiles=[{}]",
                type_name::<T>(),
                cap.standard,
                cap.version,
                cap.profiles.join(",")
            ),
            ..Self::default()
        };
        let mut reject = |error| {
            report.failed.push(Failure {
                name: "capability".into(),
                reason: FailureReason::Capability(error),
            })
        };
        if let Err(error) = composition::validate_capability(kind, cap) {
            reject(error);
        }
        for profile in required {
            if !cap.profiles.contains(profile) {
                reject(BuildError::MissingCapability(profile));
            }
        }
        if cap.profiles.contains(&"query.indexed") {
            report.skipped.push(Skip::new(
                "query.indexed",
                "results alone cannot establish index use",
            ));
        }
        if cap.profiles.contains(&"codec.clone-import") {
            report.skipped.push(Skip::new(
                "codec.clone-import",
                "verify identity branching through ModularBoundStore separately",
            ));
        }
        report
    }

    pub(crate) fn on<S>(mut self) -> Self {
        self.implementation.push_str(" backend=");
        self.implementation.push_str(type_name::<S>());
        self
    }

    pub(crate) fn run(mut self, checks: &[Check]) -> Self {
        // Validate the declaration before starting behavioral checks.
        // One behavioral failure must not suppress independent checks.
        if let Some(Failure {
            reason: FailureReason::Capability(error),
            ..
        }) = self.failed.first()
        {
            for (name, _) in checks {
                self.skipped.push(Skip {
                    name: (*name).into(),
                    reason: SkipReason::Capability(error.clone()),
                });
            }
            return self;
        }
        for (name, check) in checks {
            match check() {
                Ok(()) => self.passed.push((*name).to_owned()),
                Err(reason) => self.failed.push(Failure {
                    name: (*name).into(),
                    reason,
                }),
            }
        }
        self
    }
}
