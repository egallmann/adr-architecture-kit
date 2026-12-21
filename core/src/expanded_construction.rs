//! Accepted-source revision under the bounded expanded-alias candidate.
use crate::{
    architecture_interpretation_v13::qualified_schema_map,
    authoring_construction_v12::{
        array, at, canonical, expanded_np_binding, expanded_system_binding, insertion, text,
    },
    candidate_source::{self as source, CandidateSourceContainment, CandidateSourceSelector},
    expanded_normalization::{self, Output, RECIPE_KEY, TOPOLOGY_RELATIONSHIPS},
    expanded_outcomes::Failure,
    identity_representation::{self as identity, Inputs, OriginalSource, SealedSources},
    object, schema_validation, string, Json,
};
use std::collections::BTreeMap;

const NP: &str = "entity/normative_proposition";
const FIELDS: &str = "architecture-interpretation/1.3/field-dispositions-1.7-to-2.5";
pub(crate) const PROVIDER: &str = "architecture-interpretation/1.3/detached-context";

pub(crate) struct Construction {
    pub(crate) output: Output,
    pub(crate) proposed: SealedSources,
    pub(crate) entries: usize,
}

pub(crate) enum Revision<'a> {
    InsertProposition(&'a Json),
    System(&'a Json),
}

pub(crate) fn revise(
    inputs: Inputs<'_>,
    accepted: &SealedSources,
    accepted_digest: &str,
    root_id: &str,
    context: &str,
    revision: Revision<'_>,
) -> Result<Construction, Failure> {
    if accepted_digest != accepted.revision_basis_digest()? {
        return Err("revision requires the exact supplied accepted source basis".into());
    }
    let (qualified, all) = identity::sealed_units(inputs, accepted)?;
    let selected: Vec<_> = all.iter().map(|unit| unit.selection.clone()).collect();
    let (binding, parent_type, child, replace) = match revision {
        Revision::InsertProposition(proposition) => (
            expanded_np_binding(&qualified, inputs.acc.definition),
            "adr/logical",
            proposition,
            false,
        ),
        Revision::System(system) => (
            expanded_system_binding(&qualified, inputs.acc.definition),
            "adr/physical-system",
            system,
            true,
        ),
    };
    let binding = binding.ok_or_else(|| {
        Failure::unavailable("exact expanded composition authority is unavailable")
    })?;
    let prior = all
        .iter()
        .find(|unit| unit.selection.pointer.is_empty() && text(&unit.value, "id") == root_id)
        .ok_or("revision root is absent from the supplied source basis")?;
    if prior.selection.semantic_type != parent_type || text(&prior.value, "status") != "accepted" {
        if text(&prior.value, "status") != "accepted" {
            return Err("revision requires an accepted source ADR".into());
        }
        return Err(Failure::unavailable(
            "No selected expanded composition binding for this ADR type",
        ));
    }
    let locator = |name| {
        let reference = at(binding, &[name]);
        CandidateSourceSelector {
            canonical_resource_key: text(reference, "canonical_resource_key").into(),
            json_pointer: text(reference, "schema_pointer").into(),
        }
    };
    let parent_schema = locator("parent_schema");
    let child_schema = locator("child_schema");
    let original = accepted
        .basis()
        .artifacts
        .iter()
        .find(|artifact| artifact.source_ref == prior.selection.source_ref)
        .filter(|artifact| artifact.source_schema == parent_schema)
        .ok_or("the supplied root does not select the qualified source schema")?;
    let map = qualified_schema_map(qualified.resources())?;
    let schema_result = schema_validation::validate_fragment(
        &map,
        &child_schema.canonical_resource_key,
        &child_schema.json_pointer,
        child,
    )
    .map_err(|error| Failure::from(format!("{}: {}", error.path, error.message)));
    let child_id = text(child, "id");
    let property = text(binding, "parent_property");
    let mut failures = Failure::default();
    if let Err(failure) = schema_result {
        failures.extend(failure);
    }
    if replace && text(at(&prior.value, &[property]), "id") != child_id {
        failures.extend("System revision must preserve the canonical System identity".into());
    } else if !replace && all.iter().any(|unit| text(&unit.value, "id") == child_id) {
        failures.extend("inserted NP must have a distinct canonical identity".into());
    }
    if let Err(failure) = expanded_normalization::normalize(inputs, accepted, &selected) {
        failures.extend(failure);
    }
    failures.finish()?;
    let mut prepared = prior.value.clone();
    let prepared_fields = prepared.as_object_mut().ok_or("invalid prepared ADR")?;
    prepared_fields.insert("status".into(), string("proposed"));
    prepared_fields.insert("context".into(), string(context));
    if replace {
        prepared_fields.insert(property.into(), child.clone());
    } else {
        insertion::append_prepared_child(&mut prepared, property, child.clone())?;
    }
    let parent = source::seal_candidate_artifact(
        &original.request_key,
        &original.source_ref,
        "authoring_document",
        parent_schema,
        original.source_contract.clone(),
        &prepared,
    )?;
    let child_key = format!("fragment:{child_id}");
    let sealed_child = source::seal_candidate_artifact(
        &child_key,
        &child_key,
        "authoring_fragment",
        child_schema,
        original.source_contract.clone(),
        child,
    )?;
    let mut retained = accepted.basis().artifacts.clone();
    retained.retain(|artifact| artifact.source_ref != original.source_ref);
    retained.extend([parent, sealed_child]);
    let roots = source::select_minimal_candidate_source_roots(
        retained,
        &[CandidateSourceContainment {
            parent_request_key: original.request_key.clone(),
            child_request_key: child_key,
        }],
    )?;
    if roots.len() != accepted.basis().artifacts.len() {
        return Err("revision changed minimal source root accounting".into());
    }
    let revised_sources: Vec<_> = roots
        .into_iter()
        .map(|artifact| OriginalSource {
            source_ref: artifact.source_ref,
            artifact_kind: artifact.artifact_kind,
            selector: artifact.source_schema,
            bytes: artifact.bytes,
        })
        .collect();
    let mut proposed = identity::seal_sources(inputs, &revised_sources, Some(PROVIDER))?;
    proposed.retain_custom_scope(accepted);
    let selections = identity::select_all(inputs, &proposed)?;
    let output = expanded_normalization::normalize(inputs, &proposed, &selections)?;

    let catalog = &qualified.resources()[FIELDS];
    let mut expected = Ledger::new();
    // Apply the request's meaning to the supplied occurrences independently of
    // the candidate bytes and independently of materialized destinations.
    for unit in &all {
        let unit_id = text(&unit.value, "id");
        let mut value = if replace && unit_id == child_id {
            child.clone()
        } else {
            unit.value.clone()
        };
        if unit_id == root_id {
            let document = value.as_object_mut().ok_or("invalid supplied ADR")?;
            document.insert("status".into(), string("proposed"));
            document.insert("context".into(), string(context));
            let membership = if replace {
                child.clone()
            } else {
                let mut members = array(&unit.value, property).to_vec();
                members.push(child.clone());
                Json::Array(members)
            };
            document.insert(property.into(), membership);
        }
        let ty = &unit.selection.semantic_type;
        if ty == crate::expanded_relationships::TYPE {
            // The expected ledger uses the admitted source semantics, not the
            // normalized projection or its field names.
            let owner = &unit
                .owner
                .as_ref()
                .ok_or("missing authored relationship owner")?
                .1;
            let registry = accepted
                .custom_registry_source()
                .ok_or("missing authored CEC scope")?;
            for (key, value) in value.as_object().ok_or("missing authored relationship")? {
                expected.insert((ty.clone(), unit_id.into(), key.clone()), value.clone());
            }
            for (field, value) in [
                ("owner", string(owner)),
                ("source_ref", string(&unit.selection.source_ref)),
                ("registry_ref", at(registry, &["source_ref"]).clone()),
                ("registry_digest", at(registry, &["content_digest"]).clone()),
            ] {
                expected.insert((ty.clone(), unit_id.into(), field.into()), value);
            }
            continue;
        }
        expected_fields(catalog, &mut expected, ty, &value)?;
        if ty == "entity/extension" {
            let registry = accepted
                .custom_registry_source()
                .ok_or("missing expected CEC registry provenance")?;
            expected.insert(
                (ty.clone(), unit_id.into(), "cec_registry_source".into()),
                object([
                    ("source_ref".into(), at(registry, &["source_ref"]).clone()),
                    (
                        "content_digest".into(),
                        at(registry, &["content_digest"]).clone(),
                    ),
                ]),
            );
        }
        if ty == NP {
            let (_, owner, _) = unit.owner.as_ref().ok_or("missing proposition owner")?;
            expected.insert(
                (ty.clone(), unit_id.into(), "declaring_adr".into()),
                string(owner),
            );
        } else if !ty.starts_with("adr/") {
            let ownership = identity::native_ownership(&qualified, &all, unit)?;
            let declaring = all
                .iter()
                .find(|candidate| candidate.selection == ownership.declaring.selection)
                .ok_or("missing declaring occurrence")?;
            let owner = at(&declaring.value, &["id"]);
            let lifecycle = if owner.as_str() == Some(root_id) {
                "proposed"
            } else {
                text(&declaring.value, "status")
            };
            let context = Json::Array(vec![
                owner.clone(),
                string(&declaring.selection.semantic_type),
                at(&ownership.rule, &["status_semantic_field_key"]).clone(),
                at(&ownership.rule, &["rule_id"]).clone(),
                string(lifecycle),
            ]);
            expected.insert(
                (ty.clone(), unit_id.into(), "declaring_lifecycle".into()),
                context,
            );
        }
    }
    if !replace {
        expected_fields(catalog, &mut expected, NP, child)?;
        expected.insert(
            (NP.into(), child_id.into(), "declaring_adr".into()),
            string(root_id),
        );
    }
    let observed = observed_ledger(qualified.resources(), &output.model)?;
    if expected != observed {
        let mismatch = expected
            .keys()
            .chain(observed.keys())
            .find(|key| expected.get(*key) != observed.get(*key));
        return Err(format!("whole semantic ledger mismatch at {mismatch:?}").into());
    }
    Ok(Construction {
        output,
        proposed,
        entries: expected.len(),
    })
}

type Ledger = BTreeMap<(String, String, String), Json>;

fn dispositions<'a>(catalog: &'a Json, ty: &str) -> Result<&'a [Json], String> {
    let row = array(catalog, "semantic_types")
        .iter()
        .find(|row| text(row, "semantic_type") == ty)
        .ok_or("missing ledger type")?;
    Ok(array(row, "field_dispositions"))
}

