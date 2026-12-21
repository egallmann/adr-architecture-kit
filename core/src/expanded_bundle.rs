//! Deterministic projection and reopening of the exact expanded candidate.
use crate::{
    architecture_interpretation_v13::{lifecycle_carrier_for, qualified_schema_map},
    authoring_construction_v12::{array, at, text},
    candidate_authority::{Qualification, Status},
    expanded_candidate::PROFILE,
    expanded_normalization::{
        normalize_repository, normalized_type, project_topology, reference_findings, Output,
        validate_alias_ownership, TopologyProjection, RECIPE_KEY,
    },
    identity_representation::{self as identity, Inputs, SealedSources},
    materialization, object, schema_validation, string, Json,
};
use std::collections::{BTreeMap, BTreeSet};

const MODEL: &str = "normalized-model/2.5/schema/normalized-architecture-model.schema";
const OWNERSHIP: &str = "architecture-interpretation/1.5/expanded-source-ownership";
const REGISTRIES: [(&str, &str, &str); 3] = [
    (
        "entities",
        "normalized_entity_registry",
        "normalized-entity-registry",
    ),
    (
        "relationships",
        "relationship_registry",
        "relationship-registry",
    ),
    ("unresolved", "unresolved_registry", "unresolved-registry"),
];

fn selection(authority: &Qualification) -> Result<Json, String> {
    if authority.status() != Status::AuthorityQualified {
        return Err("repository authority is unavailable".into());
    }
    Ok(object(authority.authorities().iter().map(|selected| {
        (selected.family.clone(), string(&selected.fingerprint))
    })))
}

pub(crate) fn compile(
    authority: &Qualification,
    normalized: &Output,
    source: &SealedSources,
) -> Result<Json, String> {
    let model = &normalized.model;
    let mut header = model.as_object().ok_or("invalid normalized model")?.clone();
    let mut documents = BTreeMap::new();
    let mut manifest = BTreeMap::new();
    for (name, kind, _) in REGISTRIES {
        let payload = header
            .remove(name)
            .ok_or("normalized model missing required collection")?;
        let document = object([
            ("schema_version".into(), string("2.5")),
            ("type".into(), string(kind)),
            (name.into(), payload),
        ]);
        manifest.insert(
            name.into(),
            string(materialization::digest_json(&document)?),
        );
        documents.insert(name.into(), document);
    }
    documents.insert(
        "index".into(),
        object([
            ("profile".into(), string(PROFILE)),
            ("authority".into(), selection(authority)?),
            ("model".into(), Json::Object(header)),
            ("registries".into(), Json::Object(manifest)),
        ]),
    );
    let bundle = Json::Object(documents);
    if model != &read_bundle(authority, &bundle, source)? {
        return Err("compiled projection differs from its qualified model".into());
    }
    Ok(bundle)
}

pub(crate) fn reopen(
    authority: &Qualification,
    bundle: &Json,
    input: Inputs<'_>,
    source: &SealedSources,
) -> Result<Json, String> {
    let observed = read_bundle(authority, bundle, source)?;
    // Derive the expected model from the separately supplied sealed source, not
    // from any repository record, digest, or claimed source evidence.
    let selections = identity::select_all(input, source)
        .map_err(|findings| format!("repository source selection: {findings:?}"))?;
    let expected = normalize_repository(input, source, &selections)
        .map_err(|failure| format!("repository source replay: {}", failure.evidence().1))?;
    for (key, _, _) in REGISTRIES {
        if at(&expected.model, &[key]) != at(&observed, &[key]) {
            return Err(format!(
                "repository {key} differ from the exact source collection"
            ));
        }
    }
    if expected.model != observed {
        return Err("repository model metadata differs from the exact source replay".into());
    }
    Ok(observed)
}

