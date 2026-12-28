// SPDX-License-Identifier: CC0-1.0

//! How this service ADDRESSES one threat model, and what it answers when the address
//! resolves to nothing.
//!
//! A threat model lives IN an agent space: every operation that reaches one takes both
//! `agentSpaceId` and `threatModelId` as `@required` members
//! (`smithy_query(query="operation",operation="UpdateThreatModel,StartThreatModelJob,
//! ListThreatModelJobs,BatchGetThreatModels,BatchDeleteThreatModels",
//! model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
//! so the PAIR is the address and neither id names a record on its own.
//!
//! The rules this suite owns:
//!
//! * a write reaches the threat model the pair names and no other, so the same
//!   `threatModelId` presented with an agent space that does not hold it reaches nothing;
//! * a pair the store does not hold is answered by every one of these operations exactly as
//!   an id nothing ever created is — the operations that model a `ResourceNotFoundException`
//!   answer HTTP 404 with the one sentence this service states for an unresolvable threat
//!   model, and the batch operations report the id per id instead of failing the call.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots (see
//! `crate::support`), so nothing here can pass against a handler answering a canned body.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, failures, member, ok, strings};

/// The sentence this service states for a threat model the named agent space does not hold.
///
/// RECORDED, not modelled: the model declares no error of its own for a `threatModelId` that
/// resolves to nothing, and the recorded 404 for one carries this wholly fixed text — it
/// names the resource class and nothing the caller sent. Written out here, independently of
/// the constant the handlers report it from, so the expectation is this suite's.
const THREAT_MODEL_NOT_FOUND: &str = "Threat model not found";

/// The IAM role the agent spaces of this suite associate with themselves, so a threat model
/// of either space may name it.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelAddressing";

/// The operations that resolve ONE threat model by its pair and model a
/// `ResourceNotFoundException` for a pair that resolves to nothing. Each takes the same two
/// required members, so one request body drives them all.
const PAIR_READERS: [&str; 3] = [
    "UpdateThreatModel",
    "StartThreatModelJob",
    "ListThreatModelJobs",
];

/// An agent space listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returned an agentSpaceId")
}

/// A threat model of `agent_space_id` titled `title`, as the id of the record it minted.
async fn create_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/addressing.zip"}]},
        }),
        "seed",
    )
    .await;
    member(&created, "threatModelId").expect("CreateThreatModel returned a threatModelId")
}