fn ledger_value(mut value: Json, disposition: &Json) -> Json {
    if matches!(
        text(disposition, "ordering"),
        "unordered_multiset" | "identity_keyed_set"
    ) {
        if let Some(entries) = value.as_array_mut() {
            entries.sort_by_cached_key(canonical);
        }
    }
    value
}

fn expected_fields(
    catalog: &Json,
    ledger: &mut Ledger,
    ty: &str,
    unit: &Json,
) -> Result<(), String> {
    let id = text(unit, "id");
    if unit.as_object().is_none() {
        return Err("invalid supplied occurrence".into());
    }
    for (path, value) in
        crate::architecture_interpretation_v13::source_fields(unit, ty == "adr/physical-system")
    {
        let field = format!("{ty}#{path}");
        let rule = dispositions(catalog, ty)?
            .iter()
            .find(|entry| text(entry, "semantic_field_key") == field)
            .ok_or_else(|| format!("unqualified authored field {field}"))?;
        let destination = at(
            catalog,
            &["destination_catalog", text(rule, "destination_ref")],
        );
        let expected = match text(destination, "kind") {
            "no_normalized_value" if text(rule, "disposition") == "deterministic_ceremony" => {
                continue
            }
            "child_membership" if ty == "adr/physical-system" && path == "/system" => {
                Json::Array(vec![string(text(value, "id"))])
            }
            "child_membership" => Json::Array(
                value
                    .as_array()
                    .ok_or("invalid content membership")?
                    .iter()
                    .map(|child| string(text(child, "id")))
                    .collect(),
            ),
            "normalized_entity"
            | "normalized_normative_proposition"
            | "normalized_custom_extension"
            | "semantic_extension" => value.clone(),
            "compatibility_projection" if field == TOPOLOGY_RELATIONSHIPS => {
                let members: BTreeMap<_, _> =
                    array(at(unit, &["component_topology"]), "components")
                        .iter()
                        .map(|component| {
                            (
                                text(component, "topology_key"),
                                at(component, &["component_ref"]),
                            )
                        })
                        .collect();
                let relationships = value.as_array().ok_or("invalid authored topology")?;
                if relationships.is_empty() {
                    continue;
                }
                Json::Array(
                    relationships
                        .iter()
                        .map(|authored| {
                            let from = members
                                .get(text(authored, "from_key"))
                                .ok_or("missing expected topology source")?;
                            let to = members
                                .get(text(authored, "to_key"))
                                .ok_or("missing expected topology target")?;
                            Ok(Json::Array(vec![
                                (*from).clone(),
                                (*to).clone(),
                                at(authored, &["type"]).clone(),
                                authored.clone(),
                            ]))
                        })
                        .collect::<Result<Vec<_>, &str>>()?,
                )
            }
            _ => return Err(format!("unsupported ledger destination for {field}")),
        };
        ledger.insert((ty.into(), id.into(), field), ledger_value(expected, rule));
    }
    if ty == "entity/data_flow" && unit.get("path").is_some() {
        ledger.insert(
            (ty.into(), id.into(), "path_semantics".into()),
            string("owner_local_ordered_topology_path"),
        );
    }
    Ok(())
}

