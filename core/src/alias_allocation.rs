//! Private allocation planning for one qualified consumer namespace.
//!
//! Both inventories use an independently qualified consumer namespace. The
//! caller must select the admitted revision through competent authority. The
//! planner consumes its aliases without treating working status as an approval.

use crate::authoring_construction_basis_v11::is_uuid_v7;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ALIAS: u64 = (1 << 53) - 1;

// Built-in numeric sequences from qualified source types. Symbolic aliases
// and consumer-defined CEC families have separately governed qualifications.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Family {
    LogicalAdr,
    VisionAdr,
    PhysicalSystemAdr,
    PhysicalComponentAdr,
    Decision,
    Invariant,
    NormativeProposition,
    Capability,
    Boundary,
    Contract,
    Gap,
    System,
    SystemBoundary,
    Component,
    Interface,
    DataFlow,
    ImplementationDecision,
}

impl Family {
    pub(crate) const FAMILIES: [Self; 17] = [
        Self::LogicalAdr,
        Self::VisionAdr,
        Self::PhysicalSystemAdr,
        Self::PhysicalComponentAdr,
        Self::Decision,
        Self::Invariant,
        Self::NormativeProposition,
        Self::Capability,
        Self::Boundary,
        Self::Contract,
        Self::Gap,
        Self::System,
        Self::SystemBoundary,
        Self::Component,
        Self::Interface,
        Self::DataFlow,
        Self::ImplementationDecision,
    ];

    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::LogicalAdr => "ADR-L",
            Self::VisionAdr => "ADR-V",
            Self::PhysicalSystemAdr => "ADR-PS",
            Self::PhysicalComponentAdr => "ADR-PC",
            Self::Decision => "DEC",
            Self::Invariant => "INV",
            Self::NormativeProposition => "NP",
            Self::Capability => "CAP",
            Self::Boundary => "BOUND",
            Self::Contract => "CONTRACT",
            Self::Gap => "GAP",
            Self::System => "SYS",
            Self::SystemBoundary => "SYSBOUND",
            Self::Component => "COMP",
            Self::Interface => "IFACE",
            Self::DataFlow => "FLOW",
            Self::ImplementationDecision => "IMPL",
        }
    }

    pub(crate) fn of_unit(ty: &str, alias: &str) -> Option<Self> {
        Some(match ty {
            "adr/logical" if alias.starts_with("ADR-V-") => Self::VisionAdr,
            "adr/logical" => Self::LogicalAdr,
            "adr/physical-system" => Self::PhysicalSystemAdr,
            "adr/physical-component" => Self::PhysicalComponentAdr,
            "entity/decision" => Self::Decision,
            "entity/invariant" => Self::Invariant,
            "entity/normative_proposition" => Self::NormativeProposition,
            "entity/capability" => Self::Capability,
            "entity/boundary" => Self::Boundary,
            "entity/contract" => Self::Contract,
            "entity/gap" => Self::Gap,
            "entity/system" => Self::System,
            "entity/system_boundary" => Self::SystemBoundary,
            "entity/component" => Self::Component,
            "entity/interface" => Self::Interface,
            "entity/data_flow" => Self::DataFlow,
            "entity/implementation_decision" => Self::ImplementationDecision,
            _ => return None,
        })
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
}

