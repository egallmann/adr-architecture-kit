//! Bounded candidate normalized output. No production transport registration.
use crate::{
    architecture_interpretation_v13::qualified_schema_map,
    expanded_outcomes::{Failure, Status},
    identity_representation as identity, materialization as released, schema_validation as schema,
    semantic_fields, string, Json,
};
use std::collections::{BTreeMap, BTreeSet};

const RECIPES: &str = "architecture-interpretation/1.5/expanded-normalized-envelope";
const AI_RULES: &str = "architecture-interpretation/1.5/rules";
const NP: &str = "entity/normative_proposition";
const ENTITY_SCHEMA: &str = "normalized-model/2.5/schema/normalized-entity.schema";
const MODEL_SCHEMA: &str = "normalized-model/2.5/schema/normalized-architecture-model.schema";
pub(crate) const RECIPE_KEY: &str = RECIPES;

pub(crate) fn normalized_type(entity: &Json) -> Option<String> {
    Some(match text(entity, "entity_type") {
        "adr" => match text(get(entity, "canonical_source"), "source_type") {
            "logical_adr" => "adr/logical",
            "physical-system_adr" => "adr/physical-system",
            "physical-component_adr" => "adr/physical-component",
            _ => return None,
        }
        .into(),
        kind if !kind.is_empty() => format!("entity/{kind}"),
        _ => return None,
    })
}

// Only ordinary reference-valued fields selected for this profile. A reference
// keeps its source owner and never creates a canonical relationship occurrence.
const REFERENCES: &[(&str, &str, &str, &str)] = &[
    ("adr/logical", "related_adrs", "", "adr"),
    ("adr/logical", "supersedes", "", "adr"),
    ("adr/logical", "superseded_by", "", "adr"),
    ("adr/physical-system", "related_adrs", "", "adr"),
    ("adr/physical-system", "supersedes", "", "adr"),
    ("adr/physical-system", "superseded_by", "", "adr"),
    ("adr/physical-component", "related_adrs", "", "adr"),
    ("adr/physical-component", "supersedes", "", "adr"),
    ("adr/physical-component", "superseded_by", "", "adr"),
    (
        "entity/system_boundary",
        "exposed_interfaces",
        "exposed_interfaces",
        "entity/interface",
    ),
    (
        "adr/physical-system",
        "implements_logical",
        "",
        "adr/logical",
    ),
    (
        "adr/physical-component",
        "implements_logical",
        "",
        "adr/logical",
    ),
    (
        "adr/physical-component",
        "implements_system",
        "",
        "entity/system",
    ),
    ("entity/decision", "related_invariants", "", "invariant"),
    ("entity/decision", "enforces_invariants", "", "invariant"),
    ("entity/decision", "enables_capabilities", "", "capability"),
    ("entity/decision", "refines", "", "decision"),
    ("entity/decision", "supersedes", "", "decision"),
    (
        "entity/decision",
        "governs_components",
        "",
        "entity/component",
    ),
    ("entity/invariant", "upheld_by_decisions", "", "decision"),
    ("entity/invariant", "supersedes", "", ""),
    ("entity/capability", "enabled_by_decisions", "", "decision"),
    (
        "entity/capability",
        "implemented_by_components",
        "",
        "entity/component",
    ),
    ("entity/contract", "parties", "", ""),
    ("entity/gap", "affects", "", ""),
    (
        "entity/evidence_expectation",
        "related_entities",
        "related_entity_ids",
        "",
    ),
];

const DEFERRED_REFERENCES: &[&str] = &[
    "related_implementations",
    "extension_relationships",
    "supersedes",
    "superseded_by",
    "refines",
];

