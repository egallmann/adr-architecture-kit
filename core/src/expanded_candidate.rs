//! Opt-in qualification transport. The released dispatcher has no route here.
use crate::{
    authoring_construction_v12::{array, at, canonical, text},
    candidate_authority::{self, Bundle, Qualification, Status},
    candidate_source::{self, CandidateSourceSelector},
    expanded_bundle, expanded_construction as construction, expanded_normalization,
    expanded_outcomes::{Failure, Status as Outcome},
    identity_representation::{self as identity, Inputs, OriginalSource, SealedSources},
    number, object, string, Json,
};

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

fn source_basis(sources: &SealedSources) -> Json {
    let basis = sources.basis();
    object([
        ("digest".into(), string(&basis.basis_digest)),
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
    ])
}

fn artifacts(
    authority: &Qualification,
    output: &expanded_normalization::Output,
) -> Result<Json, String> {
    let bundle = expanded_bundle::compile(authority, output)?;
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

fn evaluate(
    input: Inputs<'_>,
    authority: &Qualification,
    operation: &str,
    request: &Json,
) -> Result<Json, Failure> {
    let field = |name| request.get(name).ok_or_else(|| format!("missing {name}"));
    match operation {
        "compile_architecture" | "validate_authoring"
            if request.as_object().map(|r| r.len()) == Some(1) =>
        {
            let source = seal(input, field("sources")?)?;
            let selections = identity::select_all(input, &source)?;
            let output = expanded_normalization::normalize(input, &source, &selections)?;
            if operation == "validate_authoring" {
                return Ok(object([("source_basis".into(), source_basis(&source))]));
            }
            Ok(object([
                ("source_basis".into(), source_basis(&source)),
                (
                    "artifacts".into(),
                    artifacts(authority, &output).map_err(Failure::unavailable)?,
                ),
                ("model".into(), output.model),
            ]))
        }
        "construct_authoring_set" if request.as_object().map(|r| r.len()) == Some(5) => {
            let accepted = seal(input, field("sources")?)?;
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
                ("accepted_basis".into(), source_basis(&accepted)),
                ("candidate_basis".into(), source_basis(&result.proposed)),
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
                    artifacts(authority, &result.output).map_err(Failure::unavailable)?,
                ),
                ("model".into(), result.output.model),
            ]))
        }
        "open_repository" if request.as_object().map(|r| r.len()) == Some(1) => {
            let bundle = compiled_documents(field("artifacts")?)?;
            Ok(object([(
                "model".into(),
                expanded_bundle::reopen(authority, &bundle)?,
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
            json!({"artifacts": constructed["artifacts"]}),
        );
        assert_eq!(reopened["result"]["model"], authored["result"]["model"]);
        let mut edited = constructed["artifacts"].clone();
        let entities = edited["expanded-candidate-entities.json"].as_str().unwrap();
        edited["expanded-candidate-entities.json"] =
            json!(entities.replace("NP-10001", "NP-10002"));
        let tampered = call(
            &mut envelope,
            "open_repository",
            json!({"artifacts": edited}),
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
        let unavailable = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": missing}),
        );
        assert_eq!(unavailable["outcome"], "Unavailable", "{unavailable}");
        assert_eq!(unavailable["diagnostics"][1]["status"], "Unresolved");
        missing[0]["document"]["related_adrs"] = json!(["01a237d4-37a3-74b3-8e77-caf26a1b7684"]);
        let invalid = call(
            &mut envelope,
            "compile_architecture",
            json!({"sources": missing}),
        );
        assert_eq!(invalid["outcome"], "Rejected", "{invalid}");
        assert_eq!(invalid["diagnostics"].as_array().unwrap().len(), 3);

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
        let reopened = call("open_repository", json!({"artifacts": result["artifacts"]}));
        assert_eq!(reopened["result"]["model"], result["model"]);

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
