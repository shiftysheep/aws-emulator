// SPDX-License-Identifier: CC0-1.0

//! What a CREATE's `@idempotencyToken` answers for, driven end to end over the same
//! `MultiServiceRouter` the emulator boots.
//!
//! RULE under test, asserted over a SET of operations and bodies rather than over one
//! recorded request: **an idempotency token answers for the ONE request it was first used
//! with**. A create replaying that token with the same request answers with the resource the
//! first call minted and mints nothing; a create replaying it with ANY other request asks for
//! work the token has not been used for, so it is REFUSED — in the class and the sentence its
//! own API words that refusal with — and mints nothing either.
//!
//! The sentence is resolved per API, the way this service resolves its other per-API refusals:
//! `CreateAdvancedPromptOptimizationJob` words it about the token alone, `CreatePromptRouter`
//! words it about the parameters and answers `ValidationException`, and every other create
//! answers this service's own sentence.
//!
//! The rows span what the rule generalises over: the OPERATION (three resource families,
//! whose refusals differ in class and wording), WHICH member of the request differs (a name, a
//! nested configuration, an optional member the first request omitted, a tag list), and the
//! SCOPE a token is bound inside (another Region is another token, and so is another
//! operation).
//!
//! `clientRequestToken`/`clientToken` are `@idempotencyToken`, documented "A unique,
//! case-sensitive identifier to ensure that the API request completes no more than one time"
//! (`smithy_query(query="operation",operation="CreateGuardrail,CreatePromptRouter,CreateAdvancedPromptOptimizationJob")`),
//! which is a statement about one request; `ConflictException` ("Error occurred because of a
//! conflict while performing an operation") and `ValidationException` are both `@httpError
//! 400` on those operations.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, Emulator, Reply, REGION};

/// The sentence Amazon Bedrock answers a create whose token was first used for another
/// request, where the API that answered states no other — written out here rather than read off
/// the crate so the wording is pinned by this suite independently of the constant that produces
/// it.
const CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS: &str =
    "Your request contains different parameters from a previous request with the same client \
     token. Retry the request with a different client token or with the same request parameters \
     as the request that originally sent this client token.";

/// The sentence `CreateAdvancedPromptOptimizationJob` words that refusal with: about the token
/// alone.
const CLIENT_TOKEN_ALREADY_EXISTS: &str = "Client token already exists";

/// The sentence `CreatePromptRouter` answers for that same refusal — this API words it about
/// the token rather than about the members that differ.
const CLIENT_TOKEN_USED_WITH_OTHER_PARAMETERS: &str =
    "The client token was already used with different parameters.";

/// A foundation model ARN `PromptRouterTargetModel$modelArn` admits.
const MODEL_ARNS: &[&str] = &[
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0",
];

/// One row of the binding table: the operation it drives, the request the token is bound to,
/// and the request a replay carries.
struct Row {
    case: &'static str,
    /// The HTTP path the create is bound to.
    path: &'static str,
    /// The status an admitted create answers.
    created: u16,
    /// The member of the response that names the resource the create minted.
    minted_member: &'static str,
    /// The request the token is FIRST used with.
    first: Value,
    /// The request the replay carries, differing from `first` in one member.
    other: Value,
    /// The error code the refusal carries.
    refusal: &'static str,
    /// The sentence the refusal states.
    stated: String,
}

/// A `CreateGuardrail` body under `name`, carrying the two `@required` messagings and the
/// token.
fn guardrail_body(name: &str, token: &str, description: Option<&str>) -> Value {
    let mut body = json!({
        "name": name,
        "blockedInputMessaging": "blocked input",
        "blockedOutputsMessaging": "blocked output",
        "clientRequestToken": token,
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    body
}

/// A `CreatePromptRouter` body under `name`, at `quality_difference`.
fn router_body(name: &str, token: &str, quality_difference: f64) -> Value {
    json!({
        "promptRouterName": name,
        "models": [{ "modelArn": MODEL_ARNS[0] }],
        "fallbackModel": { "modelArn": MODEL_ARNS[1] },
        "routingCriteria": { "responseQualityDifference": quality_difference },
        "clientRequestToken": token,
    })
}

/// A `CreateAdvancedPromptOptimizationJob` body under `job_name`.
fn optimization_body(job_name: &str, token: &str, tags: Option<Value>) -> Value {
    let mut body = json!({
        "jobName": job_name,
        "clientToken": token,
        "inputConfig": { "s3Uri": "s3://prompt-optimization-input/templates.jsonl" },
        "outputConfig": { "s3Uri": "s3://prompt-optimization-output/results/" },
        "modelConfigurations": [{ "modelId": "anthropic.claude-v2" }],
    });
    if let Some(tags) = tags {
        body["tags"] = tags;
    }
    body
}

/// The rows: one per family, each with the member the replay changes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a guardrail, replayed with a description the first request omitted",
            path: "/guardrails",
            created: 202,
            minted_member: "guardrailId",
            first: guardrail_body("token-bound-guardrail", "GuardrailToken1", None),
            other: guardrail_body(
                "token-bound-guardrail",
                "GuardrailToken1",
                Some("a second guardrail under one token"),
            ),
            refusal: "ConflictException",
            stated: CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS.to_string(),
        },
        Row {
            case: "a prompt router, replayed at another routing criteria",
            path: "/prompt-routers",
            created: 200,
            minted_member: "promptRouterArn",
            first: router_body("token bound router", "RouterToken1", 5.0),
            other: router_body("token bound router", "RouterToken1", 20.0),
            refusal: "ValidationException",
            stated: CLIENT_TOKEN_USED_WITH_OTHER_PARAMETERS.to_string(),
        },
        Row {
            case: "an optimization job, replayed under another name",
            path: "/advanced-prompt-optimization-jobs",
            created: 200,
            minted_member: "jobArn",
            first: optimization_body("token-bound-job", "JobToken1", None),
            other: optimization_body("token-bound-job-other", "JobToken1", None),
            refusal: "ConflictException",
            stated: CLIENT_TOKEN_ALREADY_EXISTS.to_string(),
        },
        Row {
            case: "an optimization job, replayed with a tag list the first request omitted",
            path: "/advanced-prompt-optimization-jobs",
            created: 200,
            minted_member: "jobArn",
            first: optimization_body("token-bound-tagged-job", "JobToken2", None),
            other: optimization_body(
                "token-bound-tagged-job",
                "JobToken2",
                Some(json!([{ "key": "team", "value": "search" }])),
            ),
            refusal: "ConflictException",
            stated: CLIENT_TOKEN_ALREADY_EXISTS.to_string(),
        },
    ]
}

