//! The versioned identity of each local check and its relation to the shared rendered rules
//! (ADR-026). A published `(id, version)` pair is immutable.

use crate::CheckKind;

/// A versioned name: a local observation profile, or a shared profile or check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationProfile {
    pub id: &'static str,
    pub version: u32,
}

/// The shared rule a local profile computes, as `candidate_profile` records it. A candidate is
/// not a claim of support for that profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CandidateProfile {
    pub profile: ObservationProfile,
    pub check: ObservationProfile,
}

const fn version_1(id: &'static str) -> ObservationProfile {
    ObservationProfile { id, version: 1 }
}

/// The one mapping of local profiles to shared rules (ADR-026 §3 and §7). It is keyed on the whole
/// `(id, version)` pair, so a later version never inherits an earlier one's mapping.
pub fn canonical_rendered_check_for(profile: ObservationProfile) -> Option<CandidateProfile> {
    match (profile.id, profile.version) {
        ("trustsc.local/tint-composition", 1) => Some(CandidateProfile {
            profile: version_1("MEDUI-PROFILE-RENDERED"),
            check: version_1("tint-composition"),
        }),
        _ => None,
    }
}

impl CheckKind {
    /// Every check of a frame; the two scenario obligations are not observations of one.
    pub(crate) const ALL: [CheckKind; 9] = [
        CheckKind::GoldenBounds,
        CheckKind::ChromeColor,
        CheckKind::TextPresence,
        CheckKind::InkContainment,
        CheckKind::TextContrast,
        CheckKind::ColorHash,
        CheckKind::ExtentEquality,
        CheckKind::TintComposition,
        CheckKind::RegionPainted,
    ];

    /// The profile of the arithmetic this build runs for the check.
    pub fn observation_profile(&self) -> ObservationProfile {
        let version = match self {
            CheckKind::GoldenBounds
            | CheckKind::ChromeColor
            | CheckKind::TextPresence
            | CheckKind::InkContainment => 2,
            _ => 1,
        };
        let id = match self {
            CheckKind::GoldenBounds => "trustsc.local/ink-in-bounds",
            CheckKind::ChromeColor => "trustsc.local/chrome-colour",
            CheckKind::TextPresence => "trustsc.local/glyph-area-coverage",
            CheckKind::InkContainment => "trustsc.local/ink-containment",
            CheckKind::TextContrast => "trustsc.local/text-contrast",
            CheckKind::ColorHash => "trustsc.local/raw-image-digest",
            CheckKind::ExtentEquality => "trustsc.local/extent-equality",
            CheckKind::TintComposition => "trustsc.local/tint-composition",
            CheckKind::RegionPainted => "trustsc.local/region-painted",
            CheckKind::ScenarioBinding => "trustsc.local/scenario-binding",
            CheckKind::ScenarioCapture => "trustsc.local/scenario-capture",
        };
        ObservationProfile { version, ..version_1(id) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tint_composition_has_a_candidate() {
        let mapped: Vec<CheckKind> = CheckKind::ALL
            .into_iter()
            .filter(|kind| canonical_rendered_check_for(kind.observation_profile()).is_some())
            .collect();
        assert_eq!(mapped, [CheckKind::TintComposition]);
    }

    #[test]
    fn a_later_version_inherits_no_mapping() {
        let mut profile = CheckKind::TintComposition.observation_profile();
        profile.version = 2;
        assert_eq!(canonical_rendered_check_for(profile), None);
    }

    /// ADR-026 §1: a published pair never changes meaning, so this table only moves with an
    /// amendment.
    #[test]
    fn every_check_names_its_published_version() {
        let published = CheckKind::ALL.map(|kind| {
            let profile = kind.observation_profile();
            (profile.id.trim_start_matches("trustsc.local/"), profile.version)
        });
        assert_eq!(
            published,
            [
                ("ink-in-bounds", 2),
                ("chrome-colour", 2),
                ("glyph-area-coverage", 2),
                ("ink-containment", 2),
                ("text-contrast", 1),
                ("raw-image-digest", 1),
                ("extent-equality", 1),
                ("tint-composition", 1),
                ("region-painted", 1),
            ]
        );
    }

    #[test]
    fn identities_are_distinct() {
        for (index, kind) in CheckKind::ALL.iter().enumerate() {
            for other in &CheckKind::ALL[index + 1..] {
                assert_ne!(kind.observation_profile(), other.observation_profile());
                assert_ne!(kind.as_str(), other.as_str());
            }
        }
    }
}
