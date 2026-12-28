// SPDX-License-Identifier: CC0-1.0

//! How the memory family WORDS the two refusals its strategy validators raise.
//!
//! RULE: a refusal states the rule it applied in the words the service states it, under the
//! `Validation failed during <Operation>:` prefix this family opens every validation
//! refusal with — so a client matching on the sentence, or showing it to an operator, reads
//! the same text whichever operation refused:
//!
//! * a strategy list carrying a custom strategy the service invokes a model for, on a memory
//!   that names no `memoryExecutionRoleArn`, is refused with the one sentence that asks for
//!   that member and names the strategy class that needs it — the same sentence whichever
//!   override the strategy carries, because the remedy does not depend on which;
//! * a session-scoped strategy whose namespace template resolves no `{sessionId}` is refused
//!   with a sentence that NAMES THE STRATEGY, because a request may carry several and only
//!   the named one has to be fixed, and the type it is of.
//!
//! The tables span what each rule generalises over: the operation that refuses (the create
//! and the update that ADDS a strategy), the strategy's own name, the type it is of, and
//! which override a custom configuration carries.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// `eventExpiryDuration` is `@required` on `CreateMemory` and is not what these rules read.
const EVENT_EXPIRY_DAYS: i64 = 30;

/// How long a row waits for a condition the clock owes, and how long it pauses between two
/// looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const POLL_PAUSE: std::time::Duration = std::time::Duration::from_millis(25);

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Assert one answer is the modelled 400 carrying exactly `message`.
fn assert_refused(case: &str, status: u16, answered: &Value, message: &str) {
    assert_eq!(
        (status, error_code(answered).as_str(), text(answered, "message")),
        (400, "ValidationException", message.to_string()),
        "case {case:?}: expected the modelled 400 worded {message:?}, got {status} ({answered})"
    );
}

/// Create a strategy-free memory and read it until it reports `ACTIVE`, which is the
/// condition an `UpdateMemory` is served from.
async fn active_memory(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({
        "name": name,
        "eventExpiryDuration": EVENT_EXPIRY_DAYS,
    });
    let (status, created) = send(router, "POST", "/memories/create", Some(&body)).await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateMemory, got {status} ({created})"
    );
    let memory_id = text(&created["memory"], "id");
    let started = std::time::Instant::now();
    loop {
        let (_, read) = send(
            router,
            "GET",
            &format!("/memories/{memory_id}/details"),
            None,
        )
        .await;
        if text(&read["memory"], "status") == "ACTIVE" {
            return memory_id;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "setup {name:?}: expected the memory's clock-owed transition to ACTIVE, last read \
             {read}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The sentence this family opens every validation refusal with, closed by `why`.
fn validation_failed(operation: &str, why: &str) -> String {
    format!("Validation failed during {operation}: {why}")
}

/// RULE: the memory a custom strategy is created on has to name the role the service
/// invokes the model as, and the refusal asks for that member by name.
#[tokio::test]
async fn a_custom_strategy_without_an_execution_role_is_refused_in_the_services_own_words() {
    let router = router();
    let expected = validation_failed(
        "CreateMemory",
        "Please provide memoryExecutionRoleArn as memory contains one or more Custom strategies",
    );

    // (case, the custom configuration the strategy carries) — one row per override the
    // service runs a model for (`smithy_query shape=CustomConfigurationInput`), so the
    // sentence is shown to be the rule's and not one override's.
    let rows: [(&str, Value); 5] = [
        (
            "a semantic override's extraction",
            json!({"semanticOverride": {"extraction": {
                "appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"
            }}}),
        ),
        (
            "a semantic override's consolidation",
            json!({"semanticOverride": {"consolidation": {
                "appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"
            }}}),
        ),
        (
            "a user preference override's extraction",
            json!({"userPreferenceOverride": {"extraction": {
                "appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"
            }}}),
        ),
        (
            "a summary override's consolidation",
            json!({"summaryOverride": {"consolidation": {
                "appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"
            }}}),
        ),
        (
            "an episodic override's reflection",
            json!({"episodicOverride": {"reflection": {
                "appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"
            }}}),
        ),
    ];

    for (index, (case, configuration)) in rows.into_iter().enumerate() {
        let body = json!({
            "name": format!("rolewording{index}"),
            "eventExpiryDuration": EVENT_EXPIRY_DAYS,
            "memoryStrategies": [{"customMemoryStrategy": {
                "name": format!("Override{index}"),
                "namespaceTemplates": ["/prefs/{actorId}/"],
                "configuration": configuration,
            }}],
        });
        let (status, answered) = send(&router, "POST", "/memories/create", Some(&body)).await;
        assert_refused(case, status, &answered, &expected);
    }
}

/// RULE: a session-scoped strategy whose namespace resolves no session is refused with a
/// sentence naming THAT strategy and the type it is of, on the create and on the add alike.
#[tokio::test]
async fn a_session_scoped_strategy_without_the_session_is_named_in_the_refusal() {
    let router = router();

    // (case, the union member the strategy arrives under, the type that member names, the
    // strategy's own name, the namespace template it was given)
    let rows: [(&str, &str, &str, &str, &str); 5] = [
        (
            "a summary scoped to the actor",
            "summaryMemoryStrategy",
            "Summarization",
            "sessionDigest",
            "/digest/{actorId}/",
        ),
        (
            "a second summary, named differently",
            "summaryMemoryStrategy",
            "Summarization",
            "runningRecap",
            "/recaps/{actorId}/",
        ),
        (
            "a summary scoped to nothing at all",
            "summaryMemoryStrategy",
            "Summarization",
            "flatDigest",
            "/digest",
        ),
        (
            "an episode scoped to the actor",
            "episodicMemoryStrategy",
            "Episodic",
            "episodeLog",
            "/episodes/{actorId}/",
        ),
        (
            "an episode scoped to the memory strategy alone",
            "episodicMemoryStrategy",
            "Episodic",
            "replayTrail",
            "/strategies/{memoryStrategyId}",
        ),
    ];

    // The CREATE path.
    for (index, (case, member, strategy_type, strategy_name, template)) in
        rows.into_iter().enumerate()
    {
        let body = json!({
            "name": format!("sessionwording{index}"),
            "eventExpiryDuration": EVENT_EXPIRY_DAYS,
            "memoryStrategies": [{member: {
                "name": strategy_name,
                "namespaceTemplates": [template],
            }}],
        });
        let (status, answered) = send(&router, "POST", "/memories/create", Some(&body)).await;
        let expected = validation_failed(
            "CreateMemory",
            &format!(
                "Memory strategy {strategy_name} is of {strategy_type} type requiring \
                 {{sessionId}} as a mandatory part of namespace"
            ),
        );
        assert_refused(case, status, &answered, &expected);
    }

    // The ADD path, which words the same rule under its own operation name.
    let memory_id = active_memory(&router, "sessionwordingupdate").await;
    for (case, member, strategy_type, strategy_name, template) in rows {
        let update = json!({"memoryStrategies": {"addMemoryStrategies": [{member: {
            "name": strategy_name,
            "namespaceTemplates": [template],
        }}]}});
        let (status, answered) = send(
            &router,
            "PUT",
            &format!("/memories/{memory_id}/update"),
            Some(&update),
        )
        .await;
        let expected = validation_failed(
            "UpdateMemory",
            &format!(
                "Memory strategy {strategy_name} is of {strategy_type} type requiring \
                 {{sessionId}} as a mandatory part of namespace"
            ),
        );
        assert_refused(case, status, &answered, &expected);
    }
}