/// The `title` the one threat model the pair names carries, or `None` when the pair resolves
/// to nothing — read through `BatchGetThreatModels`, which reports an id it cannot resolve
/// under `notFound` rather than failing.
async fn stored_title(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> Option<String> {
    let payload = ok(
        router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": [threat_model_id]}),
        case,
    )
    .await;
    array(&payload, "threatModels", case)
        .first()
        .and_then(|record| member(record, "title"))
}

/// RULE: the pair of agent space and threat model is the ADDRESS of one record — an update
/// presented with an agent space that does not hold the threat model its id names reaches no
/// record at all, while the same id presented with the space that holds it is written.
#[tokio::test]
async fn an_update_reaches_only_the_threat_model_its_pair_names() {
    let router = crate::support::emulator();

    // Two spaces, each holding a threat model of its own, so every row below is one cell of
    // the ownership grid: the two pairs that exist and the two crossed pairs that do not.
    let spaces = [
        create_agent_space(&router, "threat-model-addressing-first").await,
        create_agent_space(&router, "threat-model-addressing-second").await,
    ];
    let titles = ["first-model", "second-model"];
    let mut models = Vec::new();
    for (space, title) in spaces.iter().zip(titles) {
        models.push(create_threat_model(&router, space, title).await);
    }

    // The crossed pairs name a space that does not hold the threat model: nothing resolves,
    // so nothing is written.
    for (space_index, space) in spaces.iter().enumerate() {
        for (model_index, model) in models.iter().enumerate() {
            if space_index == model_index {
                continue;
            }
            let case = format!("space {space_index} presented with model {model_index}");
            let answer = call(
                &router,
                "UpdateThreatModel",
                &json!({
                    "agentSpaceId": space,
                    "threatModelId": model,
                    "title": "crossed-write",
                }),
            )
            .await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: expected 404 for a threat model the agent space does not \
                 hold, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {} with {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(THREAT_MODEL_NOT_FOUND),
                "case {case:?}: expected the sentence {THREAT_MODEL_NOT_FOUND:?}, got {}",
                answer.body
            );
            // The id resolves to nothing through the crossed space, so a read through it
            // reports no record either.
            assert_eq!(
                stored_title(&router, space, model, &case).await,
                None,
                "case {case:?}: expected the crossed pair to resolve to no threat model"
            );
        }
    }

    // Neither crossed write touched either record: each still carries the title its create
    // left.
    for (index, (space, model)) in spaces.iter().zip(models.iter()).enumerate() {
        let case = format!("record {index} after the crossed writes");
        assert_eq!(
            stored_title(&router, space, model, &case).await.as_deref(),
            Some(titles[index]),
            "case {case:?}: expected the crossed writes to leave the stored title alone"
        );
    }

    // And the SAME ids, presented with the space that does hold them, are written: the
    // refusals above are the address resolving to nothing, not an update that cannot write.
    for (index, (space, model)) in spaces.iter().zip(models.iter()).enumerate() {
        let case = format!("record {index} updated through its own agent space");
        let renamed = format!("renamed-{index}");
        let updated = ok(
            &router,
            "UpdateThreatModel",
            &json!({"agentSpaceId": space, "threatModelId": model, "title": renamed}),
            &case,
        )
        .await;
        assert_eq!(
            member(&updated, "title").as_deref(),
            Some(renamed.as_str()),
            "case {case:?}: expected the update to answer the title it wrote, got {updated}"
        );
        assert_eq!(
            stored_title(&router, space, model, &case).await.as_deref(),
            Some(renamed.as_str()),
            "case {case:?}: expected the read to report the title the update wrote"
        );
    }

    // A write through one pair reached one record: the other space's threat model still
    // carries the title its own update wrote, never the one written beside it.
    for (index, (space, model)) in spaces.iter().zip(models.iter()).enumerate() {
        let case = format!("record {index} after both updates");
        assert_eq!(
            stored_title(&router, space, model, &case).await,
            Some(format!("renamed-{index}")),
            "case {case:?}: expected each record to carry only its own update"
        );
    }
}

/// RULE: a pair that resolves to no threat model is answered the SAME way however the pair
/// misses — the operations that model a `ResourceNotFoundException` answer HTTP 404 with
/// this service's one sentence for an unresolvable threat model, and the batch operations
/// report the id per id while serving the ids beside it.
#[tokio::test]
async fn an_unresolvable_pair_is_answered_the_same_way_however_it_misses() {
    let router = crate::support::emulator();
    let here = create_agent_space(&router, "threat-model-addressing-here").await;
    let elsewhere = create_agent_space(&router, "threat-model-addressing-elsewhere").await;
    let resolves = create_threat_model(&router, &here, "addressable-model").await;
    let other_space_model = create_threat_model(&router, &elsewhere, "model-of-elsewhere").await;

    // A threat model that DID exist in `here` and does not any more, so one row of the table
    // is an address the store held and dropped rather than one it never held.
    let removed = create_threat_model(&router, &here, "removed-model").await;
    let deletion = ok(
        &router,
        "BatchDeleteThreatModels",
        &json!({"agentSpaceId": here, "threatModelIds": [removed]}),
        "seed",
    )
    .await;
    assert_eq!(
        strings(&deletion, "deleted", "seed"),
        vec![removed.clone()],
        "seed: expected the delete to report the threat model it removed, got {deletion}"
    );

    // The rows differ along HOW the pair misses: an id nothing created, an id another agent
    // space holds, an id this space held and dropped, an id differing from a stored one only
    // in a single character, and the stored id in a casing the store does not carry.
    let rows: Vec<(&str, String)> = vec![
        (
            "an id nothing created",
            "tm-00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("an id another agent space holds", other_space_model.clone()),
        ("an id this agent space dropped", removed.clone()),
        ("a stored id with one character changed", nudged(&resolves)),
        ("a stored id in upper case", resolves.to_uppercase()),
    ];

    for (case, threat_model_id) in rows {
        assert_ne!(
            threat_model_id, resolves,
            "case {case:?}: the row must name an id other than the stored one"
        );
        let request = json!({"agentSpaceId": here, "threatModelId": threat_model_id});
        for operation in PAIR_READERS {
            let answer = call(&router, operation, &request).await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: expected 404 from {operation}, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException from {operation}, got {} \
                 with {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(THREAT_MODEL_NOT_FOUND),
                "case {case:?}: expected {operation} to state {THREAT_MODEL_NOT_FOUND:?}, got \
                 {}",
                answer.body
            );
        }

        // The batch read answers the unresolvable id under `notFound` and the resolvable one
        // beside it as a record: an unknown id is part of the answer, not a failure.
        let read = ok(
            &router,
            "BatchGetThreatModels",
            &json!({
                "agentSpaceId": here,
                "threatModelIds": [threat_model_id, resolves],
            }),
            case,
        )
        .await;
        assert_eq!(
            strings(&read, "notFound", case),
            vec![threat_model_id.clone()],
            "case {case:?}: expected the batch read to report the unresolvable id under \
             notFound, got {read}"
        );
        assert_eq!(
            array(&read, "threatModels", case)
                .iter()
                .filter_map(|record| member(record, "threatModelId"))
                .collect::<Vec<_>>(),
            vec![resolves.clone()],
            "case {case:?}: expected the batch read to resolve the id beside it, got {read}"
        );

        // And the batch delete reports it under `failed`, with the same sentence as the
        // reason, while the ids beside it are still deleted — here, none, because the one
        // resolvable threat model is the suite's fixture.
        let deleted = ok(
            &router,
            "BatchDeleteThreatModels",
            &json!({"agentSpaceId": here, "threatModelIds": [threat_model_id]}),
            case,
        )
        .await;
        assert_eq!(
            failures(&deleted, "threatModelId", case),
            vec![(
                threat_model_id.clone(),
                THREAT_MODEL_NOT_FOUND.to_string()
            )],
            "case {case:?}: expected the delete to report the unresolvable id with the \
             service's sentence, got {deleted}"
        );
        assert_eq!(
            strings(&deleted, "deleted", case),
            Vec::<String>::new(),
            "case {case:?}: expected the delete to remove nothing, got {deleted}"
        );
    }

    // The control: the pair that DOES resolve is served by every one of these operations, so
    // the rows above fail on the address and not on the call.
    let addressable = json!({"agentSpaceId": here, "threatModelId": resolves});
    for operation in PAIR_READERS {
        let answer = call(&router, operation, &addressable).await;
        assert_eq!(
            answer.status, 200,
            "control: expected {operation} to serve the pair that resolves, got {} ({}) with \
             {}",
            answer.status, answer.error_code, answer.body
        );
    }
    assert_eq!(
        stored_title(&router, &here, &resolves, "control")
            .await
            .as_deref(),
        Some("addressable-model"),
        "control: expected the addressable threat model to read back"
    );
    // The threat model of the other agent space is still there: every refusal above was the
    // address missing in THIS space, not a record removed from its own.
    assert_eq!(
        stored_title(&router, &elsewhere, &other_space_model, "control")
            .await
            .as_deref(),
        Some("model-of-elsewhere"),
        "control: expected the other agent space to keep its own threat model"
    );
}

/// `id` with its final character replaced by a different one, as the nearest miss of a
/// stored identifier: the same prefix, the same length, one character apart.
fn nudged(id: &str) -> String {
    let mut nudged: Vec<char> = id.chars().collect();
    let last = nudged.len() - 1;
    nudged[last] = if nudged[last] == '0' { '1' } else { '0' };
    nudged.into_iter().collect()
}
