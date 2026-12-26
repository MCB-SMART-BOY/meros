use libmeros::composition::{self, CapabilityProvider, ComponentKind};
use std::any::type_name;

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

/// Results for one implementation and one selected set of checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConformanceReport {
    /// Rust type, standard, version, profiles, and backend where applicable.
    /// This is a diagnostic label, not a stable type identifier.
    pub implementation: String,
    /// Checks that ran to completion.
    pub passed: Vec<String>,
    /// Failed checks with diagnostics.
    pub failed: Vec<String>,
    /// Checks omitted and why, in the form `name: reason`.
    pub skipped: Vec<String>,
}

type Check = (&'static str, fn() -> Result<(), String>);

impl ConformanceReport {
    /// At least one check ran and the selected suite reported no failures.
    /// Use [`Self::passed_all`] to require a particular coverage list.
    pub fn is_success(&self) -> bool {
        self.failed.is_empty()
            && !self.passed.is_empty()
            && self.passed.iter().all(|name| {
                !self
                    .skipped
                    .iter()
                    .any(|s| s.split(':').next() == Some(name))
            })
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

    pub(crate) fn declared<T: CapabilityProvider>(kind: ComponentKind, required: &[&str]) -> Self {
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
        if let Err(error) = composition::validate_capability(kind, cap) {
            report.failed.push(format!("capability: {error}"));
        }
        for profile in required {
            if !cap.profiles.contains(profile) {
                report
                    .failed
                    .push(format!("capability: missing required profile {profile}"));
            }
        }
        if cap.profiles.contains(&"query.indexed") {
            report
                .skipped
                .push("query.indexed: results alone cannot establish index use".into());
        }
        if cap.profiles.contains(&"codec.clone-import") {
            report.skipped.push("codec.clone-import: verify identity branching through ModularBoundStore separately".into());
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
        if let Some(reason) = self.failed.first() {
            for (name, _) in checks {
                self.skipped.push(format!("{name}: {reason}"));
            }
            return self;
        }
        for (name, check) in checks {
            match check() {
                Ok(()) => self.passed.push((*name).to_owned()),
                Err(error) => self.failed.push(format!("{name}: {error}")),
            }
        }
        self
    }
}
