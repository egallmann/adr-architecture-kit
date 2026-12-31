//! Failure evidence for the opt-in expanded candidate route.
pub(crate) use crate::authoring_construction_v12::Status;
use crate::{identity_representation, object, string, Json};

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Diagnostic {
    status: Status,
    key: String,
    detail: String,
}

#[derive(Debug, Default)]
pub(crate) struct Failure(Vec<Diagnostic>);

impl Failure {
    pub(crate) fn one(status: Status, key: &str, detail: impl Into<String>) -> Self {
        Self(vec![Diagnostic {
            status,
            key: key.into(),
            detail: detail.into(),
        }])
    }

    pub(crate) fn unavailable(detail: impl Into<String>) -> Self {
        Self::one(Status::Unavailable, "candidate_authority", detail)
    }

    pub(crate) fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    pub(crate) fn finish(self) -> Result<(), Self> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(self)
        }
    }

    pub(crate) fn evidence(&self) -> (&'static str, &str, Json) {
        let first = self
            .0
            .iter()
            .min()
            .expect("failure has diagnostic evidence");
        let mut sorted: Vec<_> = self.0.iter().collect();
        sorted.sort();
        sorted.dedup();
        (
            status_name(first.status),
            &first.detail,
            Json::Array(
                sorted
                    .into_iter()
                    .map(|entry| {
                        object([
                            ("status".into(), string(status_name(entry.status))),
                            ("semantic_key".into(), string(&entry.key)),
                            ("detail".into(), string(&entry.detail)),
                        ])
                    })
                    .collect(),
            ),
        )
    }
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Rejected => "Rejected",
        Status::Unavailable => "Unavailable",
        Status::Unresolved => "Unresolved",
        Status::Qualified => unreachable!("qualification is not a failure"),
    }
}

impl From<&str> for Failure {
    fn from(detail: &str) -> Self {
        Self::one(Status::Rejected, "candidate_request", detail)
    }
}

impl From<String> for Failure {
    fn from(detail: String) -> Self {
        Self::one(Status::Rejected, "candidate_request", detail)
    }
}

impl From<Vec<identity_representation::Finding>> for Failure {
    fn from(findings: Vec<identity_representation::Finding>) -> Self {
        Self(
            findings
                .into_iter()
                .map(|finding| Diagnostic {
                    status: if finding.status == identity_representation::Status::Rejected {
                        Status::Rejected
                    } else {
                        Status::Unavailable
                    },
                    key: finding.key,
                    detail: finding.detail,
                })
                .collect(),
        )
    }
}