fn read_bundle(
    authority: &Qualification,
    bundle: &Json,
    source: &SealedSources,
) -> Result<Json, String> {
    let index = at(bundle, &["index"]);
    if text(index, "profile") != PROFILE
        || at(index, &["authority"]) != &selection(authority)?
        || index.as_object().map(BTreeMap::len) != Some(4)
    {
        return Err("repository profile or exact authority mismatch".into());
    }
    let manifest = at(index, &["registries"]);
    if bundle.as_object().map(BTreeMap::len) != Some(4)
        || manifest.as_object().map(BTreeMap::len) != Some(REGISTRIES.len())
    {
        return Err("unexpected repository artifact set".into());
    }
    let schemas = qualified_schema_map(authority.resources())?;
    let mut model = at(index, &["model"])
        .as_object()
        .ok_or("invalid index model header")?
        .clone();
    for (name, _, schema_name) in REGISTRIES {
        let document = at(bundle, &[name]);
        if text(manifest, name) != materialization::digest_json(document)? {
            return Err(format!("{name} registry digest mismatch"));
        }
        let key = format!("normalized-model/2.5/schema/{schema_name}.schema");
        schema_validation::validate(&schemas, &key, document)
            .map_err(|error| format!("{name}: {}: {}", error.path, error.message))?;
        if model
            .insert(name.into(), at(document, &[name]).clone())
            .is_some()
        {
            return Err("index shadows a registry".into());
        }
    }
    let fingerprint = model
        .remove("fingerprint")
        .ok_or("model fingerprint missing")?;
    if fingerprint.as_str() != Some(&materialization::digest_json(&Json::Object(model.clone()))?) {
        return Err("normalized model fingerprint mismatch".into());
    }
    model.insert("fingerprint".into(), fingerprint);
    let model = Json::Object(model);
    schema_validation::validate(&schemas, MODEL, &model)
        .map_err(|error| format!("model: {}: {}", error.path, error.message))?;
    if at(&model, &["scope_root"]) != at(source.context(), &["scope_root"]) {
        return Err("repository does not match the independently supplied source scope".into());
    }
    let namespace = text(&model, "architecture_namespace");
    let check = crate::validate_repository_for(
        &object([
            ("core_contract_version".into(), string(crate::VERSION)),
            ("operation".into(), string("open_repository")),
            ("model_version".into(), string("2.5")),
            ("architecture_namespace".into(), string(namespace)),
            ("entities".into(), at(&model, &["entities"]).clone()),
        ]),
        true,
    );
    if at(&check, &["success"]).as_bool() != Some(true) {
        return Err(format!(
            "repository identity: {:?}",
            at(&check, &["diagnostics"])
        ));
    }
    if !array(&model, "unresolved").is_empty()
        && text(
            at(
                &authority.resources()[RECIPE_KEY],
                &["repository_topology_unresolved"],
            ),
            "operation",
        ) != "owner_local_topology_missing_key"
    {
        return Err("repository contains outputs outside the qualified profile".into());
    }
    let entities = array(&model, "entities");
    let canonical_relationships = array(&model, "relationships")
        .iter()
        .filter(|record| text(record, "record_kind") == "canonical");
    validate_alias_ownership(entities.iter().chain(canonical_relationships))?;
    let ownership = authority
        .resources()
        .get(OWNERSHIP)
        .ok_or("missing ownership authority")?;
    let ownership_digest = materialization::digest_json(ownership)?;
    let ai = authority
        .authorities()
        .iter()
        .find(|selected| selected.family == "architecture-interpretation")
        .ok_or("missing interpretation authority")?;
    let mut occurrences = Vec::new();
    for entity in entities {
        let alias = at(entity, &["alias_id"]);
        let alias_id = text(entity, "alias_id");
        if text(entity, "alias_ref") != format!("{alias_id}:{}", text(entity, "alias_name"))
            || materialization::canonical_entity_uri(namespace, text(entity, "id"))?
                != text(entity, "uri")
        {
            return Err("invalid literal canonical identity presentation".into());
        }
        let kind = text(entity, "entity_type");
        let ty = normalized_type(entity).ok_or("invalid repository source type")?;
        if !array(&authority.resources()[RECIPE_KEY], "rows")
            .iter()
            .any(|row| text(row, "semantic_type") == ty)
        {
            return Err("repository entity is outside the qualified source profile".into());
        }
        let (schema_name, pointer) = if let Some(adr_type) = ty.strip_prefix("adr/") {
            (format!("adr-{adr_type}"), "/properties/alias_id".into())
        } else {
            (
                "adr-common".into(),
                format!(
                    "/definitions/{}/properties/alias_id",
                    if ty == "entity/extension" {
                        "custom_entity"
                    } else {
                        kind
                    }
                ),
            )
        };
        let fields = entity.as_object().ok_or("invalid normalized entity")?;
        let fingerprint = if kind == "normative_proposition" {
            materialization::normative_proposition_fingerprint(fields)
        } else {
            materialization::regular_entity_fingerprint(fields)
        };
        if fingerprint != text(entity, "entity_fingerprint") {
            return Err("entity fingerprint mismatch".into());
        }
        let source = at(entity, &["canonical_source"]);
        if ty == "adr/physical-system" {
            let extensions = at(entity, &["metadata", "semantic_extensions"]);
            if let Some(components) =
                extensions.get("adr/physical-system#/component_topology/components")
            {
                schema_validation::validate_fragment(
                    &schemas,
                    "authoring/1.8/schema/adr-physical-system.schema",
                    "/properties/component_topology/properties/components",
                    components,
                )
                .map_err(|error| {
                    format!("topology components: {}: {}", error.path, error.message)
                })?;
            }
        }
        let same_source = |target: &Json| {
            let root_source = at(target, &["canonical_source"]);
            ["provider", "source_ref", "artifact_path", "content_digest"]
                .iter()
                .all(|field| at(root_source, &[*field]) == at(source, &[*field]))
        };
        let is_member = |parent: &Json, property: &str, child: &Json| {
            let Some(parent_type) = normalized_type(parent) else {
                return false;
            };
            let key = format!("{parent_type}#/{property}");
            array(at(parent, &["metadata", "semantic_extensions"]), &key)
                .iter()
                .filter(|member| *member == at(child, &["id"]))
                .count()
                == 1
        };
        match kind {
            "adr" => (),
            "normative_proposition" => {
                let owner = at(entity, &["declaring_adr"]);
                if !entities.iter().any(|target| {
                    text(target, "entity_type") == "adr"
                        && same_source(target)
                        && is_member(target, "normative_propositions", entity)
                        && ["id", "alias_id", "alias_name"]
                            .iter()
                            .all(|field| at(target, &[*field]) == at(owner, &[*field]))
                }) {
                    return Err("normative proposition has no exact declaring ADR".into());
                }
            }
            _ => {
                let owner = at(entity, &["metadata", "ai_lifecycle_provenance"]);
                let declaring_type = text(owner, "declaring_adr_semantic_type");
                let rule = array(ownership, "rows")
                    .iter()
                    .find(|row| {
                        text(row, "declaring_adr_semantic_type") == declaring_type
                            && text(row, "child_semantic_type") == ty
                            && at(row, &["rule_id"]) == at(owner, &["ownership_rule", "rule_id"])
                    })
                    .ok_or("missing exact entity ownership rule")?;
                let path: Vec<_> = text(rule, "source_instance_pattern")
                    .trim_start_matches('/')
                    .split('/')
                    .collect();
                if !entities.iter().any(|target| {
                    text(target, "entity_type") == "adr"
                        && normalized_type(target).as_deref() == Some(declaring_type)
                        && same_source(target)
                        && match path.as_slice() {
                            [slot] | [slot, "*"] => is_member(target, slot, entity),
                            [outer, "*", inner, "*"] => {
                                entities
                                    .iter()
                                    .filter(|parent| {
                                        normalized_type(parent).as_deref()
                                            == Some(text(rule, "parent_semantic_type"))
                                            && same_source(parent)
                                            && is_member(target, outer, parent)
                                            && is_member(parent, inner, entity)
                                    })
                                    .count()
                                    == 1
                            }
                            _ => false,
                        }
                        && at(target, &["id"]) == at(owner, &["declaring_adr_id"])
                        && at(target, &["lifecycle_stage"]) == at(entity, &["lifecycle_stage"])
                        && &lifecycle_carrier_for(
                            rule,
                            at(target, &["id"]),
                            &ai.fingerprint,
                            &ownership_digest,
                            &ai.version,
                            OWNERSHIP,
                        ) == owner
                }) {
                    return Err("entity has no exact declaring ADR and lifecycle".into());
                }
            }
        }
        schema_validation::validate_fragment(
            &schemas,
            &format!("authoring/1.8/schema/{schema_name}.schema"),
            &pointer,
            alias,
        )
        .map_err(|error| format!("alias: {}: {}", error.path, error.message))?;
        occurrences.push((ty, text(entity, "id"), entity));
    }
    if let Err(failure) = reference_findings(
        occurrences
            .iter()
            .map(|(ty, id, entity)| (ty.as_str(), *id, *entity)),
        true,
        false,
    )
    .finish()
    {
        return Err(format!(
            "repository reference closure: {}",
            failure.evidence().1
        ));
    }
    let mut occurrences_by_owner = BTreeMap::<&str, BTreeSet<usize>>::new();
    let mut canonical_by_owner = BTreeMap::<&str, BTreeMap<usize, &str>>::new();
    let mut canonical_ids = BTreeSet::new();
    let outputs = array(&model, "relationships")
        .iter()
        .map(|record| (record, false))
        .chain(
            array(&model, "unresolved")
                .iter()
                .map(|record| (record, true)),
        );
    for (record, unresolved) in outputs {
        let owner = text(
            record,
            if unresolved {
                "subject"
            } else {
                "source_owner_id"
            },
        );
        if !unresolved && text(record, "record_kind") == "canonical" {
            let id = text(record, "id");
            let root = entities
                .iter()
                .find(|entity| text(entity, "id") == owner && text(entity, "entity_type") == "adr")
                .ok_or("canonical relationship has no declaring ADR")?;
            let index = text(record, "source_pointer")
                .strip_prefix("/extension_relationships/")
                .and_then(|suffix| suffix.parse::<usize>().ok())
                .ok_or("invalid canonical relationship source locator")?;
            let registry = source
                .custom_registry_source()
                .ok_or("exact CEC registry evidence missing")?;
            let expected_evidence = object([
                ("kind".into(), string("cec_registry_source")),
                ("source_ref".into(), at(registry, &["source_ref"]).clone()),
                (
                    "content_digest".into(),
                    at(registry, &["content_digest"]).clone(),
                ),
            ]);
            if text(record, "canonical_source_ref")
                != text(at(root, &["canonical_source"]), "source_ref")
                || text(record, "provenance_classification") != "explicit"
                || array(record, "evidence") != [expected_evidence]
                || !["from_entity_id", "to_entity_id"].into_iter().all(|role| {
                    entities
                        .iter()
                        .any(|entity| text(entity, "id") == text(record, role))
                })
                || entities.iter().any(|entity| text(entity, "id") == id)
                || !canonical_ids.insert(id)
                || canonical_by_owner
                    .entry(owner)
                    .or_default()
                    .insert(index, id)
                    .is_some()
            {
                return Err("canonical relationship contradicts exact identity, endpoint, owner or provenance evidence".into());
            }
            continue;
        }
        let root = entities
            .iter()
            .find(|entity| {
                text(entity, "id") == owner
                    && normalized_type(entity).as_deref() == Some("adr/physical-system")
            })
            .ok_or("topology relationship has no physical owner")?;
        let fields = at(root, &["metadata", "semantic_extensions"]);
        let components = array(fields, "adr/physical-system#/component_topology/components");
        let source_ref = text(at(root, &["canonical_source"]), "source_ref");
        let index = text(record, "source_pointer")
            .strip_prefix("/component_topology/relationships/")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .ok_or("invalid topology occurrence locator")?;
        let authored = if unresolved {
            at(record, &["details", "authored"])
        } else {
            let evidence = array(record, "evidence");
            if evidence.len() != 1 {
                return Err("ambiguous topology occurrence or evidence".into());
            }
            &evidence[0]
        };
        if !occurrences_by_owner.entry(owner).or_default().insert(index) {
            return Err("ambiguous topology occurrence or evidence".into());
        }
        schema_validation::validate_fragment(
            &schemas,
            "authoring/1.8/schema/adr-physical-system.schema",
            "/properties/component_topology/properties/relationships/items",
            authored,
        )
        .map_err(|error| format!("topology relationship: {}: {}", error.path, error.message))?;
        let expected = match (
            project_topology(owner, source_ref, components, index, authored)?,
            unresolved,
        ) {
            (TopologyProjection::Relationship(value), false)
            | (TopologyProjection::Unresolved(value), true) => value,
            _ => return Err("repository topology resolution disagrees with owner evidence".into()),
        };
        if record != &expected {
            return Err(
                "topology relationship disagrees with owner, projection or provenance".into(),
            );
        }
    }
    if occurrences_by_owner
        .values()
        .any(|indices| !indices.iter().copied().eq(0..indices.len()))
    {
        return Err("noncontiguous topology occurrences".into());
    }
    for owner in entities
        .iter()
        .filter(|entity| text(entity, "entity_type") == "adr")
    {
        let ty = normalized_type(owner).ok_or("invalid normalized relationship owner type")?;
        let member_key = format!("{ty}#/{}", crate::expanded_relationships::MEMBERS);
        let authored = array(at(owner, &["metadata", "semantic_extensions"]), &member_key);
        let id = text(owner, "id");
        let actual = canonical_by_owner.remove(id).unwrap_or_default();
        if actual.len() != authored.len()
            || !actual.iter().enumerate().all(|(position, (index, id))| {
                position == *index && authored[position].as_str() == Some(id)
            })
        {
            return Err(
                "canonical relationship collection differs from declaring ADR members".into(),
            );
        }
    }
    if !canonical_by_owner.is_empty() {
        return Err("unaccounted canonical relationship owner".into());
    }
    Ok(model)
}
