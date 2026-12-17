//! Canonical records from explicit, qualified CEC relationship occurrences.
use crate::{
    authoring_construction::{check_embedded_custom_fields, select_embedded_custom_definition},
    authoring_construction_v12::{array, at, text},
    candidate_authority::Qualification,
    expanded_outcomes::{Failure, Status},
    identity_representation::{SealedSources, Unit},
    materialization, object, schema_validation, string, Json,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const TYPE: &str = "relationship/extension";
pub(crate) const MEMBERS: &str = "extension_relationships";
const REGISTRY: &str = "custom-entity/1.0/schema";
const SOURCE: &str = "authoring/1.8/schema/adr-common.schema";
const RECORD: &str = "normalized-model/2.5/schema/relationship-record.schema";
const ENVELOPE: &str = "architecture-interpretation/1.5/expanded-normalized-envelope";
const FIELDS: &str = "architecture-interpretation/1.3/field-dispositions-1.7-to-2.5";

fn rejected(detail: impl Into<String>) -> Failure {
    Failure::one(Status::Rejected, TYPE, detail)
}

fn exact_reference(
    resources: &BTreeMap<String, Json>,
    rule: &Json,
    key: &str,
    pointer: &str,
) -> bool {
    resources.get(key).is_some_and(|resource| {
        text(rule, "canonical_resource_key") == key
            && text(rule, "schema_pointer") == pointer
            && materialization::digest_json(resource).as_deref() == Ok(text(rule, "content_digest"))
    })
}

fn exact_endpoint<'a>(
    source: &'a [Unit],
    definitions: &Json,
    reference: &str,
) -> Result<&'a Unit, Failure> {
    let mut matches = source
        .iter()
        .filter(|unit| text(&unit.value, "id") == reference);
    let Some(unit) = matches.next() else {
        return Err(rejected(format!(
            "Exact CEC relationship endpoint {reference} is absent"
        )));
    };
    if matches.next().is_some() {
        return Err(rejected("Ambiguous CEC relationship endpoint"));
    }
    let semantic_type = unit.selection.semantic_type.as_str();
    let (kind, value) = if semantic_type == "entity/extension" {
        ("qualified_custom_type", text(&unit.value, "entity_type"))
    } else if semantic_type.starts_with("entity/") || semantic_type.starts_with("adr/") {
        ("canonical_entity", semantic_type)
    } else {
        return Err(rejected("Ineligible CEC relationship endpoint role"));
    };
    if !definitions
        .as_array()
        .into_iter()
        .flatten()
        .any(|definition| {
            text(definition, "endpoint_kind") == kind && text(definition, "semantic_type") == value
        })
    {
        return Err(rejected(
            "Resolved endpoint violates the exact CEC source or target type",
        ));
    }
    Ok(unit)
}

#[derive(Default)]
pub(crate) struct Projection(Vec<Json>);

