//! `MEDUI-PROFILE-EVIDENCE` version 1, rules E01 to E03 of the shared contract's
//! `spec/profiles.md`: when a set of observation rows discharges a set of obligations. Pure list
//! logic, with no I/O and no serialization.

/// The outcome of one observation row (E03). Only `Pass` discharges an obligation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum RowOutcome {
    Pass,
    Fail,
    Unsupported,
    NotRun,
    MissingBaseline,
}

/// The outcome of a whole obligation set.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Aggregate {
    Pass,
    Fail,
    NotRun,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Producer {
    pub name: String,
    pub version: String,
    pub source: String,
}

/// A versioned name: the `profile` and the `check` of an identity.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Versioned {
    pub id: String,
    pub version: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Asset {
    pub id: String,
    pub digest: String,
}

/// The full identity of an obligation or a row (E01): the members of `$defs/identity` in the
/// contract's `schemas/evidence.schema.json`. Equality is field-wise.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Identity {
    pub contract: String,
    pub producer: Producer,
    pub profile: Versioned,
    pub artifact: String,
    /// Strictly ascending by `id` in byte order.
    pub assets: Vec<Asset>,
    pub screen: String,
    pub node: String,
    /// `None` for a locale-free observation.
    pub locale: Option<String>,
    /// A SHA-256, or `static`.
    pub scenario: String,
    pub capture: String,
    pub frame: u64,
    pub check: Versioned,
    pub backend: String,
    pub configuration: String,
}

impl Identity {
    /// Whether the values satisfy `$defs/identity` and the asset ordering rule. The members and
    /// their types are already fixed by the struct.
    pub fn is_well_formed(&self) -> bool {
        let named = [
            &self.producer.name,
            &self.producer.version,
            &self.screen,
            &self.node,
            &self.capture,
            &self.backend,
        ];
        is_hex(&self.contract, 40)
            && is_hex(&self.producer.source, 40)
            && self.profile.id == "MEDUI-PROFILE-RENDERED"
            && self.profile.version == 1
            && is_hex(&self.artifact, 64)
            && self
                .assets
                .iter()
                .all(|asset| is_asset_id(&asset.id) && is_hex(&asset.digest, 64))
            // Strictness also excludes a duplicate id.
            && self.assets.windows(2).all(|pair| pair[0].id < pair[1].id)
            && named.iter().all(|value| !value.is_empty())
            && self.locale.as_ref().is_none_or(|locale| !locale.is_empty())
            && (self.scenario == "static" || is_hex(&self.scenario, 64))
            && matches!(
                self.check.id.as_str(),
                "extent-equality" | "ink-containment" | "tint-composition" | "rgba8-sha256"
            )
            && self.check.version == 1
            && is_hex(&self.configuration, 64)
    }
}

/// One observation: what was observed, and how it came out.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Row {
    pub identity: Identity,
    pub outcome: RowOutcome,
}