pub(crate) fn reference_findings<'a>(
    occurrences: impl IntoIterator<Item = (&'a str, &'a str, &'a Json)>,
    normalized: bool,
) -> Failure {
    let occurrences: Vec<_> = occurrences.into_iter().collect();
    let mut findings = Failure::default();
    for &(ty, id, value) in &occurrences {
        let extensions = get(get(value, "metadata"), "semantic_extensions");
        for &field in DEFERRED_REFERENCES {
            if REFERENCES.iter().any(|row| (row.0, row.1) == (ty, field)) {
                continue;
            }
            let key = format!("{ty}#/{field}");
            if (if normalized {
                extensions.get(&key)
            } else {
                value.get(field)
            })
            .is_some()
            {
                findings.extend(Failure::one(
                    Status::Unavailable,
                    &key,
                    "Reference producer is outside the qualified scope",
                ));
            }
        }
        for &(_, field, destination, target_kind) in REFERENCES.iter().filter(|row| row.0 == ty) {
            let key = format!("{ty}#/{field}");
            let authored = if !normalized {
                value.get(field)
            } else if !destination.is_empty() {
                value.get(destination)
            } else {
                extensions.get(&key)
            };
            let Some(references) = authored else {
                continue;
            };
            // The exact ADR successor selector is scalar. The predecessor
            // selector and the other in-scope selectors are arrays.
            let values = if field == "superseded_by" {
                std::slice::from_ref(references)
            } else if let Some(values) = references.as_array() {
                values.as_slice()
            } else {
                findings.extend(Failure::one(
                    Status::Rejected,
                    &key,
                    "Invalid reference collection",
                ));
                continue;
            };
            for reference in values {
                let Some(target) = reference
                    .as_str()
                    .filter(|id| crate::authoring_construction_basis_v11::is_uuid_v7(id))
                else {
                    findings.extend(Failure::one(
                        Status::Rejected,
                        &key,
                        "Invalid canonical reference",
                    ));
                    continue;
                };
                let eligible_type = |ty: &str| match target_kind {
                    "" => true,
                    "adr" => ty.starts_with("adr/"),
                    qualified if qualified.contains('/') => ty == qualified,
                    kind => ty.strip_prefix("entity/") == Some(kind),
                };
                let matching = occurrences
                    .iter()
                    .filter(|(_, candidate, _)| *candidate == target);
                match matching
                    .clone()
                    .find(|(ty, _, _)| eligible_type(ty))
                    .or_else(|| matching.into_iter().next())
                {
                    None => findings.extend(Failure::one(
                        Status::Unresolved,
                        &key,
                        format!("{id} references absent canonical target {target}"),
                    )),
                    Some((target_type, _, _)) if !eligible_type(target_type) => {
                        findings.extend(Failure::one(
                            Status::Rejected,
                            &key,
                            format!("{id} references {target} with ineligible type {target_type}"),
                        ));
                    }
                    _ => (),
                }
            }
        }
    }
    findings
}

fn text<'a>(v: &'a Json, key: &str) -> &'a str {
    v.get(key).and_then(Json::as_str).unwrap_or("")
}
fn array<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v.get(key)
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key).unwrap_or(&Json::Null)
}
fn object<'a>(values: impl IntoIterator<Item = (&'a str, Json)>) -> Json {
    crate::object(values.into_iter().map(|(k, v)| (k.into(), v)))
}
fn schema_error(e: schema::SchemaError) -> String {
    format!("{}: {}", e.path, e.message)
}

pub(crate) struct Output {
    pub model: Json,
    pub destinations: BTreeSet<(String, String)>,
}

