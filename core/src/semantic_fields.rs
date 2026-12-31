//! Private native-source semantic fields. Reuses the inherited field engine;
//! independent verification reads original inputs and checks inverse destinations.
use crate::architecture_interpretation_v13::{self as fields, Authority, ContextualFact, Unit};
use crate::candidate_authority::Qualification;
use crate::identity_representation::{
    self as identity, Finding, Inputs, SealedSources, Selection, Status,
};
use crate::{object, string, Json};
use std::collections::{BTreeMap, BTreeSet};

const FD: &str = "architecture-interpretation/1.3/field-dispositions-1.7-to-2.5";
const OWN: &str = "architecture-interpretation/1.3/lifecycle-ownership";
const CARRIER: &str = "architecture-interpretation/1.3/lifecycle-provenance.schema";
const FACTS: &str = "architecture-interpretation/1.3/contextual-facts";
const NM: &str = "normalized-model/2.5/schema/normalized-entity.schema";
fn get<'a>(v: &'a Json, k: &str) -> &'a Json {
    v.get(k).unwrap_or(&Json::Null)
}
fn text<'a>(v: &'a Json, k: &str) -> &'a str {
    v.get(k).and_then(Json::as_str).unwrap_or("")
}
fn array<'a>(v: &'a Json, k: &str) -> &'a [Json] {
    v.get(k)
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn at<'a>(v: &'a Json, p: &str) -> Option<&'a Json> {
    if p.is_empty() {
        return Some(v);
    }
    p.strip_prefix('/')?.split('/').try_fold(v, |v, s| {
        let s = s.replace("~1", "/").replace("~0", "~");
        match v {
            Json::Object(o) => o.get(&s),
            Json::Array(a) => s.parse::<usize>().ok().and_then(|n| a.get(n)),
            _ => None,
        }
    })
}
fn issue(status: Status, key: &str, detail: impl Into<String>) -> Vec<Finding> {
    vec![Finding {
        status,
        key: key.into(),
        detail: detail.into(),
    }]
}
fn rejected(key: &str, detail: impl Into<String>) -> Vec<Finding> {
    issue(Status::Rejected, key, detail)
}
fn unavailable(key: &str, detail: impl Into<String>) -> Vec<Finding> {
    issue(Status::Unavailable, key, detail)
}
fn from_fields(s: fields::Status) -> Status {
    if s == fields::Status::Rejected {
        Status::Rejected
    } else {
        Status::Unavailable
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Projection {
    status: Status,
    findings: Vec<Finding>,
    units: Vec<Unit>,
    representations: Option<identity::Projection>,
    authorities: Vec<crate::candidate_authority::Authority>,
    basis_digest: String,
    containment: BTreeMap<String, identity::NativeOwnership>,
}
impl Projection {
    pub(crate) fn status(&self) -> Status {
        self.status
    }
    pub(crate) fn findings(&self) -> &[Finding] {
        &self.findings
    }
    pub(crate) fn units(&self) -> &[Unit] {
        &self.units
    }
    pub(crate) fn complete_interpretation(&self) -> Status {
        Status::Unavailable
    }
    fn failure(mut findings: Vec<Finding>) -> Self {
        findings.sort();
        findings.dedup();
        Self {
            status: findings
                .first()
                .map(|f| f.status)
                .unwrap_or(Status::Unavailable),
            findings,
            units: vec![],
            representations: None,
            authorities: vec![],
            basis_digest: String::new(),
            containment: BTreeMap::new(),
        }
    }
}
struct Prepared {
    q: Qualification,
    engine: Authority,
    all: Vec<identity::Unit>,
    selected: Vec<identity::Unit>,
    basis: String,
}
fn prepare(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
) -> Result<Prepared, Vec<Finding>> {
    prepare_fields(i, s, selected, |_| false)
}

fn prepare_fields(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
    covered_relationship: impl Fn(&identity::Unit) -> bool,
) -> Result<Prepared, Vec<Finding>> {
    let (q, all, units, basis) = identity::qualified_occurrences(i, s, selected)?;
    let source_versions: std::collections::BTreeSet<_> = all
        .iter()
        .filter_map(|unit| {
            text(get(&unit.row, "source_schema"), "canonical_resource_key")
                .split('/')
                .nth(1)
        })
        .collect();
    if source_versions.len() != 1 {
        return Err(unavailable(
            FD,
            "Complete semantic projection requires one exact source selection",
        ));
    }
    let engine = Authority::from_candidate_source(&q, source_versions.first().unwrap())
        .map_err(|e| unavailable(FD, e))?;
    // Selecting a parent requires execution of every discovered child unit. A
    // membership list can never conceal omitted child semantics.
    for parent in &units {
        for child in &all {
            if child.selection.source_ref == parent.selection.source_ref
                && child
                    .selection
                    .pointer
                    .starts_with(&format!("{}/", parent.selection.pointer))
                && !units.iter().any(|u| u.selection == child.selection)
                && !covered_relationship(child)
            {
                return Err(unavailable(
                    &child.selection.semantic_type,
                    "Selected parent has an unexecuted child semantic unit",
                ));
            }
        }
    }
    Ok(Prepared {
        q,
        engine,
        all,
        selected: units,
        basis,
    })
}
fn schema_error(e: crate::schema_validation::SchemaError) -> Vec<Finding> {
    rejected(&e.path, e.message)
}
fn check_reference(p: &Prepared, r: &Json) -> Result<(), Vec<Finding>> {
    let k = text(r, "canonical_resource_key");
    let value =
        p.q.resources()
            .get(k)
            .ok_or_else(|| unavailable(k, "Missing qualified resource"))?;
    if format!(
        "sha256:{}",
        crate::authoring_construction_v12::digest(value)
    ) != text(r, "content_digest")
    {
        return Err(rejected(
            k,
            "Reference digest differs from independently qualified resource",
        ));
    }
    at(value, text(r, "schema_pointer")).ok_or_else(|| rejected(k, "Wrong exact selector"))?;
    Ok(())
}
/// Derive native declaring evidence from schema-qualified source containment,
/// never from a composition request or a caller's asserted owner.
fn context(
    p: &Prepared,
    child: &identity::Unit,
) -> Result<Option<(Json, ContextualFact, Json, identity::NativeOwnership)>, Vec<Finding>> {
    if text(&child.row, "output_branch") == "normative-proposition" {
        return Ok(None);
    }
    if child.selection.semantic_type.starts_with("adr/") {
        return Ok(None);
    }
    let ownership = identity::native_ownership(&p.q, &p.all, child)?;
    let rule = &ownership.rule;
    let declaring = p
        .all
        .iter()
        .find(|u| u.selection == ownership.declaring.selection)
        .unwrap();
    let declaring_type = &declaring.selection.semantic_type;
    let map =
        fields::qualified_schema_map(p.q.resources()).map_err(|e| unavailable("schema", e))?;
    let source = get(rule, "status_source_authority");
    check_reference(p, source)?;
    if text(source, "canonical_resource_key")
        != text(get(rule, "source_schema"), "canonical_resource_key")
        || text(source, "schema_pointer")
            != format!(
                "{}/properties/status",
                text(get(rule, "source_schema"), "schema_pointer")
            )
    {
        return Err(rejected(OWN, "Wrong declaring status source selector"));
    }
    let status_key = text(rule, "status_semantic_field_key");
    let sf = p
        .engine
        .field(declaring_type, "/status")
        .map_err(|e| unavailable(status_key, e))?;
    let selector = text(sf, "schema_selector");
    let (key, _) = crate::schema_validation::resolve_reference(
        &map,
        text(source, "canonical_resource_key"),
        selector,
    )
    .map_err(schema_error)?;
    if key != text(source, "canonical_resource_key")
        || selector.split_once('#').map(|(_, p)| p).unwrap_or("") != text(source, "schema_pointer")
        || text(sf, "semantic_field_key") != status_key
    {
        return Err(rejected(status_key, "Wrong authored status identity"));
    }
    let lifecycle = p
        .engine
        .lifecycle(declaring_type, get(&declaring.value, "status"))
        .map_err(|e| rejected(status_key, e))?;
    let (governing_version, ownership_key, carrier_key, scf) = if text(source, "version") == "1.8" {
        let rules = &p.q.resources()["architecture-interpretation/1.5/rules"];
        let reference = get(rules, "expanded_source_ownership");
        check_reference(p, reference)?;
        let authority =
            p.q.authorities()
                .iter()
                .find(|a| a.family == "architecture-interpretation")
                .ok_or_else(|| unavailable(OWN, "Missing selected candidate interpretation"))?;
        (
            authority.version.as_str(),
            text(reference, "canonical_resource_key"),
            "architecture-interpretation/1.5/expanded-lifecycle-provenance.schema",
            authority.fingerprint.as_str(),
        )
    } else {
        let inherited = &p.q.resources()["architecture-interpretation/1.3/contract"];
        (
            "1.3",
            OWN,
            CARRIER,
            text(inherited, "semanticContractFingerprint"),
        )
    };
    let carrier = fields::lifecycle_carrier_for(
        rule,
        get(&declaring.value, "id"),
        scf,
        &format!(
            "sha256:{}",
            crate::authoring_construction_v12::digest(&p.q.resources()[ownership_key])
        ),
        governing_version,
        ownership_key,
    );
    crate::schema_validation::preflight_fragment(&map, carrier_key, "")
        .map_err(|e| unavailable(carrier_key, e.message))?;
    crate::schema_validation::validate(&map, carrier_key, &carrier).map_err(schema_error)?;
    let facts = array(&p.q.resources()[FACTS], "facts");
    if facts.len() != 1 {
        return Err(rejected(FACTS, "Competing contextual facts"));
    }
    let fact = ContextualFact {
        semantic_field_key: text(&facts[0], "semantic_field_key").into(),
        semantic_identity: text(&child.value, "id").into(),
        value: carrier.clone(),
    };
    Ok(Some((carrier, fact, lifecycle, ownership)))
}

pub(crate) fn execute(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
) -> Projection {
    execute_fields(i, s, selected, |_| false)
}

pub(crate) fn execute_fields(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
    covered_relationship: impl Fn(&identity::Unit) -> bool,
) -> Projection {
    let p = match prepare_fields(i, s, selected, covered_relationship) {
        Ok(p) => p,
        Err(e) => return Projection::failure(e),
    };
    let mut findings = vec![];
    let mut units = vec![];
    let mut containment = BTreeMap::new();
    for u in &p.selected {
        let mut projected =
            fields::project_native_fields(&p.engine, &u.selection.semantic_type, &u.value);
        findings.extend(projected.findings.iter().map(|f| Finding {
            status: from_fields(f.status),
            key: f.key.clone(),
            detail: f.detail.clone(),
        }));
        if let Some(mut out) = projected.units.pop() {
            match context(&p, u) {
                Ok(Some((carrier, fact, value, ownership))) => {
                    if containment.insert(out.id.clone(), ownership).is_some() {
                        findings.extend(rejected(&out.id, "Competing containment witnesses"));
                    }
                    out.lifecycle_provenance = Some(carrier);
                    out.contextual_fact = Some(fact);
                    if out
                        .placements
                        .insert("/lifecycle_stage".into(), value)
                        .is_some()
                    {
                        findings.extend(rejected(&out.id, "Competing lifecycle producers"));
                    }
                }
                Ok(None) => {}
                Err(mut e) => findings.append(&mut e),
            }
            units.push(out);
        }
    }
    if !findings.is_empty() {
        return Projection::failure(findings);
    }
    let representations = identity::execute(i, s, selected);
    if representations.status() != Status::Executed {
        return Projection::failure(representations.findings().to_vec());
    }
    Projection {
        status: Status::Executed,
        findings,
        units,
        representations: Some(representations),
        authorities: p.q.authorities().to_vec(),
        basis_digest: p.basis,
        containment,
    }
}

fn equal_value(a: &Json, b: &Json, ordering: &str) -> bool {
    if ordering == "unordered_multiset" {
        match (a.as_array(), b.as_array()) {
            (Some(a), Some(b)) => {
                let mut a: Vec<_> = a
                    .iter()
                    .map(crate::authoring_construction_v12::canonical)
                    .collect();
                let mut b: Vec<_> = b
                    .iter()
                    .map(crate::authoring_construction_v12::canonical)
                    .collect();
                a.sort();
                b.sort();
                a == b
            }
            _ => a == b,
        }
    } else {
        a == b
    }
}
/// Inverse destination verification. Does not call execute/project_native_fields.
/// The original source enumerates required evidence; the receipt cannot choose
/// the fields, owner, disposition, output cardinality or representation rules.
pub(crate) fn verify(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
    supplied: &Projection,
) -> Projection {
    verify_fields(i, s, selected, supplied, |_| false)
}

pub(crate) fn verify_fields(
    i: Inputs<'_>,
    s: Option<&SealedSources>,
    selected: &[Selection],
    supplied: &Projection,
    covered_relationship: impl Fn(&identity::Unit) -> bool,
) -> Projection {
    let p = match prepare_fields(i, s, selected, covered_relationship) {
        Ok(p) => p,
        Err(e) => return Projection::failure(e),
    };
    // A denial can withhold output, never establish successful qualification.
    // Original-source and authority violations were independently checked above.
    // No empty failure receipt is promoted into verified semantic facts.
    if supplied.status == Status::Unavailable
        && supplied.units.is_empty()
        && supplied.representations.is_none()
        && supplied.authorities.is_empty()
        && supplied.basis_digest.is_empty()
        && supplied.containment.is_empty()
    {
        return Projection::failure(unavailable(
            "projection",
            "No executed semantic-field or representation evidence supplied",
        ));
    }
    let mut findings = vec![];
    if supplied.status != Status::Executed
        || !supplied.findings.is_empty()
        || supplied.authorities != p.q.authorities()
        || supplied.basis_digest != p.basis
        || supplied.units.len() != p.selected.len()
    {
        findings.extend(rejected(
            "projection",
            "Forged or incomplete field envelope",
        ));
    }
    match &supplied.representations {
        Some(r) => {
            let checked = identity::verify(i, s, selected, r);
            if checked.status() != Status::Verified {
                findings.extend(checked.findings().to_vec());
            }
        }
        None => findings.extend(rejected(
            "representations",
            "Missing independently verifiable representation evidence",
        )),
    }
    let catalog = &p.q.resources()[FD];
    let map = match fields::qualified_schema_map(p.q.resources()) {
        Ok(m) => m,
        Err(e) => return Projection::failure(unavailable("schema", e)),
    };
    let mut contextual_ids = BTreeSet::new();
    for original in &p.selected {
        let id = text(&original.value, "id");
        let ty = &original.selection.semantic_type;
        let matches: Vec<_> = supplied.units.iter().filter(|u| u.id == id).collect();
        let [out] = matches.as_slice() else {
            findings.extend(rejected(id, "Missing or duplicated unit"));
            continue;
        };
        let mut paths = BTreeSet::from(["/entity_type".to_owned()]);
        let mut extensions = BTreeSet::new();
        let expected_type = get(
            get(
                get(
                    &p.q.resources()["architecture-interpretation/1.3/source-mapping-1.7-to-2.5"],
                    "mappings",
                ),
                ty,
            ),
            "output",
        );
        let expanded_custom = cfg!(any(test, feature = "expanded-alias-candidate"))
            && ty == "entity/extension"
            && text(
                get(&original.row, "source_schema"),
                "canonical_resource_key",
            ) == "authoring/1.8/schema/adr-common.schema";
        let expected_type = if expanded_custom {
            get(&original.value, "entity_type")
        } else {
            expected_type
        };
        if out.semantic_type != *ty
            || out.source_qualification
                != object([
                    ("family".into(), string("authoring")),
                    (
                        "version".into(),
                        string(
                            text(
                                get(&original.row, "source_schema"),
                                "canonical_resource_key",
                            )
                            .split('/')
                            .nth(1)
                            .unwrap_or(""),
                        ),
                    ),
                    (
                        "canonical_resource_key".into(),
                        get(
                            get(&original.row, "source_schema"),
                            "canonical_resource_key",
                        )
                        .clone(),
                    ),
                    (
                        "content_digest".into(),
                        get(get(&original.row, "source_schema"), "content_digest").clone(),
                    ),
                    (
                        "schema_pointer".into(),
                        get(get(&original.row, "source_schema"), "schema_pointer").clone(),
                    ),
                ])
            || out.placements.get("/entity_type") != Some(expected_type)
        {
            findings.extend(rejected(id, "Changed type/source/identity qualification"));
        }
        let mut count = 0;
        let expanded_system = cfg!(any(test, feature = "expanded-alias-candidate"))
            && ty == "adr/physical-system"
            && text(
                get(&original.row, "source_schema"),
                "canonical_resource_key",
            ) == "authoring/1.8/schema/adr-physical-system.schema";
        for (path, value) in fields::source_fields(&original.value, expanded_system) {
            count += 1;
            let f = match p.engine.field(ty, &path) {
                Ok(f) => f,
                Err(e) => {
                    findings.extend(unavailable(&format!("{ty}#{path}"), e));
                    continue;
                }
            };
            let key = text(f, "semantic_field_key");
            let dest = get(
                get(catalog, "destination_catalog"),
                text(f, "destination_ref"),
            );
            let coverage: Vec<_> = out
                .coverage
                .iter()
                .filter(|c| c.semantic_field_key == key)
                .collect();
            if coverage.len() != 1
                || coverage[0].source_value != *value
                || coverage[0].disposition != *f
                || coverage[0].destination != *dest
            {
                findings.extend(rejected(key, "Missing, changed or duplicated field proof"));
            }
            let kind = text(dest, "kind");
            let disposition = text(f, "disposition");
            let kind = if expanded_custom && kind == "normalized_custom_extension" {
                "normalized_entity"
            } else {
                kind
            };
            match (disposition, kind) {
                ("canonical_field_placement", "normalized_entity")
                | ("direct_semantic_value", "normalized_normative_proposition") => {
                    let path = text(dest, "path");
                    paths.insert(path.into());
                    if out.placements.get(path) != Some(value) {
                        findings.extend(rejected(
                            key,
                            "Original authored value differs at governed placement",
                        ));
                    }
                    let branch = if text(&original.row, "output_branch") == "normative-proposition"
                    {
                        1
                    } else {
                        0
                    };
                    if let Err(e) = crate::schema_validation::validate_fragment(
                        &map,
                        NM,
                        &fields::normalized_placement_schema(&format!("/oneOf/{branch}"), path),
                        value,
                    ) {
                        findings.extend(schema_error(e));
                    }
                }
                ("direct_semantic_value", "semantic_extension") => {
                    extensions.insert(key.into());
                    if !out
                        .semantic_extensions
                        .get(key)
                        .map(|v| equal_value(v, value, text(f, "ordering")))
                        .unwrap_or(false)
                    {
                        findings.extend(rejected(
                            key,
                            "Missing/changed complete typed semantic extension",
                        ));
                    }
                }
                ("direct_semantic_value", "child_membership") => {
                    extensions.insert(key.into());
                    let ids = if cfg!(any(test, feature = "expanded-alias-candidate"))
                        && key == "adr/physical-system#/system"
                        && text(
                            get(&original.row, "source_schema"),
                            "canonical_resource_key",
                        ) == "authoring/1.8/schema/adr-physical-system.schema"
                        && value.as_object().is_some()
                    {
                        vec![get(value, "id").clone()]
                    } else {
                        value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|member| get(member, "id").clone())
                            .collect()
                    };
                    if !out
                        .semantic_extensions
                        .get(key)
                        .map(|v| equal_value(v, &Json::Array(ids), text(f, "ordering")))
                        .unwrap_or(false)
                    {
                        findings.extend(rejected(key, "Child identity/order/multiplicity differs"));
                    }
                }
                ("deterministic_ceremony", "no_normalized_value") => {}
                ("compatibility_projection", "compatibility_projection")
                    if expanded_system && path == "/component_topology/relationships" => {}
                // No selected source in this slice can authorize compatibility
                // endpoint resolution or an invented declared-absence rule.
                _ => findings.extend(unavailable(
                    key,
                    "Disposition prerequisites are not executable for this source branch",
                )),
            }
        }
        if out.coverage.len() != count {
            findings.extend(rejected(id, "Additional or missing source field evidence"));
        }
        match context(&p, original) {
            Ok(Some((carrier, fact, value, ownership))) => {
                contextual_ids.insert(id.to_owned());
                if supplied.containment.get(id) != Some(&ownership) {
                    findings.extend(rejected(
                        id,
                        "Forged, missing or changed containment witness",
                    ));
                }
                paths.insert("/lifecycle_stage".into());
                if out.lifecycle_provenance.as_ref() != Some(&carrier)
                    || out.contextual_fact.as_ref() != Some(&fact)
                    || out.placements.get("/lifecycle_stage") != Some(&value)
                {
                    findings.extend(rejected(
                        id,
                        "Forged owner, lifecycle or contextual provenance",
                    ));
                }
            }
            Ok(None) => {
                if out.lifecycle_provenance.is_some() || out.contextual_fact.is_some() {
                    findings.extend(rejected(
                        id,
                        "Unexpected contextual fact or inherited lifecycle",
                    ));
                }
            }
            Err(mut e) => findings.append(&mut e),
        }
        if out.placements.keys().cloned().collect::<BTreeSet<_>>() != paths
            || out
                .semantic_extensions
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>()
                != extensions
        {
            findings.extend(rejected(
                id,
                "Missing/additional semantic destinations or fallback output",
            ));
        }
    }
    if supplied
        .containment
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>()
        != contextual_ids
    {
        findings.extend(rejected(
            "containment",
            "Missing or additional ownership witnesses",
        ));
    }
    if !findings.is_empty() {
        return Projection::failure(findings);
    }
    let mut verified = supplied.clone();
    verified.status = Status::Verified;
    verified
}

#[cfg(test)]
#[path = "semantic_fields_tests.rs"]
mod tests;

// Private representation layer; no protocol or capability registration.
#[path = "label_representations.rs"]
pub(crate) mod labels;