/// Alias from the separately selected admitted revision, not a working claim.
pub(crate) struct AdmittedAlias<'a> {
    pub(crate) family: Family,
    pub(crate) id: &'a str,
    pub(crate) alias: &'a str,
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
    InvalidAdmittedAlias(&'a str),
    AdmittedFamilyMismatch(&'a str),
    AmbiguousAlias(Family, u64),
    InvalidWatermark(Family),
    Exhausted(Family),
}

pub(crate) fn reconcile<'a>(
    claims: &[Claim<'a>],
    admitted: &[AdmittedAlias<'a>],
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

    let mut admitted_by_id = BTreeMap::new();
    let mut reservations = BTreeMap::new();
    for incumbent in admitted {
        if !is_uuid_v7(incumbent.id) {
            return Err(Conflict::InvalidIdentity(incumbent.id));
        }
        if admitted_by_id.insert(incumbent.id, incumbent).is_some() {
            return Err(Conflict::DuplicateIdentity(incumbent.id));
        }
        let value = incumbent
            .family
            .number(incumbent.alias)
            .ok_or(Conflict::InvalidAdmittedAlias(incumbent.id))?;
        if reservations
            .insert((incumbent.family, value), incumbent.id)
            .is_some()
        {
            return Err(Conflict::AmbiguousAlias(incumbent.family, value));
        }
        let watermark = watermarks.entry(incumbent.family).or_default();
        *watermark = (*watermark).max(value);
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
        let observed = claim.alias.and_then(|alias| claim.family.number(alias));
        if let Some(value) = observed {
            *watermark = (*watermark).max(value);
        }
        if let Some(incumbent) = admitted_by_id.get(claim.id) {
            if incumbent.family != claim.family {
                return Err(Conflict::AdmittedFamilyMismatch(claim.id));
            }
            if claim.alias != Some(incumbent.alias) {
                defects.insert((claim.family, claim.id));
            }
        } else if let Some(value) = observed {
            occupied
                .entry((claim.family, value))
                .or_default()
                .push(claim.id);
        } else {
            defects.insert((claim.family, claim.id));
        }
    }
    for ((family, value), claimants) in occupied {
        if reservations.contains_key(&(family, value)) {
            defects.extend(claimants.into_iter().map(|id| (family, id)));
        } else if claimants.len() > 1 {
            return Err(Conflict::AmbiguousAlias(family, value));
        }
    }

    let mut repairs = BTreeMap::new();
    if mode == Mode::PlanRepair {
        for &(family, id) in &defects {
            if let Some(incumbent) = admitted_by_id.get(id) {
                repairs.insert(id, incumbent.alias.to_owned());
                continue;
            }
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

    fn claim(family: Family, id: &'static str, alias: Option<&'static str>) -> Claim<'static> {
        Claim { family, id, alias }
    }

    #[test]
    fn policies_reconcile_per_family_and_recover_a_missing_register() {
        use Family::*;
        let claims = [
            claim(LogicalAdr, A, Some("ADR-L-9999")),
            claim(LogicalAdr, B, None),
            claim(Decision, C, Some("DEC-9000")),
        ];
        let retained = Watermarks::from([(LogicalAdr, 15_000), (Decision, 12), (Gap, 20)]);
        let inventory = reconcile(
            &claims,
            &[],
            Some(&retained),
            Policy::default(),
            Mode::PlanRepair,
        )
        .unwrap();
        let observed = reconcile(
            &claims,
            &[],
            Some(&retained),
            Policy::Observed,
            Mode::PlanRepair,
        )
        .unwrap();
        let recovered = reconcile(&claims, &[], None, Policy::Inventory, Mode::PlanRepair).unwrap();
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
        let check = reconcile(
            &claims,
            &[],
            Some(&retained),
            Policy::Inventory,
            Mode::Check,
        )
        .unwrap();
        assert_eq!(check.defects, [B]);
        assert!(check.repairs.is_empty());
        assert_eq!(check.watermarks[&LogicalAdr], 15_000);
        assert_eq!(retained[&LogicalAdr], 15_000);
        let repaired = [
            claim(LogicalAdr, A, Some("ADR-L-9999")),
            claim(LogicalAdr, B, Some("ADR-L-15001")),
            claim(Decision, C, Some("DEC-9000")),
        ];
        let repeated = reconcile(
            &repaired,
            &[],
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
            claim(Decision, C, Some("DEC-10000\n")),
            claim(Decision, B, Some("DEC-9999")),
            claim(Decision, A, Some("DEC-9999")),
        ];
        let admitted = [AdmittedAlias {
            family: Decision,
            id: A,
            alias: "DEC-9999",
        }];
        let first = reconcile(
            &claims,
            &admitted,
            None,
            Policy::Inventory,
            Mode::PlanRepair,
        )
        .unwrap();
        claims.reverse();
        assert_eq!(
            first,
            reconcile(
                &claims,
                &admitted,
                None,
                Policy::Inventory,
                Mode::PlanRepair
            )
            .unwrap()
        );
        assert_eq!(
            first.repairs,
            BTreeMap::from([(B, "DEC-10000".into()), (C, "DEC-10001".into())])
        );
        assert_eq!(
            reconcile(&claims, &[], None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::AmbiguousAlias(Decision, 9999))
        );
        let competing = [
            AdmittedAlias {
                family: Decision,
                id: A,
                alias: "DEC-9999",
            },
            AdmittedAlias {
                family: Decision,
                id: B,
                alias: "DEC-9999",
            },
        ];
        assert_eq!(
            reconcile(
                &claims,
                &competing,
                None,
                Policy::Inventory,
                Mode::PlanRepair
            ),
            Err(Conflict::AmbiguousAlias(Decision, 9999))
        );
        claims[1].id = A;
        assert_eq!(
            reconcile(
                &claims,
                &admitted,
                None,
                Policy::Inventory,
                Mode::PlanRepair
            ),
            Err(Conflict::DuplicateIdentity(A))
        );
    }

    #[test]
    fn retains_admitted_aliases_even_when_working_revisions_omit_or_change_them() {
        use Family::Decision;
        let admitted = [AdmittedAlias {
            family: Decision,
            id: A,
            alias: "DEC-9999",
        }];
        for alias in [None, Some("DEC-0001"), Some("DEC-12000"), Some("DEC-09999")] {
            let claims = [
                claim(Decision, A, alias),
                claim(Decision, B, Some("DEC-9999")),
            ];
            let check = reconcile(&claims, &admitted, None, Policy::Observed, Mode::Check).unwrap();
            assert_eq!(check.defects, [A, B]);
            assert!(check.repairs.is_empty());
            let repair =
                reconcile(&claims, &admitted, None, Policy::Observed, Mode::PlanRepair).unwrap();
            assert_eq!(repair.repairs[A], "DEC-9999");
            assert_eq!(
                repair.repairs[B],
                if alias == Some("DEC-12000") {
                    "DEC-12001"
                } else {
                    "DEC-10000"
                }
            );
        }
        let absent = reconcile(
            &[claim(Decision, B, Some("DEC-9999"))],
            &admitted,
            None,
            Policy::Observed,
            Mode::PlanRepair,
        )
        .unwrap();
        assert_eq!(absent.repairs, BTreeMap::from([(B, "DEC-10000".into())]));
        assert_eq!(admitted[0].alias, "DEC-9999");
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
            claim(Invariant, A, Some("INV-9007199254740991")),
            claim(Invariant, B, None),
        ];
        assert_eq!(
            reconcile(&claims, &[], None, Policy::Inventory, Mode::PlanRepair),
            Err(Conflict::Exhausted(Invariant))
        );
        let missing = [claim(Gap, A, None)];
        let first = reconcile(&missing, &[], None, Policy::Inventory, Mode::PlanRepair).unwrap();
        assert_eq!(first.repairs, BTreeMap::from([(A, "GAP-0001".into())]));
        assert_eq!(
            reconcile(
                &[],
                &[],
                Some(&Watermarks::from([(Invariant, MAX_ALIAS + 1)])),
                Policy::Inventory,
                Mode::Check
            ),
            Err(Conflict::InvalidWatermark(Invariant))
        );
    }
}
