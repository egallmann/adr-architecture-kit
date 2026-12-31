//! Opt-in qualification transport. The released dispatcher has no route here.
use crate::{
    alias_allocation::{self, Claim, Family, Mode, Policy, Watermarks},
    authoring_construction_v12::{array, at, canonical, text},
    candidate_authority::{self, Bundle, Qualification, Status},
    candidate_source::{self, CandidateSourceSelector},
    expanded_bundle, expanded_construction as construction, expanded_normalization,
    expanded_outcomes::{Failure, Status as Outcome},
    identity_representation::{self as identity, Inputs, OriginalSource, SealedSources},
    number, object, string, Json,
};
use std::collections::BTreeSet;

pub(crate) const PROFILE: &str = "expanded-alias-candidate";

fn bundle(value: &Json) -> Bundle<'_> {
    Bundle {
        definition: at(value, &["definition"]),
        resources: array(value, "resources"),
    }
}

fn seal(input: Inputs<'_>, sources: &Json) -> Result<SealedSources, Failure> {
    let originals = sources
        .as_array()
        .ok_or("source set must be an array")?
        .iter()
        .map(|source| {
            let source_ref = text(source, "source_ref");
            let document = source.get("document").ok_or("missing source document")?;
            if source_ref.is_empty() || source.as_object().map(|value| value.len()) != Some(2) {
                return Err("invalid source document locator".into());
            }
            let kind = match text(document, "adr_type") {
                kind @ ("logical" | "physical-system" | "physical-component") => kind,
                _ => return Err("invalid authored ADR type".into()),
            };
            let selector = CandidateSourceSelector {
                canonical_resource_key: format!("authoring/1.8/schema/adr-{kind}.schema"),
                json_pointer: String::new(),
            };
            Ok(OriginalSource {
                source_ref: source_ref.into(),
                artifact_kind: "authoring_document".into(),
                bytes: candidate_source::render_source(&selector, document)?,
                selector,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(identity::seal_sources(
        input,
        &originals,
        Some(construction::PROVIDER),
    )?)
}

fn source_basis(sources: &SealedSources) -> Result<Json, String> {
    let basis = sources.basis();
    Ok(object([
        ("digest".into(), string(sources.revision_basis_digest()?)),
        (
            "roots".into(),
            Json::Array(
                basis
                    .artifacts
                    .iter()
                    .map(|artifact| {
                        object([
                            ("source_ref".into(), string(&artifact.source_ref)),
                            ("content_digest".into(), string(&artifact.content_digest)),
                            ("source_contract".into(), artifact.source_contract.clone()),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn artifacts(
    authority: &Qualification,
    output: &expanded_normalization::Output,
    source: &SealedSources,
) -> Result<Json, String> {
    let bundle = expanded_bundle::compile(authority, output, source)?;
    let documents = bundle
        .as_object()
        .ok_or("compiled bundle must be an object")?;
    Ok(object(documents.iter().map(|(name, document)| {
        (
            format!("expanded-candidate-{name}.json"),
            string(canonical(document) + "\n"),
        )
    })))
}

fn compiled_documents(input: &Json) -> Result<Json, String> {
    let files = input
        .as_object()
        .ok_or("compiled artifacts must be an object")?;
    if files.len() != 4 {
        return Err("unexpected repository artifact set".into());
    }
    let documents = ["index", "entities", "relationships", "unresolved"]
        .into_iter()
        .map(|name| {
            let value = files
                .get(&format!("expanded-candidate-{name}.json"))
                .and_then(Json::as_str)
                .ok_or("missing compiled artifact")?;
            let parsed = serde_json::from_str(value).map_err(|e| format!("{name}: {e}"))?;
            if value != canonical(&parsed) + "\n" {
                return Err(format!("{name} differs from canonical artifact bytes"));
            }
            Ok((name.to_owned(), parsed))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(object(documents))
}

fn prepare_aliases(
    input: Inputs<'_>,
    sources: &[Json],
    prepared: &mut [Json],
    allocation: &Json,
) -> Result<Json, Failure> {
    let policy = match text(allocation, "policy") {
        "inventory" => Policy::Inventory,
        "observed" => Policy::Observed,
        _ => return Err("invalid allocation policy".into()),
    };
    let register = allocation
        .get("watermarks")
        .ok_or("missing allocation register selection")?;
    if allocation.as_object().map(|value| value.len()) != Some(2) {
        return Err("invalid allocation selection".into());
    }
    let retained = if register == &Json::Null {
        None
    } else {
        let values = register.as_object().ok_or("invalid allocation register")?;
        let parsed = values
            .iter()
            .map(|(name, value)| {
                let family = Family::FAMILIES
                    .into_iter()
                    .find(|family| family.prefix() == name)
                    .ok_or("unsupported allocation family")?;
                let value = value.as_u64().ok_or("invalid numeric watermark")?;
                Ok((family, value))
            })
            .collect::<Result<Watermarks, &str>>()?;
        Some(parsed)
    };
    let combined = Json::Array(sources.iter().chain(prepared.iter()).cloned().collect());
    let sealed = seal(input, &combined)?;
    let (_, units) = identity::sealed_units(input, &sealed)?;
    let working: BTreeSet<_> = sources
        .iter()
        .map(|source| text(source, "source_ref"))
        .collect();
    let rows: Vec<_> = units
        .iter()
        .filter_map(|unit| {
            let alias = text(&unit.value, "alias_id");
            let family = Family::of_unit(&unit.selection.semantic_type, alias)?;
            Some((
                !working.contains(unit.selection.source_ref.as_str()),
                family,
                text(&unit.value, "id"),
                alias,
                &unit.selection,
            ))
        })
        .collect();
    let occupied: BTreeSet<_> = rows
        .iter()
        .filter(|(incoming, _, _, _, _)| !incoming)
        .map(|(_, family, _, alias, _)| (*family, *alias))
        .collect();
    let mut claims = Vec::new();
    for &(incoming, family, id, alias, _) in &rows {
        claims.push(Claim {
            family,
            id,
            alias: if incoming && occupied.contains(&(family, alias)) {
                None
            } else {
                Some(alias)
            },
        });
    }
    let plan =
        alias_allocation::reconcile(&claims, &[], retained.as_ref(), policy, Mode::PlanRepair)
            .map_err(|error| Failure::from(format!("curated allocation conflict: {error:?}")))?;
    for (incoming, _, id, _, selection) in rows {
        if let Some(replacement) = plan.repairs.get(id) {
            if !incoming {
                return Err("working aliases require separate authorized repair".into());
            }
            let occurrence = prepared
                .iter_mut()
                .find(|source| text(source, "source_ref") == selection.source_ref)
                .and_then(Json::as_object_mut)
                .and_then(|source| source.get_mut("document"))
                .and_then(|document| identity::occurrence_mut(document, &selection.pointer))
                .ok_or("qualified alias repair occurrence is missing")?;
            if text(occurrence, "id") != id {
                return Err("canonical identity changed at the qualified alias occurrence".into());
            }
            occurrence
                .as_object_mut()
                .ok_or("qualified alias repair occurrence is not an object")?
                .insert("alias_id".into(), string(replacement));
        }
    }
    Ok(object(plan.watermarks.into_iter().map(
        |(family, value)| (family.prefix().into(), number(value)),
    )))
}

fn request_sources(
    input: Inputs<'_>,
    sources: &Json,
    request: &Json,
) -> Result<SealedSources, Failure> {
    let source = seal(input, sources)?;
    match (request.get("custom_basis"), request.get("project_metadata")) {
        (None, None) => Ok(source),
        (Some(basis), Some(project)) => Ok(identity::bind_custom_scope(source, project, basis)?),
        _ => Err("CEC registry scope requires both exact selection and project metadata".into()),
    }
}

fn evaluate(
    input: Inputs<'_>,
    authority: &Qualification,
    operation: &str,
    request: &Json,
) -> Result<Json, Failure> {
    let field = |name| request.get(name).ok_or_else(|| format!("missing {name}"));
    match operation {
        "prepare_curated_sources" if request.as_object().map(|r| r.len()) == Some(3) => {
            let mut sources = field("working_sources")?
                .as_array()
                .ok_or("invalid working source set")?
                .clone();
            let schemas =
                crate::architecture_interpretation_v13::qualified_schema_map(authority.resources())
                    .map_err(Failure::unavailable)?;
            let inputs = field("curated_sources")?
                .as_array()
                .ok_or("invalid curated source set")?;
            if inputs.is_empty() {
                return Err("select at least one curated source".into());
            }
            let mut prepared = Vec::new();
            for input in inputs {
                let document = input.get("document").ok_or("missing curated document")?;
                let locator = text(input, "source_ref");
                if locator.is_empty()
                    || input.as_object().map(|value| value.len()) != Some(2)
                    || text(document, "adr_type") != "logical"
                    || text(document, "status") != "proposed"
                {
                    return Err("expected exact proposed curated logical source".into());
                }
                crate::schema_validation::validate(
                    &schemas,
                    "authoring/1.7/schema/adr-logical.schema",
                    document,
                )
                .map_err(|error| Failure::from(format!("{}: {}", error.path, error.message)))?;
                let mut revised = document
                    .as_object()
                    .ok_or("invalid curated document")?
                    .clone();
                revised.insert("schema_version".into(), string("1.8"));
                prepared.push(object([
                    ("source_ref".into(), string(locator)),
                    ("document".into(), Json::Object(revised)),
                ]));
            }
            let watermarks = prepare_aliases(input, &sources, &mut prepared, field("allocation")?)?;
            sources.extend(prepared.iter().cloned());
            let source = seal(input, &Json::Array(sources))?;
            let selections = identity::select_all(input, &source)?;
            let output = expanded_normalization::normalize(input, &source, &selections)?;
            // Apply the same identity, ownership, alias and reference integrity checks
            // as the ordinary candidate compilation/reopening path.
            expanded_bundle::compile(authority, &output, &source).map_err(Failure::unavailable)?;
            Ok(object([
                ("sources".into(), Json::Array(prepared)),
                ("source_basis".into(), source_basis(&source)?),
                ("watermarks".into(), watermarks),
            ]))
        }
        "compile_architecture" | "validate_authoring"
            if request.as_object().is_some_and(|request| {
                request.len() == 1
                    || (request.len() == 3
                        && request.contains_key("custom_basis")
                        && request.contains_key("project_metadata"))
            }) =>
        {
            let source = request_sources(input, field("sources")?, request)?;
            let selections = identity::select_all(input, &source)?;
            if operation == "validate_authoring" {
                expanded_normalization::normalize(input, &source, &selections)?;
                return Ok(object([("source_basis".into(), source_basis(&source)?)]));
            }
            let output = expanded_normalization::normalize_repository(input, &source, &selections)?;
            Ok(object([
                ("source_basis".into(), source_basis(&source)?),
                (
                    "artifacts".into(),
                    artifacts(authority, &output, &source).map_err(Failure::unavailable)?,
                ),
                ("model".into(), output.model),
            ]))
        }
        "construct_authoring_set"
            if request.as_object().is_some_and(|r| {
                r.len() == 5
                    || (r.len() == 7
                        && r.contains_key("custom_basis")
                        && r.contains_key("project_metadata"))
            }) =>
        {
            let accepted = request_sources(input, field("sources")?, request)?;
            let string_field = |name| {
                field(name)?
                    .as_str()
                    .ok_or_else(|| format!("invalid {name}"))
            };
            let result = construction::revise(
                input,
                &accepted,
                string_field("accepted_digest")?,
                string_field("root_id")?,
                string_field("context")?,
                match (request.get("proposition"), request.get("system")) {
                    (Some(proposition), None) => {
                        construction::Revision::InsertProposition(proposition)
                    }
                    (None, Some(system)) => construction::Revision::System(system),
                    _ => return Err("select exactly one qualified revision operation".into()),
                },
            )?;
            Ok(object([
                ("outcome".into(), string("Constructed")),
                ("accepted_basis".into(), source_basis(&accepted)?),
                ("candidate_basis".into(), source_basis(&result.proposed)?),
                (
                    "equal_semantic_ledger_entries".into(),
                    number(result.entries as u64),
                ),
                (
                    "qualified_destinations".into(),
                    number(result.output.destinations.len() as u64),
                ),
                (
                    "artifacts".into(),
                    artifacts(authority, &result.output, &result.proposed)
                        .map_err(Failure::unavailable)?,
                ),
                ("model".into(), result.output.model),
            ]))
        }
        "open_repository"
            if request.as_object().is_some_and(|r| {
                r.len() == 2
                    || (r.len() == 4
                        && r.contains_key("custom_basis")
                        && r.contains_key("project_metadata"))
            }) =>
        {
            let bundle = compiled_documents(field("artifacts")?)?;
            let source = request_sources(input, field("sources")?, request)?;
            Ok(object([(
                "model".into(),
                expanded_bundle::reopen(authority, &bundle, input, &source)?,
            )]))
        }
        _ => Err("invalid expanded candidate operation or request fields".into()),
    }
}

fn failed(status: &str, message: &str) -> Json {
    object([
        ("profile".into(), string(PROFILE)),
        ("success".into(), Json::Bool(false)),
        ("outcome".into(), string(status)),
        ("message".into(), string(message)),
    ])
}

pub(crate) fn execute(envelope: &Json) -> Json {
    if envelope.as_object().map(|r| r.len()) != Some(4)
        || text(envelope, "core_contract_version") != PROFILE
    {
        return failed("Rejected", "invalid expanded candidate envelope");
    }
    let supplied = at(envelope, &["authority"]);
    if supplied.as_object().map(|object| object.len()) != Some(3) {
        return failed("Rejected", "invalid expanded candidate authority tuple");
    }
    let input = Inputs {
        ai: bundle(at(supplied, &["architecture_interpretation"])),
        acc: bundle(at(supplied, &["authoring_construction"])),
        nm: bundle(at(supplied, &["normalized_model"])),
    };
    let authority = candidate_authority::qualify(input.nm, input.ai, input.acc);
    if authority.status() != Status::AuthorityQualified {
        let mut failure = Failure::default();
        for finding in authority.findings() {
            failure.extend(Failure::one(
                if finding.status == Status::Rejected {
                    Outcome::Rejected
                } else {
                    Outcome::Unavailable
                },
                &finding.key,
                format!("{}: {}", finding.code, finding.detail),
            ));
        }
        return failed_with_evidence(failure);
    }
    let operation = text(envelope, "operation");
    match evaluate(input, &authority, operation, at(envelope, &["request"])) {
        Ok(result) => object([
            ("profile".into(), string(PROFILE)),
            ("operation".into(), string(operation)),
            ("success".into(), Json::Bool(true)),
            ("result".into(), result),
        ]),
        Err(failure) => failed_with_evidence(failure),
    }
}

fn failed_with_evidence(failure: Failure) -> Json {
    let (status, message, diagnostics) = failure.evidence();
    let mut response = failed(status, message);
    response
        .as_object_mut()
        .unwrap()
        .insert("diagnostics".into(), diagnostics);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candidate_authority::tests::bundles;
    use serde_json::{json, Value};

    #[test]
    fn custom_fields_require_the_independent_exact_registry() {
        use crate::architecture_interpretation_v13::{project_native_fields, Authority};
        use crate::authoring_construction_orchestration::base64_encode;
        use sha2::{Digest, Sha256};

        let (definitions, resources) = bundles();
        let authority = json!({
            "normalized_model": {"definition": definitions[0], "resources": resources[0]},
            "architecture_interpretation": {"definition": definitions[1], "resources": resources[1]},
            "authoring_construction": {"definition": definitions[2], "resources": resources[2]},
        });
        let resources: Json = serde_json::from_value(authority.clone()).unwrap();
        let input = Inputs {
            ai: bundle(at(&resources, &["architecture_interpretation"])),
            acc: bundle(at(&resources, &["authoring_construction"])),
            nm: bundle(at(&resources, &["normalized_model"])),
        };
        let q = candidate_authority::qualify(input.nm, input.ai, input.acc);
        assert_eq!(q.status(), Status::AuthorityQualified);
        let registry_bytes = include_bytes!(
            "../../tests/fixtures/custom-entity-v1.0/valid-observation-registry.json"
        );
        let registry: Value = serde_json::from_slice(registry_bytes).unwrap();
        let definition = &registry["definitions"][0];
        let fields = [
            "semantic_kind",
            "semantic_type",
            "consumer_namespace",
            "contract_version",
            "contract_fingerprint",
        ];
        let qualification = Value::Object(
            fields
                .into_iter()
                .map(|key| (key.into(), definition[key].clone()))
                .collect(),
        );
        let source_ref = "consumer-registry.json";
        let mut selected = qualification.as_object().unwrap().clone();
        selected.insert(
            "definition_source".into(),
            json!(format!("{source_ref}#/definitions/0")),
        );
        selected.insert(
            "definition_digest".into(),
            json!(crate::materialization::digest_json(
                &serde_json::from_value(definition.clone()).unwrap()
            )
            .unwrap()),
        );
        let relation_definition = &registry["definitions"][1];
        let relation_qualification = Value::Object(
            fields.into_iter().map(|key| (key.into(), relation_definition[key].clone())).collect()
        );
        let mut relation_selection = relation_qualification.as_object().unwrap().clone();
        relation_selection.insert("definition_source".into(), json!(format!("{source_ref}#/definitions/1")));
        relation_selection.insert("definition_digest".into(), json!(crate::materialization::digest_json(
            &serde_json::from_value(relation_definition.clone()).unwrap()).unwrap()));
        let custom_basis = json!({
            "selected_definitions": [selected, relation_selection],
            "registry_source": {
                "source_ref": source_ref,
                "content_digest": format!("sha256:{:x}", Sha256::digest(registry_bytes)),
                "source_bytes": base64_encode(registry_bytes),
            }
        });
        let custom = json!({
            "id": "019109a0-b1c2-7def-8a00-11223344ab12",
            "alias_id": "XENT-10000",
            "alias_name": "observation",
            "entity_type": "example:observation",
            "qualification": qualification,
            "properties": {"observation_code": "C01"},
            "rationale": "Record the evidence observation.",
            "existence_state": "retired"
        });
        let engine = Authority::from_candidate_source(&q, "1.8").unwrap();
        let projected = project_native_fields(
            &engine,
            "entity/extension",
            &serde_json::from_value(custom.clone()).unwrap(),
        );
        assert!(projected.findings.is_empty(), "{:?}", projected.findings);
        let placements = &projected.units[0].placements;
        assert_eq!(placements["/extension/existence_state"], string("retired"));
        assert_eq!(
            placements["/extension/qualification"],
            serde_json::from_value(custom["qualification"].clone()).unwrap()
        );
        assert_eq!(placements["/entity_type"], string("example:observation"));
        assert!(placements.get("/lifecycle_stage").is_none());

        let fixture: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-alias-snapshots.json"
        ))
        .unwrap();
        let mut sources = fixture["accepted"]
            .as_array()
            .unwrap()
            .iter()
            .map(|source| {
                let mut document = source[1].clone();
                document["schema_version"] = json!("1.8");
                json!({"source_ref":source[0],"document":document})
            })
            .collect::<Vec<_>>();
        let target = json!({
            "id": "019109a0-b1c2-7def-8a00-11223344ab70",
            "alias_id": "CAP-10000", "alias_name": "observe-test",
            "name": "Observe", "description": "Observe the system."
        });
        let mut relationship = json!({
            "id": "019109a0-b1c2-7def-8a00-11223344ab72",
            "alias_id": "XREL-10002", "alias_name": "observes-capability",
            "relationship_type": "example:observes", "qualification": relation_qualification,
            "from_entity_id": custom["id"], "to_entity_id": target["id"],
            "properties": {}, "rationale": "Record an explicit observation."
        });
        let first_id = relationship["id"].clone();
        let mut alternate = relationship.clone();
        alternate["id"] = json!("019109a0-b1c2-7def-8a00-11223344ab71");
        alternate["alias_id"] = json!("XREL-10001");
        relationship["rationale"] = json!("Record another explicit observation.");
        sources[0]["document"]["capabilities"] = json!([target]);
        sources[0]["document"]["extension_entities"] = json!([custom]);
        sources[0]["document"]["extension_relationships"] = json!([relationship, alternate]);
        let metadata: Value = serde_json::from_str(include_str!(
            "../../contracts/semantic-core/v1.0/vectors/project-metadata-validation.json"
        ))
        .unwrap();
        let mut project = metadata["cases"][0]["request"]["project_metadata"].clone();
        project["architecture_documentation"]["architecture_namespace"] = json!("example");
        let base = json!({"sources":sources});
        let mut request = base.clone();
        request["custom_basis"] = custom_basis;
        request["project_metadata"] = project;
        let call = |operation, request| {
            execute(
                &serde_json::from_value(json!({
                    "core_contract_version": PROFILE,
                    "operation": operation,
                    "authority": authority,
                    "request": request,
                }))
                .unwrap(),
            )
        };
        let run = |request| call("compile_architecture", request);
        let has = |result: &Json, key, status| {
            array(result, "diagnostics")
                .iter()
                .any(|item| text(item, "semantic_key") == key && text(item, "status") == status)
        };

        assert!(has(&run(base), "custom_qualification", "Unavailable"));
        let result = run(request.clone());
        assert_eq!(
            at(&result, &["success"]).as_bool(),
            Some(true),
            "{result:?}"
        );
        let materialized = at(&result, &["result", "model"]);
        let relationships = array(materialized, "relationships");
        assert_eq!(relationships.len(), 2);
        assert!(relationships.iter().all(|record| text(record, "record_kind") == "canonical"));
        assert_eq!(text(&relationships[0], "alias_id"), "XREL-10001");
        assert_eq!(text(&relationships[0], "source_pointer"), "/extension_relationships/1");
        assert_eq!(text(&relationships[1], "id"), first_id.as_str().unwrap());
        let record = array(materialized, "entities")
            .iter()
            .find(|item| text(item, "entity_type") == "example:observation")
            .expect("qualified embedded extension");
        assert_eq!(text(record, "lifecycle_stage"), "accepted");
        assert_eq!(
            text(at(record, &["extension"]), "existence_state"),
            "retired"
        );
        assert_eq!(
            at(
                record,
                &["provenance", "cec_registry_source", "content_digest"]
            ),
            at(
                &serde_json::from_value(request.clone()).unwrap(),
                &["custom_basis", "registry_source", "content_digest"]
            )
        );
        let mut reopen = request.clone();
        reopen["artifacts"] = serde_json::to_value(at(&result, &["result", "artifacts"])).unwrap();
        let reopened = call("open_repository", reopen);
        assert_eq!(
            at(&reopened, &["result", "model"]),
            materialized,
            "{reopened:?}"
        );

        let mut collision = request.clone();
        let document = &mut collision["sources"][0]["document"];
        document["extension_relationships"][0]["alias_id"] =
            document["extension_entities"][0]["alias_id"].clone();
        let validation = call("validate_authoring", collision.clone());
        let compilation = run(collision);
        assert!(
            has(&validation, "canonical_alias_ownership", "Rejected")
                && has(&compilation, "canonical_alias_ownership", "Rejected"),
            "both paths must reject alias ownership conflicts: validation success={:?}, compilation success={:?}",
            at(&validation, &["success"]),
            at(&compilation, &["success"]),
        );

        let mut inconsistent_model: Json = materialized.clone();
        let fields = inconsistent_model.as_object_mut().unwrap();
        let records = fields
            .get_mut("relationships")
            .unwrap()
            .as_array_mut()
            .unwrap();
        records[0].as_object_mut().unwrap().insert(
            "alias_id".into(),
            string(text(record, "alias_id")),
        );
        fields.remove("fingerprint");
        let fingerprint = crate::materialization::digest_json(&inconsistent_model).unwrap();
        inconsistent_model
            .as_object_mut()
            .unwrap()
            .insert("fingerprint".into(), string(fingerprint));
        let exact_request = serde_json::from_value(request.clone()).unwrap();
        let sealed =
            request_sources(input, at(&exact_request, &["sources"]), &exact_request).unwrap();
        let inconsistent = expanded_normalization::Output {
            model: inconsistent_model,
            destinations: BTreeSet::new(),
        };
        let failure = expanded_bundle::compile(&q, &inconsistent, &sealed).unwrap_err();
        assert!(failure.starts_with("Local alias XENT-10000 has competing canonical owners"));

        let mut revision = request.clone();
        revision["root_id"] = request["sources"][0]["document"]["id"].clone();
        revision["accepted_digest"] =
            serde_json::to_value(at(&result, &["result", "source_basis", "digest"])).unwrap();
        revision["context"] = json!("Retain the separately qualified observation.");
        revision["proposition"] = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-alias-revision.json"
        ))
        .unwrap();
        let mut different_registry = revision.clone();
        let mut changed_bytes = registry_bytes.to_vec();
        changed_bytes.push(b'\n');
        let descriptor = &mut different_registry["custom_basis"]["registry_source"];
        descriptor["source_bytes"] = json!(base64_encode(&changed_bytes));
        descriptor["content_digest"] =
            json!(format!("sha256:{:x}", Sha256::digest(&changed_bytes)));
        let changed_basis = call("construct_authoring_set", different_registry);
        assert_eq!(text(&changed_basis, "outcome"), "Rejected", "{changed_basis:?}");
        assert_eq!(
            text(&changed_basis, "message"),
            "revision requires the exact supplied accepted source basis"
        );
        let constructed = call("construct_authoring_set", revision);
        assert_eq!(
            text(at(&constructed, &["result"]), "outcome"),
            "Constructed",
            "{constructed:?}"
        );
        let revised = array(at(&constructed, &["result", "model"]), "entities")
            .iter()
            .find(|item| text(item, "entity_type") == "example:observation")
            .unwrap();
        assert_eq!(text(revised, "lifecycle_stage"), "proposed");
        assert_eq!(
            text(at(revised, &["extension"]), "existence_state"),
            "retired"
        );
        let mut too_many = request.clone();
        let mut bounded_registry = registry;
        let bounded_definition = &mut bounded_registry["definitions"][0];
        bounded_definition["composition_policy"]["maximum"] = json!(1);
        bounded_definition
            .as_object_mut()
            .unwrap()
            .remove("contract_fingerprint");
        let digest = |value: Value| {
            crate::materialization::digest_json(&serde_json::from_value(value).unwrap()).unwrap()
        };
        let fingerprint = format!(
            "cecf:v1:{}",
            digest(json!({
                "scheme": "adr-kit.custom-entity-contract/v1",
                "definition": bounded_definition,
            }))
        );
        bounded_definition["contract_fingerprint"] = json!(&fingerprint);
        let selected = &mut too_many["custom_basis"]["selected_definitions"][0];
        selected["contract_fingerprint"] = json!(&fingerprint);
        selected["definition_digest"] = json!(digest(bounded_definition.clone()));
        let bounded_bytes = serde_json::to_vec(&bounded_registry).unwrap();
        let bounded_source = &mut too_many["custom_basis"]["registry_source"];
        bounded_source["source_bytes"] = json!(base64_encode(&bounded_bytes));
        bounded_source["content_digest"] =
            json!(format!("sha256:{:x}", Sha256::digest(&bounded_bytes)));
        let occurrences = too_many["sources"][0]["document"]["extension_entities"]
            .as_array_mut()
            .unwrap();
        occurrences[0]["qualification"]["contract_fingerprint"] = json!(&fingerprint);
        let mut another = occurrences[0].clone();
        another["id"] = json!("019109a0-b1c2-7def-8a00-11223344ab13");
        another["alias_id"] = json!("XENT-10001");
        occurrences.push(another);
        let excess = run(too_many);
        assert!(has(&excess, "custom_qualification", "Rejected"), "{excess:?}");
        assert!(
            array(&excess, "diagnostics").iter().any(|item| text(item, "detail")
                == "Declared custom occurrence count violates the exact CEC composition policy"),
            "{excess:?}"
        );

        let mut duplicate = request.clone();
        let selected = duplicate["custom_basis"]["selected_definitions"][0].clone();
        duplicate["custom_basis"]["selected_definitions"]
            .as_array_mut()
            .unwrap()
            .push(selected);
        assert!(has(&run(duplicate), "custom_qualification", "Rejected"));
        let mut wrong_namespace = request.clone();
        wrong_namespace["project_metadata"]["architecture_documentation"]
            ["architecture_namespace"] = json!("other");
        assert!(has(
            &run(wrong_namespace),
            "custom_qualification",
            "Rejected"
        ));
        let mut wrong_endpoint = request.clone();
        let root = &mut wrong_endpoint["sources"][0]["document"];
        root["extension_relationships"][0]["to_entity_id"] = root["id"].clone();
        assert!(has(&run(wrong_endpoint), crate::expanded_relationships::TYPE, "Rejected"));
        request["custom_basis"]["registry_source"]["content_digest"] = json!("sha256:wrong");
        assert!(has(&run(request), "custom_qualification", "Rejected"));
    }

    #[test]
    fn qualified_revision_compiles_the_independently_authored_bundle() {
        let (definitions, resources) = bundles();
        let mut envelope = json!({
            "core_contract_version": PROFILE,
            "authority": {
                "normalized_model": {"definition": definitions[0], "resources": resources[0]},
                "architecture_interpretation": {"definition": definitions[1], "resources": resources[1]},
                "authoring_construction": {"definition": definitions[2], "resources": resources[2]},
            },
        });
        let fixtures: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-alias-snapshots.json"
        ))
        .unwrap();
        let constituents: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-logical-constituents.json"
        ))
        .unwrap();
        let source_set = |name: &str| -> Vec<Value> {
            let mut result: Vec<_> = fixtures[name]
                .as_array()
                .unwrap()
                .iter()
                .map(|root| {
                    let mut document = root[1].clone();
                    document["schema_version"] = json!("1.8");
                    json!({"source_ref": root[0], "document": document})
                })
                .collect();
            result[0]["document"]
                .as_object_mut()
                .unwrap()
                .extend(constituents.as_object().unwrap().clone());
            result[0]["document"]["decisions"][0]["alias_id"] = json!("DEC-10000");
            result[0]["document"]["invariants"][0]["alias_id"] = json!("INV-10000");
            result[0]["document"]["supersedes"] = json!([result[1]["document"]["id"]]);
            result[1]["document"]["superseded_by"] = result[0]["document"]["id"].clone();
            result[1]["document"]["status"] = json!("superseded");
            let earlier_decision = result[1]["document"]["decisions"][0]["id"].clone();
            result[0]["document"]["decisions"][0]["supersedes"] = json!([earlier_decision]);
            result[0]["document"]["decisions"][1]["refines"] = json!([earlier_decision]);
            result[0]["document"]["invariants"][0]["supersedes"] = json!([earlier_decision]);
            result
        };
        let accepted = source_set("accepted");
        let mut proposed = source_set("proposed");
        let proposition: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-alias-revision.json"
        ))
        .unwrap();
        proposed[0]["document"]["normative_propositions"]
            .as_array_mut()
            .unwrap()
            .push(proposition.clone());
        let call = |envelope: &mut Value, operation: &str, request: Value| {
            envelope["operation"] = json!(operation);
            envelope["request"] = request;
            let answer = execute(&serde_json::from_value(envelope.clone()).unwrap());
            serde_json::to_value(answer).unwrap()
        };
        let before = call(
            &mut envelope,
            "validate_authoring",
            json!({"sources": accepted}),
        );
        assert_eq!(before["success"], true, "{before:?}");
        let revision_request = json!({
            "sources": accepted,
            "root_id": proposed[0]["document"]["id"],
            "context": proposed[0]["document"]["context"],
            "proposition": proposition,
            "accepted_digest": before["result"]["source_basis"]["digest"],
        });
        let result = call(
            &mut envelope,
            "construct_authoring_set",
            revision_request.clone(),
        );
        assert_eq!(result["success"], true, "{result:?}");
        let constructed = &result["result"];
        assert_eq!(constructed["outcome"], "Constructed");
        assert_eq!(
            constructed["accepted_basis"],
            before["result"]["source_basis"]
        );
        assert_eq!(
            constructed["candidate_basis"]["roots"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(constructed["qualified_destinations"], 39);
        assert!(
            constructed["equal_semantic_ledger_entries"]
                .as_u64()
                .unwrap()
                > 95
        );

        let authored = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": proposed}),
        );
        assert_eq!(authored["success"], true, "{authored:?}");
        assert_eq!(
            constructed["candidate_basis"],
            authored["result"]["source_basis"]
        );
        assert_eq!(constructed["artifacts"], authored["result"]["artifacts"]);
        let reopened = call(
            &mut envelope,
            "open_repository",
            json!({"artifacts": constructed["artifacts"], "sources": proposed}),
        );
        assert_eq!(reopened["result"]["model"], authored["result"]["model"]);
        let mut edited = constructed["artifacts"].clone();
        let entities = edited["expanded-candidate-entities.json"].as_str().unwrap();
        edited["expanded-candidate-entities.json"] =
            json!(entities.replace("NP-10001", "NP-10002"));
        let tampered = call(
            &mut envelope,
            "open_repository",
            json!({"artifacts": edited, "sources": proposed}),
        );
        assert_eq!(tampered["success"], false);
        assert!(tampered["message"]
            .as_str()
            .unwrap()
            .contains("registry digest mismatch"));

        let mut stale = revision_request;
        stale["accepted_digest"] = json!("stale");
        let rejected = call(&mut envelope, "construct_authoring_set", stale);
        assert_eq!(rejected["outcome"], "Rejected");
        assert!(rejected.get("result").is_none());

        let mut missing = proposed.clone();
        missing[0]["document"]["capabilities"][0]["enabled_by_decisions"] =
            json!(["019109a0-b1c2-7def-8a00-1122334455ff"]);
        let unresolved = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": missing}),
        );
        assert_eq!(unresolved["outcome"], "Unresolved", "{unresolved}");
        assert!(unresolved.get("result").is_none());

        assert_eq!(
            unresolved["diagnostics"][0]["semantic_key"],
            "entity/capability#/enabled_by_decisions"
        );

        missing[0]["document"]["evidence_expectations"][0]
            .as_object_mut()
            .unwrap()
            .remove("related_entities");
        let still_unresolved = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": missing}),
        );
        assert_eq!(
            still_unresolved["outcome"], "Unresolved",
            "{still_unresolved}"
        );
        assert_eq!(still_unresolved["diagnostics"], unresolved["diagnostics"]);
        missing[0]["document"]["related_adrs"] = json!(["01a237d4-37a3-74b3-8e77-caf26a1b7684"]);
        let invalid = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": missing}),
        );
        assert_eq!(invalid["outcome"], "Rejected", "{invalid}");
        assert_eq!(invalid["diagnostics"].as_array().unwrap().len(), 2);

        let mut succession = proposed;
        succession[1]["document"]["superseded_by"] = json!("019109a0-b1c2-7def-8a00-1122334455ff");
        succession[0]["document"]["invariants"][0]["supersedes"] =
            json!(["019109a0-b1c2-7def-8a00-1122334455fe"]);
        let unresolved = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": succession}),
        );
        assert_eq!(unresolved["outcome"], "Unresolved", "{unresolved}");
        let keys: Vec<_> = unresolved["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["semantic_key"].as_str().unwrap())
            .collect();
        assert_eq!(
            keys,
            ["adr/logical#/superseded_by", "entity/invariant#/supersedes"]
        );
        assert!(unresolved.get("result").is_none());
    }

    #[test]
    fn local_system_definitions_and_detached_revision_share_the_physical_bundle() {
        let (definitions, resources) = bundles();
        let mut envelope = json!({
            "core_contract_version": PROFILE,
            "authority": {
                "normalized_model": {"definition": definitions[0], "resources": resources[0]},
                "architecture_interpretation": {"definition": definitions[1], "resources": resources[1]},
                "authoring_construction": {"definition": definitions[2], "resources": resources[2]},
            },
        });
        let mut call = |operation: &str, request: Value| {
            envelope["operation"] = json!(operation);
            envelope["request"] = request;
            serde_json::to_value(execute(&serde_json::from_value(envelope.clone()).unwrap()))
                .unwrap()
        };
        let sources: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/expanded-physical-sources.json"
        ))
        .unwrap();
        let root = &sources[1]["document"];
        let accepted = call("compile_architecture", json!({"sources": sources}));
        assert_eq!(accepted["success"], true, "{accepted}");
        let mut proposed = sources.clone();
        let mut system = root["system"].clone();
        system["alias_name"] = json!("verification-service");
        let context = "Keep malformed input distinct from a negative verification result.";
        proposed[1]["document"]["context"] = json!(context);
        proposed[1]["document"]["status"] = json!("proposed");
        proposed[1]["document"]["system"] = system.clone();
        let authored = call("compile_architecture", json!({"sources": proposed}));
        assert_eq!(authored["success"], true, "{authored}");
        let request = json!({
            "sources": sources,
            "accepted_digest": accepted["result"]["source_basis"]["digest"],
            "root_id": root["id"], "context": context, "system": system,
        });
        let constructed = call("construct_authoring_set", request.clone());
        assert_eq!(constructed["success"], true, "{constructed}");
        let result = &constructed["result"];
        assert_eq!(result["outcome"], "Constructed");
        assert_eq!(result["accepted_basis"], accepted["result"]["source_basis"]);
        assert_eq!(
            result["candidate_basis"],
            authored["result"]["source_basis"]
        );
        assert_eq!(result["artifacts"], authored["result"]["artifacts"]);
        assert_eq!(
            result["candidate_basis"]["roots"].as_array().unwrap().len(),
            3
        );
        let reopened = call(
            "open_repository",
            json!({"artifacts": result["artifacts"], "sources": proposed}),
        );
        assert_eq!(reopened["result"]["model"], result["model"]);

        let mut working = sources.clone();
        working[0]["document"]["alias_id"] = json!("ADR-L-1234");
        let mut curated = json!({
            "schema_version": "1.7", "adr_type": "logical",
            "id": "019109a0-b1c2-7def-8a00-1122334455e0", "alias_id": "ADR-L-1234",
            "alias_name": "curated-verification", "title": "Curated verification",
            "status": "proposed", "created_date": "2026-12-06", "authors": ["Qualification"],
            "context": "Verify requirements against the qualified source.",
            "related_adrs": [working[0]["document"]["id"]],
            "decisions": [{
                "id": "019109a0-b1c2-7def-8a00-1122334455e1", "alias_id": "DEC-1234",
                "alias_name": "qualify-the-source", "summary": "Qualify the source.",
                "rationale": "An exact source preserves the meaning of the required check."
            }],
        });
        let prepared = call(
            "prepare_curated_sources",
            json!({
                "working_sources": working,
                "curated_sources": [{"source_ref": "curated:verification", "document": curated}],
                "allocation": {"policy": "inventory", "watermarks": {"ADR-L": 10000}},
            }),
        );
        assert_eq!(prepared["success"], true, "{prepared}");
        curated["schema_version"] = json!("1.8");
        curated["alias_id"] = json!("ADR-L-10001");
        assert_eq!(prepared["result"]["sources"][0]["document"], curated);
        for (family, expected) in [
            ("ADR-PS", 10030),
            ("ADR-PC", 10030),
            ("SYS", 10030),
            ("SYSBOUND", 10030),
            ("COMP", 10031),
            ("IFACE", 10031),
            ("FLOW", 10030),
            ("IMPL", 10030),
        ] {
            assert_eq!(
                prepared["result"]["watermarks"][family], expected,
                "{family}"
            );
        }

        let mut missing_topology_key = sources.clone();
        missing_topology_key[1]["document"]["data_flows"][0]["path"] = json!(["TOPO-MISSING"]);
        let unresolved = call(
            "compile_architecture",
            json!({"sources": missing_topology_key}),
        );
        assert_eq!(unresolved["outcome"], "Unresolved", "{unresolved}");
        assert_eq!(
            unresolved["diagnostics"][0]["semantic_key"],
            "entity/data_flow#/path"
        );
        assert!(unresolved.get("result").is_none());

        let mut pending_relationship = sources.clone();
        pending_relationship[1]["document"]["component_topology"]["relationships"][0]["from_key"] =
            json!("TOPO-MISSING");
        let compiled = call(
            "compile_architecture",
            json!({"sources": pending_relationship}),
        );
        assert_eq!(compiled["success"], true, "{compiled}");
        let model = &compiled["result"]["model"];
        assert_eq!(model["relationships"], json!([]));
        assert_eq!(model["unresolved"][0]["code"], "topology_key_unresolved");
        assert_eq!(model["unresolved"][0]["subject"], root["id"]);

        let mut change_identity = request;
        change_identity["system"]["id"] = json!("019109a0-b1c2-7def-8a00-1122334455ff");
        let rejected = call("construct_authoring_set", change_identity);
        assert_eq!(rejected["outcome"], "Rejected", "{rejected}");
        assert!(rejected.get("result").is_none());

        let mut competing = sources.clone();
        let mut other = sources[1].clone();
        other["source_ref"] = json!("local:competing-system");
        other["document"]["id"] = json!("019109a0-b1c2-7def-8a00-1122334455ff");
        competing.as_array_mut().unwrap().push(other);
        let rejected = call("compile_architecture", json!({"sources": competing}));
        assert_eq!(rejected["outcome"], "Rejected", "{rejected}");
        assert!(rejected.get("result").is_none());

        let mut coincident = sources.clone();
        coincident[1]["document"]["system"]["id"] = root["id"].clone();
        coincident[2]["document"]["implements_system"] = json!([root["id"]]);
        let unavailable = call("compile_architecture", json!({"sources": coincident}));
        assert_eq!(unavailable["outcome"], "Unavailable", "{unavailable}");
        assert!(unavailable["message"]
            .as_str()
            .unwrap()
            .contains("role coincidence"));
        assert!(unavailable.get("result").is_none());

        let mut invalid_references = sources.clone();
        let logical_id = invalid_references[0]["document"]["id"].clone();
        let system_id = invalid_references[1]["document"]["system"]["id"].clone();
        invalid_references[1]["document"]["references_components"] = json!([logical_id]);
        let component = &mut invalid_references[2]["document"];
        component["component_specifications"][0]["implements_capabilities"] = json!([system_id]);
        component["component_specifications"][0]["interfaces"][0]["contract_reference"] =
            json!("019109a0-b1c2-7def-8a00-11223344553f");
        component["implementation_decisions"][0]["implements_invariants"] = json!([system_id]);
        let rejected = call(
            "compile_architecture",
            json!({"sources": invalid_references}),
        );
        assert_eq!(rejected["outcome"], "Rejected", "{rejected}");
        let diagnostics: Vec<_> = rejected["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic["semantic_key"].as_str().unwrap(),
                    diagnostic["status"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            diagnostics,
            [
                ("adr/physical-system#/references_components", "Rejected"),
                ("entity/component#/implements_capabilities", "Rejected"),
                (
                    "entity/implementation_decision#/implements_invariants",
                    "Rejected",
                ),
                ("entity/interface#/contract_reference", "Unresolved"),
            ]
        );

        let mut integrations = sources.clone();
        integrations[2]["document"]["integration_points"] = json!([{
            "id": "integration-point",
            "systems": [
                sources[1]["document"]["system"]["id"],
                "019109a0-b1c2-7def-8a00-11223344aba1"
            ],
            "protocol": "example",
            "specification": "Connect two named system occurrences."
        }]);
        let unsupported = call("validate_authoring", json!({"sources": integrations}));
        assert_eq!(
            unsupported["outcome"], "Unavailable",
            "A representation-only placement must not qualify unimplemented typed references: {:?}",
            unsupported["success"],
        );
        assert_eq!(
            unsupported["diagnostics"][0]["semantic_key"],
            "adr/physical-component#/integration_points"
        );

        let mut wrong_endpoint = sources;
        wrong_endpoint[2]["document"]["implements_system"] =
            json!([wrong_endpoint[1]["document"]["id"]]);
        let rejected = call("compile_architecture", json!({"sources": wrong_endpoint}));
        assert_eq!(rejected["outcome"], "Rejected", "{rejected}");
        assert!(rejected["message"]
            .as_str()
            .unwrap()
            .contains("ineligible type"));
        assert!(rejected.get("result").is_none());
    }
}
