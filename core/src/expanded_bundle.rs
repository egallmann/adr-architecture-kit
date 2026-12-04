//! Deterministic projection and reopening of the exact expanded candidate.
use crate::{
    architecture_interpretation_v13::{lifecycle_carrier_for, qualified_schema_map},
    authoring_construction_v12::{array, at, text},
    candidate_authority::{Qualification, Status},
    expanded_candidate::PROFILE,
    expanded_normalization::{reference_findings, Output},
    materialization, object, schema_validation, string, Json,
};
use std::collections::BTreeMap;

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

pub(crate) fn compile(authority: &Qualification, normalized: &Output) -> Result<Json, String> {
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
    if model != &reopen(authority, &bundle)? {
        return Err("compiled projection differs from its qualified model".into());
    }
    Ok(bundle)
}

pub(crate) fn reopen(authority: &Qualification, bundle: &Json) -> Result<Json, String> {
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
    if !array(&model, "relationships").is_empty() || !array(&model, "unresolved").is_empty() {
        return Err("repository contains outputs outside the qualified profile".into());
    }
    let entities = array(&model, "entities");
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
        let (ty, schema_name, pointer) = match kind {
            "adr" => (
                "adr/logical".into(),
                "adr-logical",
                "/properties/alias_id".into(),
            ),
            "decision"
            | "invariant"
            | "capability"
            | "boundary"
            | "contract"
            | "gap"
            | "evidence_expectation"
            | "normative_proposition" => (
                format!("entity/{kind}"),
                "adr-common",
                format!("/definitions/{kind}/properties/alias_id"),
            ),
            _ => return Err("repository entity is outside the qualified source profile".into()),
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
        let same_source = |target: &Json| {
            let root_source = at(target, &["canonical_source"]);
            ["provider", "source_ref", "artifact_path", "content_digest"]
                .iter()
                .all(|field| at(root_source, &[*field]) == at(source, &[*field]))
        };
        let is_member = |root: &Json, property: &str| {
            let key = format!("adr/logical#/{property}");
            array(at(root, &["metadata", "semantic_extensions"]), &key)
                .iter()
                .any(|member| member == at(entity, &["id"]))
        };
        match kind {
            "adr" => (),
            "normative_proposition" => {
                let owner = at(entity, &["declaring_adr"]);
                if !entities.iter().any(|target| {
                    text(target, "entity_type") == "adr"
                        && same_source(target)
                        && is_member(target, "normative_propositions")
                        && ["id", "alias_id", "alias_name"]
                            .iter()
                            .all(|field| at(target, &[*field]) == at(owner, &[*field]))
                }) {
                    return Err("normative proposition has no exact declaring ADR".into());
                }
            }
            _ => {
                let owner = at(entity, &["metadata", "ai_lifecycle_provenance"]);
                let rule = array(ownership, "rows")
                    .iter()
                    .find(|row| {
                        text(row, "declaring_adr_semantic_type") == "adr/logical"
                            && text(row, "child_semantic_type") == ty
                    })
                    .ok_or("missing exact entity ownership rule")?;
                let property = text(rule, "source_instance_pattern")
                    .strip_prefix('/')
                    .and_then(|path| path.strip_suffix("/*"))
                    .ok_or("unexpected ownership pattern in logical profile")?;
                if !entities.iter().any(|target| {
                    text(target, "entity_type") == "adr"
                        && same_source(target)
                        && is_member(target, property)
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
    )
    .finish()
    {
        return Err(format!(
            "repository reference closure: {}",
            failure.evidence().1
        ));
    }
    Ok(model)
}