/// Aggregates `rows` against `obligations`, which the caller derives before any report exists
/// (E02), never from the rows.
///
/// No obligations and no rows is `NotRun`. A malformed identity, or anything other than exactly
/// one row for each obligation and one obligation for each row, is `Fail`. Otherwise the result
/// is `Pass` only if every row passed.
pub fn aggregate_evidence(obligations: &[Identity], rows: &[Row]) -> Aggregate {
    if obligations.is_empty() && rows.is_empty() {
        return Aggregate::NotRun;
    }
    let well_formed = obligations.iter().all(Identity::is_well_formed)
        && rows.iter().all(|row| row.identity.is_well_formed());
    let one_to_one = obligations.len() == rows.len()
        && obligations
            .iter()
            .all(|obligation| rows.iter().filter(|row| row.identity == *obligation).count() == 1)
        && rows.iter().all(|row| {
            obligations
                .iter()
                .filter(|obligation| row.identity == **obligation)
                .count()
                == 1
        });
    if well_formed && one_to_one && rows.iter().all(|row| row.outcome == RowOutcome::Pass) {
        Aggregate::Pass
    } else {
        Aggregate::Fail
    }
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `^[a-z0-9][a-z0-9./_-]*$`.
fn is_asset_id(value: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    value.bytes().next().is_some_and(plain)
        && value
            .bytes()
            .all(|b| plain(b) || matches!(b, b'.' | b'/' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(node: &str) -> Identity {
        let asset = |id: &str| Asset {
            id: id.to_string(),
            digest: "d".repeat(64),
        };
        let versioned = |id: &str| Versioned {
            id: id.to_string(),
            version: 1,
        };
        Identity {
            contract: "a".repeat(40),
            producer: Producer {
                name: "fixture".to_string(),
                version: "1".to_string(),
                source: "b".repeat(40),
            },
            profile: versioned("MEDUI-PROFILE-RENDERED"),
            artifact: "c".repeat(64),
            assets: vec![asset("font/main"), asset("image/ui")],
            screen: "screen".to_string(),
            node: node.to_string(),
            locale: None,
            scenario: "static".to_string(),
            capture: "capture".to_string(),
            frame: 0,
            check: versioned("extent-equality"),
            backend: "synthetic".to_string(),
            configuration: "e".repeat(64),
        }
    }

    fn passed(node: &str) -> Row {
        Row {
            identity: identity(node),
            outcome: RowOutcome::Pass,
        }
    }

    #[test]
    fn an_exact_passing_set_passes_in_any_order() {
        let obligations = [identity("a"), identity("b")];
        let rows = [passed("b"), passed("a")];
        assert_eq!(aggregate_evidence(&obligations, &rows), Aggregate::Pass);
    }

    #[test]
    fn nothing_required_and_nothing_observed_is_not_run() {
        assert_eq!(aggregate_evidence(&[], &[]), Aggregate::NotRun);
    }

    #[test]
    fn an_inexact_set_fails() {
        let obligations = [identity("a"), identity("b")];
        let cases: [(&str, Vec<Row>); 4] = [
            ("duplicated row", vec![passed("a"), passed("a")]),
            ("surplus row", vec![passed("a"), passed("b"), passed("c")]),
            ("missing row", vec![passed("a")]),
            ("unexpected row", vec![passed("a"), passed("c")]),
        ];
        for (name, rows) in cases {
            assert_eq!(aggregate_evidence(&obligations, &rows), Aggregate::Fail, "{name}");
        }
        let duplicated = [identity("a"), identity("a")];
        let rows = [passed("a"), passed("a")];
        assert_eq!(aggregate_evidence(&duplicated, &rows), Aggregate::Fail);
        assert_eq!(aggregate_evidence(&[], &[passed("a")]), Aggregate::Fail);
        assert_eq!(aggregate_evidence(&obligations, &[]), Aggregate::Fail);
    }

    #[test]
    fn only_pass_discharges_an_obligation() {
        for outcome in [
            RowOutcome::Fail,
            RowOutcome::Unsupported,
            RowOutcome::NotRun,
            RowOutcome::MissingBaseline,
        ] {
            let mut row = passed("a");
            row.outcome = outcome;
            assert_eq!(
                aggregate_evidence(&[identity("a")], &[row]),
                Aggregate::Fail,
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn a_malformed_identity_fails_even_when_it_matches() {
        let changes: [(&str, fn(&mut Identity)); 12] = [
            ("unsorted assets", |i| i.assets.reverse()),
            ("duplicate asset", |i| i.assets[1] = i.assets[0].clone()),
            ("asset id", |i| i.assets[0].id = "Font".to_string()),
            ("asset id start", |i| i.assets[0].id = "/font".to_string()),
            ("uppercase hex", |i| i.artifact = "C".repeat(64)),
            ("short contract", |i| i.contract.truncate(39)),
            ("empty node", |i| i.node.clear()),
            ("empty locale", |i| i.locale = Some(String::new())),
            ("scenario", |i| i.scenario = "dynamic".to_string()),
            ("profile", |i| i.profile.id = "MEDUI-PROFILE-PIXELS".to_string()),
            ("check", |i| i.check.id = "color_hash".to_string()),
            ("check version", |i| i.check.version = 2),
        ];
        for (name, change) in changes {
            let mut row = passed("a");
            change(&mut row.identity);
            assert!(!row.identity.is_well_formed(), "{name}");
            let obligations = [row.identity.clone()];
            assert_eq!(aggregate_evidence(&obligations, &[row]), Aggregate::Fail, "{name}");
        }
    }
}