impl Projection {
    pub(crate) fn covers(&self, child: &Unit) -> bool {
        child.selection.semantic_type == TYPE
            && self.0.iter().any(|record| {
                text(record, "id") == text(&child.value, "id")
                    && text(record, "canonical_source_ref") == child.selection.source_ref
                    && text(record, "source_pointer") == child.selection.pointer
            })
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn into_records(self) -> Vec<Json> {
        self.0
    }
}

pub(crate) fn project(
    authority: &Qualification,
    sealed: &SealedSources,
    source: &[Unit],
) -> Result<Projection, Failure> {
    let occurrences: Vec<_> = source
        .iter()
        .filter(|unit| unit.selection.semantic_type == TYPE)
        .collect();
    let custom: Vec<_> = source
        .iter()
        .filter(|unit| unit.selection.semantic_type == "entity/extension")
        .collect();
    if occurrences.is_empty() && custom.is_empty() {
        return Ok(Projection::default());
    }
    let resources = authority.resources();
    let scope = at(&resources[ENVELOPE], &["embedded_custom_relationship"]);
    if text(scope, "membership_order") != "preserve_ordered_authored_child_membership"
        || text(scope, "record_order") != "canonical_uuid"
        || text(scope, "endpoint_basis") != "exact_sealed_unique_typed_occurrences"
        || !exact_reference(
            resources,
            at(scope, &["source"]),
            SOURCE,
            "/definitions/custom_relationship",
        )
        || !exact_reference(resources, at(scope, &["destination"]), RECORD, "/oneOf/0")
        || !exact_reference(resources, at(scope, &["registry"]), REGISTRY, "")
        || !exact_reference(resources, at(scope, &["field_dispositions"]), FIELDS, "")
    {
        return Err(Failure::unavailable(
            "Exact canonical CEC relationship projection authority unavailable",
        ));
    }
    let (namespace, basis) = sealed.custom_selection().ok_or_else(|| {
        Failure::unavailable("Exact CEC registry selection for the project is missing")
    })?;
    let schemas = crate::architecture_interpretation_v13::qualified_schema_map(resources)?;
    let catalog = &resources[FIELDS];
    let field_rules = array(catalog, "semantic_types")
        .iter()
        .find(|row| text(row, "semantic_type") == TYPE)
        .ok_or_else(|| Failure::unavailable("Exact CEC relationship field dispositions missing"))?;
    let mut aliases = BTreeSet::new();
    let mut records = BTreeMap::new();
    for unit in occurrences {
        let value = &unit.value;
        let id = text(value, "id");
        if !aliases.insert(text(value, "alias_id")) {
            return Err(rejected(
                "Competing authored canonical relationship aliases",
            ));
        }
        let ty = text(value, "relationship_type");
        let cec = select_embedded_custom_definition(
            &resources[REGISTRY],
            basis,
            namespace,
            "relationship",
            ty,
            at(value, &["qualification"]),
        )
        .map_err(rejected)?;
        let definition = cec
            .as_object()
            .ok_or_else(|| rejected("Invalid CEC relationship definition"))?;
        for (role, declaration) in [
            ("from_entity_id", "source_types"),
            ("to_entity_id", "target_types"),
        ] {
            exact_endpoint(source, &definition[declaration], text(value, role))?;
        }
        let cardinality = &definition["cardinality"];
        if at(cardinality, &["minimum"]).as_u64() != Some(0)
            || at(cardinality, &["maximum"]) != &Json::Null
        {
            return Err(Failure::unavailable(
                "Relationship-level bounded cardinality lacks a qualified collection domain",
            ));
        }
        let (owner_ty, owner, _) = unit
            .owner
            .as_ref()
            .filter(|(ty, _, path)| ty.starts_with("adr/") && path == "/extension_relationships/*")
            .ok_or_else(|| rejected("Missing exact declaring ADR and relationship occurrence"))?;
        if !source.iter().any(|root| {
            root.selection.semantic_type == *owner_ty
                && text(&root.value, "id") == owner
                && root.selection.pointer.is_empty()
                && root.selection.source_ref == unit.selection.source_ref
        }) {
            return Err(rejected("Relationship declaring ADR and source differ"));
        }
        let mut fields = value
            .as_object()
            .ok_or_else(|| rejected("Invalid relationship value"))?
            .clone();
        fields.remove("qualification");
        check_embedded_custom_fields(ty, &fields, &cec).map_err(rejected)?;
        let policy = &definition["property_policy"];
        let values = at(value, &["properties"])
            .as_object()
            .ok_or_else(|| rejected("CEC relationship properties must be an object"))?;
        if at(policy, &["max_properties"])
            .as_u64()
            .is_some_and(|maximum| values.len() as u64 > maximum)
            || at(policy, &["array_max_items"])
                .as_u64()
                .is_some_and(|maximum| {
                    values
                        .values()
                        .filter_map(Json::as_array)
                        .any(|items| items.len() as u64 > maximum)
                })
        {
            return Err(rejected(
                "CEC relationship properties exceed the exact policy limits",
            ));
        }
        let registry = sealed.custom_registry_source().ok_or_else(|| {
            Failure::unavailable("Exact CEC relationship registry provenance missing")
        })?;
        let mut record = BTreeMap::from([
            (
                "evidence".into(),
                Json::Array(vec![object([
                    ("kind".into(), string("cec_registry_source")),
                    ("source_ref".into(), at(registry, &["source_ref"]).clone()),
                    (
                        "content_digest".into(),
                        at(registry, &["content_digest"]).clone(),
                    ),
                ])]),
            ),
            ("record_kind".into(), string("canonical")),
            ("source_owner_id".into(), string(owner)),
            ("source_pointer".into(), string(&unit.selection.pointer)),
            (
                "canonical_source_ref".into(),
                string(&unit.selection.source_ref),
            ),
            ("provenance_classification".into(), string("explicit")),
        ]);
        let mut covered = BTreeSet::new();
        for rule in array(field_rules, "field_dispositions") {
            let key = text(rule, "semantic_field_key")
                .strip_prefix("relationship/extension#/")
                .ok_or_else(|| Failure::unavailable("Invalid exact relationship field selector"))?;
            let destination = at(
                catalog,
                &["destination_catalog", text(rule, "destination_ref")],
            );
            let name = text(destination, "path")
                .strip_prefix('/')
                .filter(|name| !name.contains('/'))
                .ok_or_else(|| Failure::unavailable("Invalid exact relationship destination"))?;
            if text(rule, "disposition") != "canonical_field_placement" || !covered.insert(key) {
                return Err(Failure::unavailable(
                    "Incompatible or duplicate exact relationship field disposition",
                ));
            }
            let raw = value
                .get(key)
                .ok_or_else(|| rejected("Missing qualified authored relationship field"))?;
            if record.insert(name.into(), raw.clone()).is_some() {
                return Err(Failure::unavailable(
                    "Relationship projection shadows an output",
                ));
            }
        }
        if covered.len() != value.as_object().unwrap().len() {
            return Err(Failure::unavailable(
                "Incomplete authored relationship field disposition",
            ));
        }
        let record = Json::Object(record);
        schema_validation::validate_fragment(&schemas, RECORD, "/oneOf/0", &record)
            .map_err(|error| rejected(error.message))?;
        if records.insert(id, record).is_some() {
            return Err(rejected("Duplicate canonical relationship UUID"));
        }
    }
    for unit in custom {
        let value = &unit.value;
        let entity = select_embedded_custom_definition(
            &resources[REGISTRY],
            basis,
            namespace,
            "entity",
            text(value, "entity_type"),
            at(value, &["qualification"]),
        )
        .map_err(|detail| Failure::one(Status::Rejected, "custom_qualification", detail))?;
        let participation = at(&entity, &["relationship_participation"]);
        for (direction, this_endpoint, counterparty) in [
            ("outbound", "from_entity_id", "to_entity_id"),
            ("inbound", "to_entity_id", "from_entity_id"),
        ] {
            let mut declared = BTreeMap::new();
            for rule in array(participation, direction) {
                let ty = text(rule, "relationship_type");
                if declared.insert(ty, (rule, 0_u64)).is_some() {
                    return Err(rejected("Competing CEC endpoint participation rules"));
                }
            }
            for relation in records
                .values()
                .filter(|record| text(record, this_endpoint) == text(value, "id"))
            {
                let (rule, count) = declared
                    .get_mut(text(relation, "relationship_type"))
                    .ok_or_else(|| {
                        rejected(format!(
                            "Undeclared {direction} participation for the qualified custom entity"
                        ))
                    })?;
                exact_endpoint(
                    source,
                    at(rule, &["target_types"]),
                    text(relation, counterparty),
                )?;
                *count += 1;
            }
            for (rule, count) in declared.into_values() {
                let minimum = at(rule, &["minimum"]).as_u64().ok_or_else(|| {
                    Failure::unavailable("Unrepresentable CEC participation minimum")
                })?;
                let maximum = at(rule, &["maximum"]);
                if maximum != &Json::Null && maximum.as_u64().is_none() {
                    return Err(Failure::unavailable(
                        "Unrepresentable CEC participation maximum",
                    ));
                }
                if text(rule, "ordering") != "not_material" && count != 0 {
                    return Err(Failure::unavailable(
                        "Material CEC participation ordering lacks a qualified collection rule",
                    ));
                }
                if count < minimum || maximum.as_u64().is_some_and(|maximum| count > maximum) {
                    return Err(rejected(format!("Exact {direction} CEC participation count violates the selected definition")));
                }
            }
        }
    }
    Ok(Projection(records.into_values().collect()))
}
