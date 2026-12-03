//! Derives the `{ obligations, rows }` envelope of the shared `schemas/evidence.schema.json` from a
//! verification run. Obligations come from the compiled screen, its golden references and the
//! captures the run is to make; rows come from what the checks reported. The two are built
//! separately and must pair one-to-one, so a check that did not run is never silently dropped.

use std::fmt;

use trustsc_ui::{CompiledScreenPackage, CvCheckKind};

use crate::evidence::{Asset, Identity, Producer, Row, RowOutcome, Versioned};
use crate::report::{field, int_value, render_array, render_object, str_value};
use crate::{CandidateProfile, CheckKind, CheckOutcome, canonical_rendered_check_for, painted};

/// The `artifact` of every identity until the compiled screen has a package digest (#88). It is
/// not the digest of anything: an envelope carrying it does not identify the screen it observed.
pub const SCREEN_DIGEST_PLACEHOLDER: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// What every identity of one run shares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunIdentity {
    pub contract: String,
    pub producer: Producer,
    pub artifact: String,
    /// In any order, possibly repeating an `{ id, digest }` pair.
    pub assets: Vec<Asset>,
    pub backend: String,
    pub configuration: String,
}

/// One frame a run is to capture and check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedCapture {
    pub locale: String,
    /// The scenario script's SHA-256, or `None` for the base capture.
    pub scenario: Option<String>,
    pub capture: String,
}

/// What one check reported on one capture.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub capture: PlannedCapture,
    pub node: String,
    /// The report's check `kind`.
    pub check: String,
    pub outcome: CheckOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedEvidence {
    pub obligations: Vec<Identity>,
    pub rows: Vec<Row>,
    /// Observations of checks with no shared mapping, left out of the envelope.
    pub excluded: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvidenceError {
    /// The run captured or observed nothing.
    NothingRendered,
    UnknownCheck(String),
    /// No check of this screen maps to a shared rule.
    NoMappableObligation,
    /// Obligations and rows are not a one-to-one set. Names the first unpaired node.
    Unpaired { node: String },
    /// An identity does not satisfy the shared schema. Names its node.
    MalformedIdentity { node: String },
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingRendered => write!(f, "the run rendered nothing"),
            Self::UnknownCheck(name) => write!(f, "unknown check name {name:?}"),
            Self::NoMappableObligation => {
                write!(f, "no obligation of this screen maps to a shared rule")
            }
            Self::Unpaired { node } => {
                write!(f, "obligations and rows do not pair one-to-one (node {node})")
            }
            Self::MalformedIdentity { node } => write!(
                f,
                "malformed identity (node {node}): check the build commit, contract commit and asset ids"
            ),
        }
    }
}

impl std::error::Error for EvidenceError {}

/// Derives the envelope. `planned` is what the run set out to capture, `observations` what its
/// checks reported.
pub fn derive_evidence(
    screen: &CompiledScreenPackage,
    run: &RunIdentity,
    planned: &[PlannedCapture],
    observations: &[Observation],
) -> Result<DerivedEvidence, EvidenceError> {
    if planned.is_empty() || observations.is_empty() {
        return Err(EvidenceError::NothingRendered);
    }

    let mut assets = run.assets.clone();
    assets.sort_by(|a, b| (&a.id, &a.digest).cmp(&(&b.id, &b.digest)));
    // An id with two digests survives, and fails `is_well_formed`.
    assets.dedup();
    let identity = |capture: &PlannedCapture, node: &str, candidate: CandidateProfile| Identity {
        contract: run.contract.clone(),
        producer: run.producer.clone(),
        profile: Versioned {
            id: candidate.profile.id.to_string(),
            version: u64::from(candidate.profile.version),
        },
        artifact: run.artifact.clone(),
        assets: assets.clone(),
        screen: screen.screen_id.to_string(),
        node: node.to_string(),
        locale: Some(capture.locale.clone()),
        scenario: capture.scenario.clone().unwrap_or_else(|| "static".to_string()),
        capture: capture.capture.clone(),
        // Each capture is one rendered frame; the capture name tells them apart.
        frame: 0,
        check: Versioned {
            id: candidate.check.id.to_string(),
            version: u64::from(candidate.check.version),
        },
        backend: run.backend.clone(),
        configuration: run.configuration.clone(),
    };

    // A mapping added for another check without its applicability here leaves that check's rows
    // unpaired, which is refused.
    let mut obligations = Vec::new();
    if let Some(candidate) =
        canonical_rendered_check_for(CheckKind::TintComposition.observation_profile())
    {
        for capture in planned {
            for entry in screen.golden_references {
                let applies = entry.cv_checks.contains(&CvCheckKind::ColorHash)
                    && screen
                        .find_node(entry.node_id)
                        .is_some_and(|node| painted::tint_composites(&node.kind).is_some());
                if applies {
                    obligations.push(identity(capture, entry.node_id, candidate));
                }
            }
        }
    }

    let mut rows = Vec::new();
    let mut excluded = 0;
    for observation in observations {
        let kind = CheckKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == observation.check)
            .ok_or_else(|| EvidenceError::UnknownCheck(observation.check.clone()))?;
        let Some(candidate) = canonical_rendered_check_for(kind.observation_profile()) else {
            excluded += 1;
            continue;
        };
        rows.push(Row {
            identity: identity(&observation.capture, &observation.node, candidate),
            outcome: match observation.outcome {
                CheckOutcome::Pass => RowOutcome::Pass,
                CheckOutcome::NoBaseline => RowOutcome::MissingBaseline,
                CheckOutcome::Fail => RowOutcome::Fail,
            },
        });
    }

    if obligations.is_empty() && rows.is_empty() {
        return Err(EvidenceError::NoMappableObligation);
    }
    let unpaired = obligations
        .iter()
        .chain(rows.iter().map(|row| &row.identity))
        .find(|identity| {
            obligations.iter().filter(|other| other == identity).count() != 1
                || rows.iter().filter(|row| row.identity == **identity).count() != 1
        });
    if let Some(identity) = unpaired {
        return Err(EvidenceError::Unpaired { node: identity.node.clone() });
    }
    if let Some(identity) = obligations.iter().find(|identity| !identity.is_well_formed()) {
        return Err(EvidenceError::MalformedIdentity { node: identity.node.clone() });
    }

    Ok(DerivedEvidence { obligations, rows, excluded })
}