async fn create(emu: &Emulator, path: &str, body: Value) -> Reply {
    emu.call("POST", path, Some(body)).await
}

/// RULE: the token answers for the request it was bound to, and is refused for any other.
#[tokio::test]
async fn a_token_answers_for_the_request_it_was_first_used_with() {
    let emu = emulator();

    for row in rows() {
        let case = row.case;

        let first = create(&emu, row.path, row.first.clone()).await;
        assert_eq!(
            first.status, row.created,
            "case {case}: the first create must be admitted ({}), got {} {:?}",
            row.created, first.status, first.body
        );
        let minted = first.text(row.minted_member);

        // The SAME request under that token answers with what the first call minted and mints
        // nothing new.
        let replay = create(&emu, row.path, row.first.clone()).await;
        assert_eq!(
            replay.status, row.created,
            "case {case}: an identical replay must be admitted, got {} {:?}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.text(row.minted_member),
            minted,
            "case {case}: an identical replay must answer with the resource the first call \
             minted ({minted}), got {:?}",
            replay.get(row.minted_member)
        );

        // ANY other request under that token is refused, in the class and the sentence this
        // API words the refusal with — and mints nothing.
        let refused = create(&emu, row.path, row.other.clone()).await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some(row.refusal)),
            "case {case}: a token bound to another request must be refused 400 {}, got {} {:?}",
            row.refusal,
            refused.status,
            refused.body
        );
        let stated = refused
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            stated, row.stated,
            "case {case}: expected the sentence {:?}, got {stated:?}",
            row.stated
        );
        assert!(
            refused.body.get(row.minted_member).is_none(),
            "case {case}: a refused create mints nothing, got {:?}",
            refused.body
        );
    }
}

/// RULE, the scope half: a binding belongs to ONE operation in ONE Region, so the same token
/// used by another operation, or in another Region, is bound to nothing and mints a resource
/// of its own.
#[tokio::test]
async fn a_binding_belongs_to_one_operation_and_one_region() {
    let emu = emulator();
    let token = "SharedToken1";

    let router = create(&emu, "/prompt-routers", router_body("scoped router", token, 5.0)).await;
    assert_eq!(
        router.status, 200,
        "case the first create: a router must be minted, got {} {:?}",
        router.status, router.body
    );

    // ANOTHER operation under the same token: an independent request.
    let job = create(
        &emu,
        "/advanced-prompt-optimization-jobs",
        optimization_body("scoped-job", token, None),
    )
    .await;
    assert_eq!(
        job.status, 200,
        "case another operation: the token is bound per operation, so this create must be \
         admitted, got {} {:?}",
        job.status, job.body
    );

    // ANOTHER Region under the same token and the same operation: also independent, because
    // the token index is keyed by the Region the request addressed.
    let elsewhere = emu
        .call_in_region(
            "eu-central-1",
            "POST",
            "/advanced-prompt-optimization-jobs",
            Some(optimization_body("scoped-job-elsewhere", token, None)),
        )
        .await;
    assert_eq!(
        elsewhere.status, 200,
        "case another region: the token is bound per region, so this create must be admitted, \
         got {} {:?}",
        elsewhere.status, elsewhere.body
    );
    assert_ne!(
        elsewhere.text("jobArn"),
        job.text("jobArn"),
        "case another region: the two creates must mint two jobs"
    );
    assert!(
        elsewhere.text("jobArn").contains("eu-central-1"),
        "case another region: the job must be minted in the region its create addressed, got \
         {:?}",
        elsewhere.get("jobArn")
    );
    assert!(
        job.text("jobArn").contains(REGION),
        "case the first job: it must be minted in the region its create addressed, got {:?}",
        job.get("jobArn")
    );
}