pub(crate) fn normalize(
    i: identity::Inputs<'_>,
    s: &identity::SealedSources,
    selections: &[identity::Selection],
) -> Result<Output, Failure> {
    let (authority, source_units) = identity::sealed_units(i, s)?;
    let mut failures = reference_findings(
        source_units.iter().map(|unit| {
            (
                unit.selection.semantic_type.as_str(),
                text(&unit.value, "id"),
                &unit.value,
            )
        }),
        false,
    );
    let scope = array(&authority.resources()[RECIPES], "rows");
    for unit in &source_units {
        let ty = &unit.selection.semantic_type;
        if !scope.iter().any(|row| text(row, "semantic_type") == ty) {
            failures.extend(Failure::one(
                Status::Unavailable,
                ty,
                "No complete output producer is qualified for this occurrence",
            ));
        } else if ty == "entity/evidence_expectation"
            && unit.value.get("related_entities").is_none()
        {
            failures.extend(Failure::one(
                Status::Unavailable,
                "entity/evidence_expectation#/related_entities",
                "No qualified producer for required /related_entity_ids when the authored reference field is absent",
            ));
        }
    }
    let prepared = identity::qualified_occurrences(i, Some(s), selections);
    if let Err(findings) = &prepared {
        failures.extend(findings.clone().into());
    }
    failures.finish()?;
    let (q, all, units, _) = prepared?;
    if all.len() != units.len() {
        return Err(Failure::unavailable(
            "A complete model must cover every sealed source occurrence",
        ));
    }
    normalize_verified(i, s, selections, &q, &units)
}

fn normalize_verified(
    i: identity::Inputs<'_>,
    s: &identity::SealedSources,
    selections: &[identity::Selection],
    q: &crate::candidate_authority::Qualification,
    units: &[identity::Unit],
) -> Result<Output, Failure> {
    let attrs = identity::execute(i, Some(s), selections);
    let ids = identity::verify(i, Some(s), selections, &attrs);
    let fields = semantic_fields::execute(i, Some(s), selections);
    let verified = semantic_fields::verify(i, Some(s), selections, &fields);
    let mut failures = Failure::default();
    if ids.status() != identity::Status::Verified {
        failures.extend(ids.findings().to_vec().into());
    }
    if verified.status() != identity::Status::Verified {
        failures.extend(verified.findings().to_vec().into());
    }
    failures.finish()?;
    project(s, q, units, &attrs, &fields).map_err(Failure::unavailable)
}

