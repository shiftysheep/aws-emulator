// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the ONE sentence every paginated listing of this service
//! refuses an unusable `NextToken` with.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test: a `NextToken` a listing cannot resolve against its current result
//! set — one this service never issued, and one it issued for a boundary the set no longer
//! holds — is refused HTTP 400 `ValidationException` with fixed text that interpolates
//! NOTHING: not the token, not the member it arrived in, not the resource the listing was
//! asked about. WHICH fixed sentence is the answering operation's: the listings of a
//! pipeline's RUNS and of a run's contents state `Invalid or expired next token`, while every
//! other paginated listing states the service's own template unfilled, so even the `{0}`
//! placeholder stands for no value of the request. The rows span the listings on either side
//! of that split and the forms an
//! unusable token arrives in, so each sentence is asserted of several operations rather than
//! of one.

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use super::pipeline_lifecycle::{create_body, definition, step, token};
use service_com_amazonaws_sagemaker_sagemaker::state::encode_page_token;

/// The sentence SageMaker refuses an unusable page token with on the listings that state its
/// template: fixed text with no
/// variable part at all — the service states its own template unfilled, so the `{0}`
/// placeholder and its quotes are part of the sentence.
const UNUSABLE_TOKEN: &str = "Invalid pagination token because \"{0}\".";

/// And the sentence the pipeline-execution listings refuse the same token with: fixed text in
/// full, with no trailing period.
const UNUSABLE_TOKEN_PIPELINE_EXECUTIONS: &str = "Invalid or expired next token";

/// Which of the two sentences `operation` states for a token it cannot resolve.
fn expected_sentence(operation: &str) -> &'static str {
    match operation {
        "ListPipelineExecutions"
        | "ListPipelineParametersForExecution"
        | "ListPipelineExecutionSteps" => UNUSABLE_TOKEN_PIPELINE_EXECUTIONS,
        _ => UNUSABLE_TOKEN,
    }
}

/// The pipeline the pipeline-scoped listings below are asked about, so their refusals are
/// about the TOKEN rather than about a pipeline nobody created.
const PIPELINE: &str = "tokenprobepipeline";

/// The forms an unusable `NextToken` arrives in: a well-formed string the service never
/// issued (the shape a client that forged or copied one presents), a value that is no token
/// of this service's own format at all, and this service's own format naming a boundary no
/// result set holds.
fn token_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "a well-formed token the service never issued",
            "c2ltMnJlYWwtZm9yZ2VkLXRva2Vu".to_string(),
        ),
        (
            "a value in no token format of this service",
            "not-a-page-token".to_string(),
        ),
        (
            "this service's own format naming a boundary nothing holds",
            encode_page_token("no-such-boundary"),
        ),
    ]
}

/// RULE: every paginated listing of this service refuses a `NextToken` it cannot resolve
/// with HTTP 400 `ValidationException` and the one fixed sentence that listing states,
/// whatever form the token arrived in.
#[tokio::test]
async fn every_listing_refuses_an_unresolvable_token_in_one_sentence() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &create_body(
                PIPELINE,
                &definition(json!([step("Only", &[])])),
                &token(PIPELINE),
            ),
        )
        .await;
    let execution_arn = str_field(
        &emulator
            .ok(
                "StartPipelineExecution",
                &json!({
                    "PipelineName": PIPELINE,
                    "ClientRequestToken": token("tokenproberun"),
                }),
            )
            .await,
        "PipelineExecutionArn",
    );

    // Rows differ along the LISTING the token is presented to: the two the recorded
    // divergence was found on, a listing scoped to another resource, and listings over a
    // store that holds nothing of that kind at all — every one of which resolves its token
    // through the crate's one page-token vocabulary.
    let listings: Vec<(&str, Value)> = vec![
        (
            "ListPipelineExecutions",
            json!({ "PipelineName": PIPELINE }),
        ),
        (
            "ListPipelineParametersForExecution",
            json!({ "PipelineExecutionArn": execution_arn }),
        ),
        (
            "ListPipelineExecutionSteps",
            json!({ "PipelineExecutionArn": execution_arn }),
        ),
        (
            "ListPipelineVersions",
            json!({ "PipelineName": PIPELINE }),
        ),
        ("ListPipelines", json!({})),
        ("ListModels", json!({})),
        ("ListEndpoints", json!({})),
        ("ListEndpointConfigs", json!({})),
        ("ListExperiments", json!({})),
    ];

    for (operation, body) in listings {
        for (form, unusable) in token_forms() {
            let case = format!("{operation}/{form}");
            let mut request = body.clone();
            request["NextToken"] = json!(unusable);
            let expected = expected_sentence(operation);
            let (status, refused) = emulator.call(operation, &request).await;
            assert_eq!(
                (status, error_code(&refused).as_str(), message(&refused).as_str()),
                (400, "ValidationException", expected),
                "case {case:?}: expected 400 ValidationException {expected:?}, got \
                 {status} with {refused}"
            );
            assert!(
                !message(&refused).contains(&unusable)
                    && !message(&refused).contains("NextToken"),
                "case {case:?}: the sentence interpolates nothing — not the token, not the \
                 member name: the service states its own template unfilled, so the `{{0}}` \
                 placeholder stands for no value of the request — got {refused}"
            );
        }
    }
}

/// RULE: a token this service DID issue, for a boundary its result set no longer holds, is
/// the same unusable token and carries the same sentence — so the refusal is about what the
/// token resolves to now, not about where it came from.
#[tokio::test]
async fn a_token_issued_for_a_boundary_the_set_no_longer_holds_refuses_alike() {
    let emulator = Emulator::new();
    // Two pipelines, so the first page of a one-entry listing leaves a further page and the
    // listing issues a token for the boundary it stopped at.
    let names = ["stalefirst", "stalesecond"];
    for name in names {
        emulator
            .ok(
                "CreatePipeline",
                &create_body(name, &definition(json!([step("Only", &[])])), &token(name)),
            )
            .await;
    }

    let page = emulator
        .ok("ListPipelines", &json!({ "MaxResults": 1 }))
        .await;
    let issued = str_field(&page, "NextToken");

    // While the boundary stands, the issued token resumes the listing rather than being
    // refused: it is the REMOVAL below that makes it unusable.
    let resumed = emulator
        .ok("ListPipelines", &json!({ "NextToken": issued }))
        .await;
    assert!(
        resumed
            .get("PipelineSummaries")
            .and_then(Value::as_array)
            .is_some_and(|summaries| !summaries.is_empty()),
        "case \"the boundary still stands\": the issued token resumes the listing, got \
         {resumed}"
    );

    for name in names {
        emulator
            .ok(
                "DeletePipeline",
                &json!({
                    "PipelineName": name,
                    "ClientRequestToken": token(&format!("delete-{name}")),
                }),
            )
            .await;
    }

    let (status, refused) = emulator
        .call("ListPipelines", &json!({ "NextToken": issued }))
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str(), message(&refused).as_str()),
        (400, "ValidationException", UNUSABLE_TOKEN),
        "case \"the boundary is gone\": a token issued for a boundary the set no longer \
         holds carries the same sentence, got {status} with {refused}"
    );
}