fn observed_ledger(resources: &BTreeMap<String, Json>, model: &Json) -> Result<Ledger, String> {
    let catalog = &resources[FIELDS];
    let mapping = at(
        &resources["architecture-interpretation/1.3/source-mapping-1.7-to-2.5"],
        &["mappings"],
    );
    let mut ledger = Ledger::new();
    if !array(model, "unresolved").is_empty() {
        return Err(
            "the bounded revision has no qualified ledger for this output collection".into(),
        );
    }
    for entity in array(model, "entities") {
        let id = text(entity, "id");
        let semantic_type = expanded_normalization::normalized_type(entity)
            .ok_or("missing observed semantic type")?;
        let ty = semantic_type.as_str();
        if !array(&resources[RECIPE_KEY], "rows")
            .iter()
            .any(|row| text(row, "semantic_type") == ty)
            || if ty == "entity/extension" {
                text(at(mapping, &[ty]), "output") != "custom_extension_entity"
                    || text(entity, "entity_type")
                        != text(at(entity, &["extension", "qualification"]), "semantic_type")
            } else {
                text(at(mapping, &[ty]), "output") != text(entity, "entity_type")
            }
        {
            return Err("observed entity type differs from selected mapping".into());
        }
        let mut extensions = at(entity, &["metadata", "semantic_extensions"])
            .as_object()
            .cloned()
            .unwrap_or_default();
        for rule in dispositions(catalog, ty)? {
            let field = text(rule, "semantic_field_key");
            let dest = at(
                catalog,
                &["destination_catalog", text(rule, "destination_ref")],
            );
            let value = match text(dest, "kind") {
                "no_normalized_value" => None,
                "compatibility_projection" => continue,
                "semantic_extension" | "child_membership" => extensions.remove(field),
                "normalized_entity" | "normalized_normative_proposition" => entity
                    .get(text(dest, "path").trim_start_matches('/'))
                    .cloned(),
                "normalized_custom_extension" => text(dest, "path")
                    .strip_prefix("/extension/")
                    .and_then(|key| entity.get("extension")?.get(key))
                    .cloned(),
                _ => return Err(format!("unsupported observed destination {field}")),
            };
            if let Some(value) = value {
                ledger.insert(
                    (ty.into(), id.into(), field.into()),
                    ledger_value(value, rule),
                );
            }
        }
        if !extensions.is_empty() {
            return Err("unaccounted observed semantic fields".into());
        }
        if ty == "entity/data_flow" && entity.get("path").is_some() {
            ledger.insert(
                (ty.into(), id.into(), "path_semantics".into()),
                at(entity, &["path_semantics"]).clone(),
            );
        }
        if ty == "entity/extension" {
            ledger.insert(
                (ty.into(), id.into(), "cec_registry_source".into()),
                entity
                    .get("provenance")
                    .and_then(|provenance| provenance.get("cec_registry_source"))
                    .ok_or("missing observed CEC registry provenance")?
                    .clone(),
            );
        }
        if ty == NP {
            ledger.insert(
                (ty.into(), id.into(), "declaring_adr".into()),
                at(entity, &["declaring_adr", "id"]).clone(),
            );
        } else if !ty.starts_with("adr/") {
            let context = at(entity, &["metadata", "ai_lifecycle_provenance"]);
            ledger.insert(
                (ty.into(), id.into(), "declaring_lifecycle".into()),
                Json::Array(vec![
                    at(context, &["declaring_adr_id"]).clone(),
                    at(context, &["declaring_adr_semantic_type"]).clone(),
                    at(context, &["status_semantic_field_key"]).clone(),
                    at(context, &["ownership_rule", "rule_id"]).clone(),
                    at(entity, &["lifecycle_stage"]).clone(),
                ]),
            );
        }
    }
    let rule = dispositions(catalog, "adr/physical-system")?
        .iter()
        .find(|row| text(row, "semantic_field_key") == TOPOLOGY_RELATIONSHIPS)
        .ok_or("missing topology ledger disposition")?;
    let mut observed = BTreeMap::<&str, Vec<Json>>::new();
    for record in array(model, "relationships") {
        let evidence = array(record, "evidence");
        if text(record, "record_kind") == "canonical" {
            let ty = crate::expanded_relationships::TYPE;
            let id = text(record, "id");
            for rule in dispositions(catalog, ty)? {
                let key = text(rule, "semantic_field_key")
                    .strip_prefix("relationship/extension#/")
                    .ok_or("missing exact canonical relationship source field")?;
                let destination = at(
                    catalog,
                    &["destination_catalog", text(rule, "destination_ref")],
                );
                let field = text(destination, "path")
                    .strip_prefix('/')
                    .ok_or("missing exact canonical relationship normalized field")?;
                let value = record
                    .get(field)
                    .ok_or("missing canonical relationship value")?;
                ledger.insert((ty.into(), id.into(), key.into()), value.clone());
            }
            let [registry] = evidence else {
                return Err("missing exact observed CEC relationship evidence".into());
            };
            for (field, value) in [
                ("owner", at(record, &["source_owner_id"])),
                ("source_ref", at(record, &["canonical_source_ref"])),
                ("registry_ref", at(registry, &["source_ref"])),
                ("registry_digest", at(registry, &["content_digest"])),
            ] {
                ledger.insert((ty.into(), id.into(), field.into()), value.clone());
            }
            continue;
        }
        let [authored] = evidence else {
            return Err("missing exact topology semantic evidence".into());
        };
        if text(record, "record_kind") != "compatibility" {
            return Err("unqualified relationship ledger branch".into());
        }
        observed
            .entry(text(record, "source_owner_id"))
            .or_default()
            .push(Json::Array(vec![
                at(record, &["from_entity_id"]).clone(),
                at(record, &["to_entity_id"]).clone(),
                at(record, &["relationship_type"]).clone(),
                authored.clone(),
            ]));
    }
    for (owner, occurrences) in observed {
        ledger.insert(
            (
                "adr/physical-system".into(),
                owner.into(),
                TOPOLOGY_RELATIONSHIPS.into(),
            ),
            ledger_value(Json::Array(occurrences), rule),
        );
    }
    Ok(ledger)
}