fn row_outcome_str(outcome: RowOutcome) -> &'static str {
    match outcome {
        RowOutcome::Pass => "pass",
        RowOutcome::Fail => "fail",
        RowOutcome::Unsupported => "unsupported",
        RowOutcome::NotRun => "not-run",
        RowOutcome::MissingBaseline => "missing-baseline",
    }
}

fn versioned_value(level: usize, value: &Versioned) -> String {
    render_object(
        level,
        vec![
            field(level + 1, "id", str_value(&value.id)),
            field(level + 1, "version", int_value(value.version)),
        ],
    )
}

fn identity_value(level: usize, identity: &Identity) -> String {
    let inner = level + 1;
    let producer = render_object(
        inner,
        vec![
            field(inner + 1, "name", str_value(&identity.producer.name)),
            field(inner + 1, "version", str_value(&identity.producer.version)),
            field(inner + 1, "source", str_value(&identity.producer.source)),
        ],
    );
    let assets = identity
        .assets
        .iter()
        .map(|asset| {
            render_object(
                inner + 1,
                vec![
                    field(inner + 2, "id", str_value(&asset.id)),
                    field(inner + 2, "digest", str_value(&asset.digest)),
                ],
            )
        })
        .collect();
    let locale = match &identity.locale {
        Some(locale) => str_value(locale),
        None => "null".to_string(),
    };
    render_object(
        level,
        vec![
            field(inner, "contract", str_value(&identity.contract)),
            field(inner, "producer", producer),
            field(inner, "profile", versioned_value(inner, &identity.profile)),
            field(inner, "artifact", str_value(&identity.artifact)),
            field(inner, "assets", render_array(inner, assets)),
            field(inner, "screen", str_value(&identity.screen)),
            field(inner, "node", str_value(&identity.node)),
            field(inner, "locale", locale),
            field(inner, "scenario", str_value(&identity.scenario)),
            field(inner, "capture", str_value(&identity.capture)),
            field(inner, "frame", int_value(identity.frame)),
            field(inner, "check", versioned_value(inner, &identity.check)),
            field(inner, "backend", str_value(&identity.backend)),
            field(inner, "configuration", str_value(&identity.configuration)),
        ],
    )
}

/// Renders the envelope as JSON, with a trailing newline.
pub fn emit_evidence_json(evidence: &DerivedEvidence) -> String {
    let obligations = evidence
        .obligations
        .iter()
        .map(|identity| identity_value(2, identity))
        .collect();
    let rows = evidence
        .rows
        .iter()
        .map(|row| {
            render_object(
                2,
                vec![
                    field(3, "identity", identity_value(3, &row.identity)),
                    field(3, "outcome", str_value(row_outcome_str(row.outcome))),
                ],
            )
        })
        .collect();
    let mut json = render_object(
        0,
        vec![
            field(1, "obligations", render_array(1, obligations)),
            field(1, "rows", render_array(1, rows)),
        ],
    );
    json.push('\n');
    json
}

#[cfg(test)]
mod tests;