fn project(
    s: &identity::SealedSources,
    q: &crate::candidate_authority::Qualification,
    units: &[identity::Unit],
    attrs: &identity::Projection,
    fields: &semantic_fields::Projection,
) -> Result<Output, String> {
    if s.basis().artifacts.is_empty()
        || s.basis().artifacts.iter().any(|artifact| {
            text(&artifact.source_contract, "version") != "1.8"
                || !matches!(
                    artifact.source_schema.canonical_resource_key.as_str(),
                    "authoring/1.8/schema/adr-logical.schema"
                        | "authoring/1.8/schema/adr-physical-system.schema"
                        | "authoring/1.8/schema/adr-physical-component.schema"
                )
        })
    {
        return Err(
            "Expanded normalized output requires an exact selected Authoring 1.8 document".into(),
        );
    }
    let resources = q.resources();
    let map = qualified_schema_map(resources)?;
    let recipe = resources
        .get(RECIPES)
        .ok_or("missing envelope recipe authority")?;
    let ref_ = get(&resources[AI_RULES], "expanded_envelope");
    if text(ref_, "canonical_resource_key") != RECIPES
        || text(ref_, "schema_pointer") != ""
        || text(ref_, "content_digest") != released::digest_json(recipe)?
        || text(recipe, "basis") != "exact_sealed_source_and_independently_verified_authored_fields"
    {
        return Err("envelope authority does not select the exact recipe".into());
    }
    let ctx = s.context();
    let namespace = text(ctx, "architecture_namespace");
    let provider = released::provider_key(text(ctx, "provider_kind"), namespace)?;
    let shapes = map
        .get(ENTITY_SCHEMA)
        .ok_or("missing normalized entity schema")?;
    let catalog = &resources["architecture-interpretation/1.5/required-output-derivations"];
    let mut entities = vec![];
    let mut qualified = BTreeSet::new();
    for unit in units {
        let ty = unit.selection.semantic_type.as_str();
        let proposition = ty == NP;
        let branch = if proposition { 1 } else { 0 };
        let id = text(&unit.value, "id");
        let field = fields
            .units()
            .iter()
            .find(|f| f.id == id)
            .ok_or("missing semantic projection")?;
        let repr = attrs
            .values()
            .iter()
            .find(|r| r.id == id)
            .ok_or("missing identity projection")?;
        let mut entity = BTreeMap::new();
        for (path, value) in &field.placements {
            let key = path
                .strip_prefix('/')
                .filter(|v| !v.contains('/'))
                .ok_or("unsupported nested field placement")?;
            entity.insert(key.to_owned(), value.clone());
        }
        entity.extend([
            ("alias_ref".into(), string(&repr.alias_ref)),
            ("uri".into(), string(&repr.uri)),
            ("created_at".into(), string(&repr.created_at)),
        ]);
        let row = array(catalog, "types")
            .iter()
            .find(|r| text(r, "semantic_type") == ty)
            .ok_or("missing output catalog row")?;
        put_literal_labels(row, field, &mut entity, &map, resources)?;
        let root = units
            .iter()
            .find(|r| {
                r.selection.source_ref == unit.selection.source_ref
                    && r.selection.pointer.is_empty()
            })
            .ok_or("missing qualified root")?;
        let artifact = s
            .basis()
            .artifacts
            .iter()
            .find(|a| a.source_ref == root.selection.source_ref)
            .ok_or("missing sealed artifact")?;
        let locator = array(ctx, "roots")
            .iter()
            .find(|r| text(r, "source_ref") == artifact.source_ref)
            .ok_or("missing qualified root locator")?;
        let source_type = if proposition {
            "authoring_adr".into()
        } else {
            format!("{}_adr", text(&root.value, "adr_type"))
        };
        let source = object([
            ("source_type", string(source_type)),
            ("source_ref", string(&artifact.source_ref)),
            ("artifact_path", string(text(locator, "artifact_locator"))),
            ("content_digest", string(&artifact.content_digest)),
        ]);
        let mut canonical = source.as_object().unwrap().clone();
        canonical.insert("provider".into(), string(&provider));
        let pointer = if unit.selection.pointer.is_empty() {
            "/"
        } else {
            &unit.selection.pointer
        };
        let mut provenance = BTreeMap::from([
            ("provider".into(), string(&provider)),
            ("source_ref".into(), string(&artifact.source_ref)),
            (
                "artifact_path".into(),
                string(text(locator, "artifact_locator")),
            ),
            ("classification".into(), string("explicit")),
            ("source_pointer".into(), string(pointer)),
        ]);
        let mut outputs = BTreeMap::from([(
            "canonical_source",
            ("sealed_source_envelope", Json::Object(canonical)),
        )]);
        if proposition {
            let (owner_type, owner_id, membership) = unit
                .owner
                .as_ref()
                .ok_or("proposition lacks a declaring ADR")?;
            if owner_type != &root.selection.semantic_type
                || owner_id != text(&root.value, "id")
                || membership != "/normative_propositions/*"
                || !array(&root.value, "normative_propositions").contains(&unit.value)
            {
                return Err("declaring ADR differs from qualified NP membership".into());
            }
            let binding = array(&artifact.source_contract, "resources")
                .iter()
                .find(|r| {
                    text(r, "canonical_resource_key")
                        == artifact.source_schema.canonical_resource_key
                })
                .ok_or("sealed source contract lacks exact root schema digest")?;
            let released_binding = object([
                ("family", string("authoring")),
                (
                    "version",
                    string(text(&artifact.source_contract, "version")),
                ),
                (
                    "schemaResource",
                    object([("contentDigest", string(text(binding, "content_digest")))]),
                ),
            ]);
            outputs.extend([
                (
                    "declaring_adr",
                    (
                        "contained_proposition_owner",
                        object([
                            ("provider", string(&provider)),
                            ("id", string(owner_id)),
                            ("alias_id", string(text(&root.value, "alias_id"))),
                            ("alias_name", string(text(&root.value, "alias_name"))),
                        ]),
                    ),
                ),
                ("source_artifact", ("sealed_source_artifact", source)),
                (
                    "source_contract",
                    (
                        "qualified_root_schema_digest",
                        released::normalized_source_contract(&released_binding),
                    ),
                ),
            ]);
            provenance.insert("declaring_adr".into(), string(owner_id));
        } else {
            provenance.insert("source_contract".into(), artifact.source_contract.clone());
        }
        outputs.insert(
            "provenance",
            ("sealed_source_provenance", Json::Object(provenance)),
        );
        for (key, (operation, value)) in outputs {
            put(
                recipe,
                row,
                &map,
                ty,
                branch,
                key,
                operation,
                value,
                &mut entity,
                &mut qualified,
            )?;
        }
        let mut metadata = BTreeMap::new();
        if !field.semantic_extensions.is_empty() {
            metadata.insert(
                "semantic_extensions".into(),
                Json::Object(field.semantic_extensions.clone()),
            );
        }
        if let Some(provenance) = &field.lifecycle_provenance {
            metadata.insert("ai_lifecycle_provenance".into(), provenance.clone());
        }
        if !metadata.is_empty() {
            entity.insert("metadata".into(), Json::Object(metadata));
        }
        let fingerprint = fingerprint(recipe, &entity, proposition)?;
        put(
            recipe,
            row,
            &map,
            ty,
            branch,
            "entity_fingerprint",
            "released_entity_fingerprint",
            string(fingerprint),
            &mut entity,
            &mut qualified,
        )?;
        let branch_schema = &array(shapes, "oneOf")[branch];
        if array(branch_schema, "required")
            .iter()
            .filter_map(Json::as_str)
            .any(|k| k != "completeness" && !entity.contains_key(k))
        {
            return Err(format!("missing required normalized output for {ty}"));
        }
        let spec = get(recipe, "completeness");
        if text(spec, "basis") != "verified_source_coverage_and_exact_required_destination_values"
            || text(spec, "status") != "complete"
            || get(spec, "missing_fields") != &Json::Array(vec![])
        {
            return Err("unqualified completeness rule".into());
        }
        put(
            recipe,
            row,
            &map,
            ty,
            branch,
            "completeness",
            "verified_required_outputs",
            object([
                ("status", string("complete")),
                ("missing_fields", Json::Array(vec![])),
            ]),
            &mut entity,
            &mut qualified,
        )?;
        let entity = Json::Object(entity);
        schema::validate(&map, ENTITY_SCHEMA, &entity).map_err(schema_error)?;
        entities.push(entity);
    }
    // The selected authored relationship dispositions are reference-valued
    // semantic extensions. No topology or canonical relationship input is in this scope.
    let mut model = BTreeMap::from([
        ("schema_version".into(), string("2.5")),
        ("type".into(), string("normalized_architecture_model")),
        ("mode".into(), string("normalized")),
        ("scope_root".into(), string(text(ctx, "scope_root"))),
        ("architecture_namespace".into(), string(namespace)),
        ("entities".into(), Json::Array(entities)),
        ("relationships".into(), Json::Array(vec![])),
        ("unresolved".into(), Json::Array(vec![])),
    ]);
    let fingerprint = released::digest_json(&Json::Object(model.clone()))?;
    model.insert("fingerprint".into(), string(fingerprint));
    let model = Json::Object(model);
    schema::validate(&map, MODEL_SCHEMA, &model).map_err(schema_error)?;
    Ok(Output {
        model,
        destinations: qualified,
    })
}

