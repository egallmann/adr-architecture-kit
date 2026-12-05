//! Private allocation planning for one qualified consumer namespace.
//!
//! The source adapter must establish each sequence and any admitted incumbent
//! independently. This planner never reads or writes files, changes canonical
//! identity, or treats a document's status as evidence of admission.

use crate::authoring_construction_basis_v11::is_uuid_v7;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ALIAS: u64 = (1 << 53) - 1;

// These are the numeric sequences exercised by the logical profile. Evidence
// expectations use symbolic aliases, so they do not enter this inventory.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Family {
    LogicalAdr,
    VisionAdr,
    Decision,
    Invariant,
    NormativeProposition,
    Capability,
    Boundary,
    Contract,
    Gap,
}

impl Family {
    fn prefix(self) -> &'static str {
        match self {
            Self::LogicalAdr => "ADR-L",
            Self::VisionAdr => "ADR-V",
            Self::Decision => "DEC",
            Self::Invariant => "INV",
            Self::NormativeProposition => "NP",
            Self::Capability => "CAP",
            Self::Boundary => "BOUND",
            Self::Contract => "CONTRACT",
            Self::Gap => "GAP",
        }
    }

    fn number(self, alias: &str) -> Option<u64> {
        let digits = alias.strip_prefix(self.prefix())?.strip_prefix('-')?;
        if !(4..=16).contains(&digits.len())
            || (digits.len() > 4 && digits.starts_with('0'))
            || !digits.bytes().all(|digit| digit.is_ascii_digit())
        {
            return None;
        }
        let value = digits.parse().ok()?;
        (1..=MAX_ALIAS).contains(&value).then_some(value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Policy {
    #[default]
    Inventory,
    Observed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Check,
    PlanRepair,
}

pub(crate) struct Claim<'a> {
    pub(crate) family: Family,
    pub(crate) id: &'a str,
    pub(crate) alias: Option<&'a str>,
    pub(crate) admitted_incumbent: bool,
}

pub(crate) type Watermarks = BTreeMap<Family, u64>;

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Plan<'a> {
    pub(crate) watermarks: Watermarks,
    pub(crate) register_missing: bool,
    pub(crate) defects: Vec<&'a str>,
    pub(crate) repairs: BTreeMap<&'a str, String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Conflict<'a> {
    InvalidIdentity(&'a str),
    DuplicateIdentity(&'a str),
    AmbiguousAlias(Family, u64),
    InvalidWatermark(Family),
    Exhausted(Family),
}

pub(crate) fn reconcile<'a>(
    claims: &[Claim<'a>],
    retained: Option<&Watermarks>,
    policy: Policy,
    mode: Mode,
) -> Result<Plan<'a>, Conflict<'a>> {
    let mut watermarks = match (policy, retained) {
        (Policy::Inventory, Some(register)) => register.clone(),
        _ => Watermarks::new(),
    };
    if let Some((&family, _)) = watermarks.iter().find(|(_, number)| **number > MAX_ALIAS) {
        return Err(Conflict::InvalidWatermark(family));
    }

    let mut identities = BTreeSet::new();
    let mut occupied: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut defects = BTreeSet::new();
    for claim in claims {
        if !is_uuid_v7(claim.id) {
            return Err(Conflict::InvalidIdentity(claim.id));
        }
        // The adapter provides the definition inventory for one namespace.
        // References and alternate occurrences of a definition are separate.
        if !identities.insert(claim.id) {
            return Err(Conflict::DuplicateIdentity(claim.id));
        }
        let watermark = watermarks.entry(claim.family).or_default();
        if let Some(value) = claim.alias.and_then(|alias| claim.family.number(alias)) {
            *watermark = (*watermark).max(value);
            occupied
                .entry((claim.family, value))
                .or_default()
                .push(claim);
        } else {
            defects.insert((claim.family, claim.id));
        }
    }
    for ((family, value), claimants) in occupied {
        if claimants.len() == 1 {
            continue;
        }
        let incumbents: Vec<_> = claimants
            .iter()
            .filter(|claim| claim.admitted_incumbent)
            .collect();
        let [incumbent] = incumbents.as_slice() else {
            return Err(Conflict::AmbiguousAlias(family, value));
        };
        defects.extend(
            claimants
                .iter()
                .filter(|claim| claim.id != incumbent.id)
                .map(|claim| (family, claim.id)),
        );
    }

    let mut repairs = BTreeMap::new();
    if mode == Mode::PlanRepair {
        for &(family, id) in &defects {
            let watermark = watermarks
                .get_mut(&family)
                .expect("each defect has a sequence");
            if *watermark == MAX_ALIAS {
                return Err(Conflict::Exhausted(family));
            }
            *watermark += 1;
            repairs.insert(id, format!("{}-{:04}", family.prefix(), *watermark));
        }
    }
    Ok(Plan {
        watermarks,
        register_missing: retained.is_none(),
        defects: defects.into_iter().map(|(_, id)| id).collect(),
        repairs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "019109a0-b1c2-7def-8a00-1122334455a1";
    const B: &str = "019109a0-b1c2-7def-8a00-1122334455a2";
    const C: &str = "019109a0-b1c2-7def-8a00-1122334455a3";

    fn claim(
        family: Family,
        id: &'static str,
        alias: Option<&'static str>,
        admitted_incumbent: bool,
    ) -> Claim<'static> {
        Claim {
            family,
            id,
            alias,
            admitted_incumbent,
        }
    }

    #[test]
    fn policies_reconcile_per_family_and_recover_a_missing_register() {
        use Family::*;
        let claims = [
            claim(LogicalAdr, A, Some("ADR-L-9999"), true),
            claim(LogicalAdr, B, None, false),
            claim(Decision, C, Some("DEC-9000"), true),
        ];
        let retained = Watermarks::from([(LogicalAdr, 15_000), (Decision, 12), (Gap, 20)]);
        let inventory = reconcile(
            &claims,
            Some(&retained),
            Policy::default(),
            Mode::PlanRepair,
        )
        .unwrap();
        let observed =
            reconcile(&claims, Some(&retained), Policy::Observed, Mode::PlanRepair).unwrap();
        let recovered = reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair).unwrap();
        assert_eq!(
            inventory.repairs,
            BTreeMap::from([(B, "ADR-L-15001".into())])
        );
        assert_eq!(
            inventory.watermarks,
            Watermarks::from([(LogicalAdr, 15_001), (Decision, 9000), (Gap, 20)])
        );
        assert_eq!(
            observed.repairs,
            BTreeMap::from([(B, "ADR-L-10000".into())])
        );
        assert_eq!(observed.watermarks, recovered.watermarks);
        assert!(recovered.register_missing);
        assert!(!observed.register_missing);
        let check = reconcile(&claims, Some(&retained), Policy::Inventory, Mode::Check).unwrap();
        assert_eq!(check.defects, [B]);
        assert!(check.repairs.is_empty());
        assert_eq!(check.watermarks[&LogicalAdr], 15_000);
        assert_eq!(retained[&LogicalAdr], 15_000);
        let repaired = [
            claim(LogicalAdr, A, Some("ADR-L-9999"), true),
            claim(LogicalAdr, B, Some("ADR-L-15001"), false),
            claim(Decision, C, Some("DEC-9000"), true),
        ];
        let repeated = reconcile(
            &repaired,
            Some(&inventory.watermarks),
            Policy::Inventory,
            Mode::PlanRepair,
        )
        .unwrap();
        assert!(repeated.repairs.is_empty());
        assert_eq!(repeated.watermarks, inventory.watermarks);
    }

    #[test]
    fn only_an_admitted_incumbent_resolves_alias_ownership() {
        use Family::Decision;
        let mut claims = [
            claim(Decision, C, Some("DEC-10000\n"), false),
            claim(Decision, B, Some("DEC-9999"), false),
            claim(Decision, A, Some("DEC-9999"), true),
        ];
        let first = reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair).unwrap();
        claims.reverse();
        assert_eq!(
            first,
            reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair).unwrap()
        );
        assert_eq!(
            first.repairs,
            BTreeMap::from([(B, "DEC-10000".into()), (C, "DEC-10001".into())])
        );
        claims[0].admitted_incumbent = false;
        assert_eq!(
            reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::AmbiguousAlias(Decision, 9999))
        );
        claims[0].admitted_incumbent = true;
        claims[1].admitted_incumbent = true;
        assert_eq!(
            reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::AmbiguousAlias(Decision, 9999))
        );
        claims[1].id = A;
        assert_eq!(
            reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::DuplicateIdentity(A))
        );
    }

    #[test]
    fn numeric_grammar_and_exhaustion_are_exact() {
        use Family::*;
        for family in [
            LogicalAdr,
            VisionAdr,
            Decision,
            Invariant,
            NormativeProposition,
            Capability,
            Boundary,
            Contract,
            Gap,
        ] {
            let alias = |digits| format!("{}-{digits}", family.prefix());
            for (digits, number) in [
                ("0001", 1),
                ("8999", 8999),
                ("9000", 9000),
                ("9999", 9999),
                ("10000", 10000),
                ("9007199254740991", MAX_ALIAS),
            ] {
                assert_eq!(family.number(&alias(digits)), Some(number));
            }
            for invalid in [
                "0000",
                "1",
                "01000",
                "１０００",
                "9007199254740992",
                "2000\n",
                "2000\r\n",
                "2000\t",
                "2000\u{2028}",
                "2000 ",
            ] {
                assert_eq!(family.number(&alias(invalid)), None);
            }
        }
        let claims = [
            claim(Invariant, A, Some("INV-9007199254740991"), true),
            claim(Invariant, B, None, false),
        ];
        assert_eq!(
            reconcile(&claims, None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::Exhausted(Invariant))
        );
        let missing = [claim(Gap, A, None, false)];
        let first = reconcile(&missing, None, Policy::Inventory, Mode::PlanRepair).unwrap();
        assert_eq!(first.repairs, BTreeMap::from([(A, "GAP-0001".into())]));
        assert_eq!(
            reconcile(
                &[],
                Some(&Watermarks::from([(Invariant, MAX_ALIAS + 1)])),
                Policy::Inventory,
                Mode::Check
            ),
            Err(Conflict::InvalidWatermark(Invariant))
        );
    }
}
