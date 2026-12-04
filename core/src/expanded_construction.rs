//! Accepted-source revision under the bounded expanded-alias candidate.
use crate::{
    architecture_interpretation_v13::qualified_schema_map,
    authoring_construction_v12::{array, at, canonical, expanded_np_binding, insertion, text},
    candidate_source::{self as source, CandidateSourceContainment, CandidateSourceSelector},
    expanded_normalization::{self, Output},
    identity_representation::{self as identity, Inputs, OriginalSource, SealedSources},
    schema_validation, string, Json,
};
use std::collections::BTreeMap;

const NP: &str = "entity/normative_proposition";
const FIELDS: &str = "architecture-interpretation/1.3/field-dispositions-1.7-to-2.5";
pub(crate) const ROOT_SCHEMA: &str = "authoring/1.8/schema/adr-logical.schema";
pub(crate) const PROVIDER: &str = "architecture-interpretation/1.3/detached-context";

pub(crate) struct Construction {
    pub(crate) output: Output,
    pub(crate) proposed: SealedSources,
    pub(crate) entries: usize,
}

pub(crate) fn revise(
    inputs: Inputs<'_>,
    accepted: &SealedSources,
    accepted_digest: &str,
    root_id: &str,
    context: &str,
    proposition: &Json,
) -> Result<Construction, String> {
    let selected = identity::select_all(inputs, accepted).map_err(|e| format!("{e:?}"))?;
    let (qualified, all, _, digest) =
        identity::qualified_occurrences(inputs, Some(accepted), &selected)
            .map_err(|e| format!("{e:?}"))?;
    if accepted_digest != digest {
        return Err("revision requires the exact admitted source basis".into());
    }
    let binding = expanded_np_binding(&qualified, inputs.acc.definition)
        .ok_or("expanded NP composition authority is unavailable")?;
    let prior = all
        .iter()
        .find(|unit| unit.selection.pointer.is_empty() && text(&unit.value, "id") == root_id)
        .ok_or("revision root is absent from admitted source")?;
    if prior.selection.semantic_type != "adr/logical" || text(&prior.value, "status") != "accepted"
    {
        return Err("revision requires an accepted logical ADR".into());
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
        .ok_or("the admitted root does not select the qualified source schema")?;
    let map = qualified_schema_map(qualified.resources())?;
    schema_validation::validate_fragment(
        &map,
        &child_schema.canonical_resource_key,
        &child_schema.json_pointer,
        proposition,
    )
    .map_err(|error| format!("{}: {}", error.path, error.message))?;
    let child_id = text(proposition, "id");
    if all.iter().any(|unit| text(&unit.value, "id") == child_id) {
        return Err("inserted NP must have a distinct canonical identity".into());
    }
    let property = text(binding, "parent_property");

    let mut prepared = prior.value.clone();
    let object = prepared.as_object_mut().ok_or("invalid prepared ADR")?;
    object.insert("status".into(), string("proposed"));
    object.insert("context".into(), string(context));
    insertion::append_prepared_child(&mut prepared, property, proposition.clone())?;
    let parent = source::seal_candidate_artifact(
        &original.request_key,
        &original.source_ref,
        "authoring_document",
        parent_schema,
        original.source_contract.clone(),
        &prepared,
    )?;
    let child_key = format!("fragment:{child_id}");
    let child = source::seal_candidate_artifact(
        &child_key,
        &child_key,
        "authoring_fragment",
        child_schema,
        original.source_contract.clone(),
        proposition,
    )?;
    let mut retained = accepted.basis().artifacts.clone();
    retained.retain(|artifact| artifact.source_ref != original.source_ref);
    retained.extend([parent, child]);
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
    let proposed = identity::seal_sources(inputs, &revised_sources, Some(PROVIDER))
        .map_err(|e| format!("{e:?}"))?;
    let selections = identity::select_all(inputs, &proposed).map_err(|e| format!("{e:?}"))?;
    let output = expanded_normalization::normalize(inputs, &proposed, &selections)?;

    let catalog = &qualified.resources()[FIELDS];
    let mut expected = Ledger::new();
    // Apply the request's meaning to the admitted occurrences independently of
    // the candidate bytes and independently of materialized destinations.
    for unit in &all {
        let unit_id = text(&unit.value, "id");
        let mut value = unit.value.clone();
        if unit_id == root_id {
            let document = value.as_object_mut().ok_or("invalid admitted ADR")?;
            document.insert("status".into(), string("proposed"));
            document.insert("context".into(), string(context));
            let mut members = array(&unit.value, property).to_vec();
            members.push(proposition.clone());
            document.insert(property.into(), Json::Array(members));
        }
        let context = unit.owner.as_ref().map(|(_, owner, _)| {
            let lifecycle = if owner == root_id {
                "proposed"
            } else {
                all.iter()
                    .find(|candidate| text(&candidate.value, "id") == owner)
                    .map_or("", |candidate| text(&candidate.value, "status"))
            };
            (owner.as_str(), lifecycle)
        });
        expected_fields(
            catalog,
            &mut expected,
            &unit.selection.semantic_type,
            &value,
            context,
        )?;
    }
    expected_fields(
        catalog,
        &mut expected,
        NP,
        proposition,
        Some((root_id, "proposed")),
    )?;
    let observed = observed_ledger(qualified.resources(), &output.model)?;
    if expected != observed {
        let mismatch = expected
            .keys()
            .chain(observed.keys())
            .find(|key| expected.get(*key) != observed.get(*key));
        return Err(format!("whole semantic ledger mismatch at {mismatch:?}"));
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
    if text(disposition, "ordering") == "unordered_multiset" {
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
    owner: Option<(&str, &str)>,
) -> Result<(), String> {
    let id = text(unit, "id");
    for (name, value) in unit.as_object().ok_or("invalid admitted occurrence")? {
        let field = format!("{ty}#/{name}");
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
            "child_membership" => Json::Array(
                value
                    .as_array()
                    .ok_or("invalid content membership")?
                    .iter()
                    .map(|child| string(text(child, "id")))
                    .collect(),
            ),
            "normalized_entity" | "normalized_normative_proposition" | "semantic_extension" => {
                value.clone()
            }
            _ => return Err(format!("unsupported ledger destination for {field}")),
        };
        ledger.insert((ty.into(), id.into(), field), ledger_value(expected, rule));
    }
    if let Some((owner, lifecycle)) = owner {
        let (key, value) = if ty == NP {
            ("declaring_adr", owner)
        } else {
            ("declaring_lifecycle", lifecycle)
        };
        ledger.insert((ty.into(), id.into(), key.into()), string(value));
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
    if !array(model, "relationships").is_empty() || !array(model, "unresolved").is_empty() {
        return Err(
            "the bounded revision has no qualified ledger for this output collection".into(),
        );
    }
    for entity in array(model, "entities") {
        let id = text(entity, "id");
        let types: Vec<_> = ["adr/logical", "entity/decision", "entity/invariant", NP]
            .into_iter()
            .filter(|ty| text(at(mapping, &[ty]), "output") == text(entity, "entity_type"))
            .collect();
        let [ty] = types.as_slice() else {
            return Err("ambiguous observed entity type".into());
        };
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
                "semantic_extension" | "child_membership" => extensions.remove(field),
                "normalized_entity" | "normalized_normative_proposition" => entity
                    .get(text(dest, "path").trim_start_matches('/'))
                    .cloned(),
                _ => return Err(format!("unsupported observed destination {field}")),
            };
            if let Some(value) = value {
                ledger.insert(
                    ((*ty).into(), id.into(), field.into()),
                    ledger_value(value, rule),
                );
            }
        }
        if !extensions.is_empty() {
            return Err("unaccounted observed semantic fields".into());
        }
        if *ty == NP {
            ledger.insert(
                ((*ty).into(), id.into(), "declaring_adr".into()),
                at(entity, &["declaring_adr", "id"]).clone(),
            );
        } else if *ty == "entity/decision" || *ty == "entity/invariant" {
            ledger.insert(
                ((*ty).into(), id.into(), "declaring_lifecycle".into()),
                at(entity, &["lifecycle_stage"]).clone(),
            );
        }
    }
    Ok(ledger)
}