fn put(
    recipe: &Json,
    catalog_row: &Json,
    map: &BTreeMap<String, Json>,
    ty: &str,
    branch: usize,
    key: &str,
    operation: &str,
    value: Json,
    entity: &mut BTreeMap<String, Json>,
    qualified: &mut BTreeSet<(String, String)>,
) -> Result<(), String> {
    let dest = format!("/{key}");
    let candidates: Vec<_> = array(recipe, "rows")
        .iter()
        .filter(|r| text(r, "semantic_type") == ty && text(r, "destination") == dest)
        .collect();
    if candidates.len() != 1
        || text(candidates[0], "operation") != operation
        || !array(catalog_row, "outputs")
            .iter()
            .any(|r| text(r, "destination") == dest && text(r, "status") == "BLOCKED")
    {
        return Err(format!(
            "unqualified or conflicting candidate producer for {ty}{dest}"
        ));
    }
    schema::validate_fragment(
        map,
        ENTITY_SCHEMA,
        &format!("/oneOf/{branch}/properties/{key}"),
        &value,
    )
    .map_err(schema_error)?;
    if entity.insert(key.into(), value).is_some() {
        return Err(format!("duplicate output for {ty}{dest}"));
    }
    qualified.insert((ty.into(), dest));
    Ok(())
}

