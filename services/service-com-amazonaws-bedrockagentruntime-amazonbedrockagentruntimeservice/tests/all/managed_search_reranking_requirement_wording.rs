// SPDX-License-Identifier: CC0-1.0

//! How a managed search whose `rerankingModelType` names the CALLER'S OWN reranking model
//! without naming the model is refused, end to end over HTTP.
//!
//! THE RULE UNDER TEST: when a `ManagedSearchConfiguration` pins `rerankingModelType` to the
//! value that names the caller's own model and carries no `rerankingConfiguration`, the query
//! is refused with the sentence that error class is worded with — the two members at fault
//! named by their BARE (leaf) names, the rejected `rerankingModelType` value taken from the
//! request, and the sentence terminated by a period — whatever request member the
//! configuration travelled in and whatever else it carried beside the two members.
//!
//! The wording is the whole of what a caller learns about the fault: nothing structured names
//! the offending member beside it, and a managed knowledge-base connector relays this very
//! sentence to its own callers, so a path prefix or a missing stop makes a client matching the
//! condition miss it.
//!
//! The rows span what the rule generalises over: which operation carries the configuration
//! (`Retrieve` carries it at `retrievalConfiguration`, `RetrieveAndGenerate` one level deeper
//! at `retrieveAndGenerateConfiguration.knowledgeBaseConfiguration.retrievalConfiguration`),
//! which sibling members the managed search carries beside the two at fault, and the form of
//! the knowledge-base identifier the query names (bare id and ARN) — none of which may change
//! the sentence. The control below pins the other side of the rule: a managed search asking
//! for no reranking at all is SERVED.

use serde_json::{json, Value};

use crate::knowledge_base_retrieval::Emulator;
use crate::sessions::{call, error_code, label, REGION};

/// The query every row is refused for.
const QUERY: &str = "office hours";

/// The whole sentence the incomplete-CUSTOM class is refused with: fixed text but for the two
/// bare member names and the rejected `rerankingModelType` value, terminated by a period.
const REQUIREMENT: &str = "rerankingConfiguration is required when rerankingModelType is CUSTOM.";

/// A text model reference a `RetrieveAndGenerate` request has to carry: the member is required
/// of the request, and is resolved only once the search configuration has been read, so the
/// row below reads the search refusal rather than anything about this model.
const GENERATION_MODEL: &str = "anthropic.claude-3-5-sonnet-20240620-v1:0";

/// `POST /knowledgebases/{knowledgeBaseId}/retrieve` for one managed search configuration.
fn retrieve_request(knowledge_base_id: &str, managed: Value) -> (String, Value) {
    (
        format!("/knowledgebases/{}/retrieve", label(knowledge_base_id)),
        json!({
            "retrievalQuery": { "text": QUERY },
            "retrievalConfiguration": { "managedSearchConfiguration": managed },
        }),
    )
}

/// `POST /retrieveAndGenerate` for one managed search configuration: the same configuration,
/// one member deeper in the request.
fn generate_request(knowledge_base_id: &str, managed: Value) -> (String, Value) {
    (
        "/retrieveAndGenerate".to_string(),
        json!({
            "input": { "text": QUERY },
            "retrieveAndGenerateConfiguration": {
                "type": "KNOWLEDGE_BASE",
                "knowledgeBaseConfiguration": {
                    "knowledgeBaseId": knowledge_base_id,
                    "modelArn": format!(
                        "arn:aws:bedrock:{REGION}::foundation-model/{GENERATION_MODEL}"
                    ),
                    "retrievalConfiguration": {
                        "managedSearchConfiguration": managed,
                    },
                },
            },
        }),
    )
}

/// RULE: a managed search pinned to the caller's own reranking model with no
/// `rerankingConfiguration` is refused with the bare-member-name sentence above, identically
/// for every request that carries that combination.
#[tokio::test]
async fn custom_reranking_without_a_configuration_is_refused_by_bare_member_names() {
    let emulator = Emulator::new("reranking-wording-index");
    let knowledge_base = emulator
        .managed_knowledge_base("reranking-wording-kb")
        .await;

    // (case, the request the row makes)
    let rows: Vec<(&str, (String, Value))> = vec![
        (
            "a managed search carrying nothing but the pinned reranking model type",
            retrieve_request(&knowledge_base, json!({ "rerankingModelType": "CUSTOM" })),
        ),
        (
            "the same pin beside the page size the search would report",
            retrieve_request(
                &knowledge_base,
                json!({ "rerankingModelType": "CUSTOM", "numberOfResults": 7 }),
            ),
        ),
        (
            "the same pin beside a metadata filter the search would apply",
            retrieve_request(
                &knowledge_base,
                json!({
                    "rerankingModelType": "CUSTOM",
                    "filter": { "equals": { "key": "department", "value": "operations" } },
                }),
            ),
        ),
        (
            "the same pin on the same knowledge base named by its ARN",
            retrieve_request(
                &format!("arn:aws:bedrock:{REGION}:000000000000:knowledge-base/{knowledge_base}"),
                json!({ "rerankingModelType": "CUSTOM" }),
            ),
        ),
        (
            "the same configuration one member deeper, on RetrieveAndGenerate",
            generate_request(&knowledge_base, json!({ "rerankingModelType": "CUSTOM" })),
        ),
        (
            "the same configuration on RetrieveAndGenerate beside a page size",
            generate_request(
                &knowledge_base,
                json!({ "rerankingModelType": "CUSTOM", "numberOfResults": 3 }),
            ),
        ),
    ];

    for (case, (path, body)) in rows {
        let (status, answer) = call(&emulator.router, "POST", &path, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str().unwrap_or_default(),
            REQUIREMENT,
            "case {case:?}: expected {REQUIREMENT:?}, got {answer:?}"
        );
    }
}

/// RULE (the other side): a managed search that asks for NO reranking carries no requirement,
/// so the query is served — the sentence above belongs to the incomplete-CUSTOM class, not to
/// every managed search.
#[tokio::test]
async fn a_managed_search_asking_for_no_reranking_is_served() {
    let emulator = Emulator::new("reranking-served-index");
    let knowledge_base = emulator.managed_knowledge_base("reranking-served-kb").await;

    // The rows differ along what the served configuration carries beside the value that asks
    // for no reranking at all.
    let rows: Vec<(&str, Value)> = vec![
        (
            "no reranking, and nothing else",
            json!({ "rerankingModelType": "NONE" }),
        ),
        (
            "no reranking, beside the page size the search reports",
            json!({ "rerankingModelType": "NONE", "numberOfResults": 4 }),
        ),
        ("no reranking member at all", json!({ "numberOfResults": 2 })),
    ];

    for (case, managed) in rows {
        let (path, body) = retrieve_request(&knowledge_base, managed);
        let (status, answer) = call(&emulator.router, "POST", &path, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Retrieve to answer 200, got {status} {answer:?}"
        );
        assert_eq!(
            answer["retrievalResults"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a knowledge base that has ingested nothing retrieves nothing, \
             got {answer:?}"
        );
    }
}