fn fingerprint(
    recipe: &Json,
    entity: &BTreeMap<String, Json>,
    proposition: bool,
) -> Result<String, String> {
    let branch = if proposition {
        "normative-proposition"
    } else {
        "regular"
    };
    let preimage = array(get(recipe, "fingerprint_preimages"), branch)
        .iter()
        .map(|f| {
            let field = f.as_str().ok_or("invalid fingerprint selector")?;
            Ok((
                field.into(),
                entity.get(field).cloned().unwrap_or(Json::Null),
            ))
        })
        .collect::<Result<BTreeMap<String, Json>, String>>()?;
    let exact = released::digest_json(&Json::Object(preimage))?;
    let historical = if proposition {
        released::normative_proposition_fingerprint(entity)
    } else {
        released::regular_entity_fingerprint(entity)
    };
    if exact != historical {
        return Err("released fingerprint algorithm disagrees with selected preimage".into());
    }
    Ok(exact)
}

fn put_literal_labels(
    row: &Json,
    unit: &crate::architecture_interpretation_v13::Unit,
    entity: &mut BTreeMap<String, Json>,
    schemas: &BTreeMap<String, Json>,
    resources: &BTreeMap<String, Json>,
) -> Result<(), String> {
    for r in array(row, "outputs")
        .iter()
        .filter(|o| text(get(o, "producer"), "kind") == "literal_string_copy")
    {
        let producer = get(r, "producer");
        let destination = text(r, "destination")
            .strip_prefix('/')
            .ok_or("invalid label destination")?;
        let semantic_field = format!("{}#/{}", unit.semantic_type, text(producer, "source_field"));
        let basis = unit
            .coverage
            .iter()
            .find(|c| c.semantic_field_key == semantic_field)
            .ok_or("missing verified label input")?;
        let refs = array(producer, "inputs");
        if text(r, "status") != "QUALIFIED"
            || refs.len() != 1
            || basis.source_value.as_str().is_none()
            || text(r, "semantic_equality") != "original_authored_input_once_not_generated_label"
        {
            return Err("unqualified literal label".into());
        }
        for target in [&refs[0], get(r, "destination_schema")] {
            let key = text(target, "canonical_resource_key");
            if released::digest_json(resources.get(key).ok_or("missing label schema")?)?
                != text(target, "content_digest")
            {
                return Err("label source or destination digest mismatch".into());
            }
            schema::validate_fragment(
                schemas,
                key,
                text(target, "schema_pointer"),
                &basis.source_value,
            )
            .map_err(schema_error)?;
        }
        if entity
            .insert(destination.into(), basis.source_value.clone())
            .is_some()
        {
            return Err("label collides with authored value".into());
        }
    }
    Ok(())
}
