// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the refusals a MALFORMED IDENTIFIER and an unusable pagination
//! TOKEN earn, and for where each is decided relative to the store lookup.
//!
//! Three RULES, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! 1. a value naming a resource in ARN FORM is read as an ARN before anything is looked up,
//!    and one that leaves a field an ARN requires EMPTY names no ARN at all: 400
//!    `ValidationException` `Unable to construct ARN given <the value>`, never the not-found
//!    of a resource the request never named;
//! 2. a pagination token is about the result set of the resource the request names, so the
//!    RESOURCE is resolved first: a token handed with a name no resource answers to is
//!    answered with that resource's not-found, and a token this service never issued is
//!    refused only once the resource it names is there;
//! 3. an unusable pagination token is refused in the words SageMaker words that refusal in,
//!    whichever listing it reached and whichever way the token is unusable.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! harness `inference_deployment_lifecycle` declares, so what these tests exercise is what a
//! real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::pipeline_lifecycle::{create_body as pipeline_body, definition, step, token};
use service_com_amazonaws_sagemaker_sagemaker::state::encode_page_token;

/// A pipeline this account holds, so the refusals below are not the not-found of a pipeline
/// nobody created.
const PIPELINE: &str = "arn-form-probe-pipeline";

/// One operation the rule is asserted over: its wire name, and the request body that names
/// the pipeline for it.
type Operation = (&'static str, fn(&str) -> Value);

/// The sentence SageMaker refuses a pagination token it cannot resolve against the current
/// result set with: fixed text in full, interpolating neither the token nor the member it
/// arrived in.
const UNUSABLE_TOKEN: &str = "Invalid pagination token because \"{0}\".";

/// RULE: a value naming a resource in ARN form with a field an ARN requires left empty names
/// no ARN, so it is refused as the malformed input it is — before any lookup, in every
/// operation that takes the identifier in either form.
#[tokio::test]
async fn an_arn_no_arn_can_be_constructed_from_is_refused() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &pipeline_body(
                PIPELINE,
                &definition(json!([step("Only", &[])])),
                &token("arn-form-probe"),
            ),
        )
        .await;

    // The Region is the one field this member's own expression admits the empty string at
    // and still matches on (`smithy_query(query="shape",shape="PipelineNameOrArn")`: the
    // Region is `[a-z0-9\-]*`, while the partition, the service, the account and a non-empty
    // resource name are each pinned by that same expression, so a value leaving one of THOSE
    // empty is refused by the constraint walk ahead of any handler). Rows differ along the
    // partition, the account form, and whether the pipeline the ARN names is one this account
    // holds.
    let malformed = [
        (
            "an empty Region",
            format!("arn:aws:sagemaker::{ACCOUNT}:pipeline/{PIPELINE}"),
        ),
        (
            "an empty Region and a pipeline nobody created",
            format!("arn:aws:sagemaker::{ACCOUNT}:pipeline/no-such-pipeline"),
        ),
        (
            "an empty Region in another partition",
            format!("arn:aws-us-gov:sagemaker::{ACCOUNT}:pipeline/{PIPELINE}"),
        ),
        (
            "an empty Region with the service's own account form",
            format!("arn:aws:sagemaker::aws:pipeline/{PIPELINE}"),
        ),
    ];
    // Every operation whose identifier is a `PipelineNameOrArn`, with the other members each
    // one needs beside it.
    let operations: [Operation; 4] = [
        ("DescribePipeline", |name| json!({ "PipelineName": name })),
        ("ListPipelineVersions", |name| json!({ "PipelineName": name })),
        ("ListPipelineExecutions", |name| json!({ "PipelineName": name })),
        ("StartPipelineExecution", |name| {
            json!({
                "PipelineName": name,
                "ClientRequestToken": "7d6c5b4a39281706f5e4d3c2b1a09876",
            })
        }),
    ];

    for (case, value) in malformed {
        for (operation, body) in operations {
            let (status, refused) = emulator.call(operation, &body(&value)).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {operation} with {case:?}: expected 400 ValidationException, got \
                 {status} with {refused}"
            );
            assert_eq!(
                message(&refused),
                format!("Unable to construct ARN given {value}"),
                "case {operation} with {case:?}: expected the unconstructable-ARN sentence, \
                 got {:?}",
                message(&refused)
            );
        }
    }

    // The control: the SAME identifier with every field an ARN requires resolves the
    // pipeline, so the ARN form itself is not what the refusal is about.
    let whole = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:pipeline/{PIPELINE}");
    let (status, described) = emulator
        .call("DescribePipeline", &json!({ "PipelineName": whole }))
        .await;
    assert_eq!(
        status, 200,
        "case \"a whole ARN\": the pipeline resolves, got {status} with {described}"
    );
}

/// RULE: a pagination token is about the result set of the resource the request names, so the
/// resource is resolved first — a token handed with a name no resource answers to is answered
/// with that resource's own not-found.
#[tokio::test]
async fn a_token_for_a_resource_nobody_holds_is_answered_as_the_not_found_it_is() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateFeatureGroup",
            &crate::recorded_read_members::feature_group_body("token-order-probe", json!({})),
        )
        .await;

    // Rows differ along the token's form and along whether the group it is handed with is one
    // this account holds: the token decides the refusal only once the group does exist.
    let rows: [(&str, &str, &str); 4] = [
        (
            "a token this operation never issued, for a group nobody holds",
            "no-such-feature-group",
            "AAAAAUkZ",
        ),
        (
            "the empty token, for a group nobody holds",
            "no-such-feature-group",
            "",
        ),
        (
            "a token this operation never issued, for a group that exists",
            "token-order-probe",
            "AAAAAUkZ",
        ),
        (
            "the empty token, for a group that exists",
            "token-order-probe",
            "",
        ),
    ];

    for (case, group, token) in rows {
        let (status, answered) = emulator
            .call(
                "DescribeFeatureGroup",
                &json!({ "FeatureGroupName": group, "NextToken": token }),
            )
            .await;
        let held = group == "token-order-probe";
        let expected = match (held, token.is_empty()) {
            // A group nobody holds is the not-found it is, whatever token came with it.
            (false, _) => "ResourceNotFound",
            // A group that is there, with a token it never issued: the token is the fault.
            (true, false) => "ValidationException",
            // A group that is there, with the one token it issues: described.
            (true, true) => "",
        };
        let code = error_code(&answered);
        assert_eq!(
            (status, code.as_str()),
            (if expected.is_empty() { 200 } else { 400 }, expected),
            "case {case:?}: expected {expected:?}, got {status} with {answered}"
        );
        if !held {
            assert_eq!(
                message(&answered),
                format!(
                    "Resource Not Found: Amazon SageMaker can't find a FeatureGroup with name \
                     {group}"
                ),
                "case {case:?}: expected the group's own not-found sentence, got {:?}",
                message(&answered)
            );
        } else if !token.is_empty() {
            assert_eq!(
                message(&answered),
                UNUSABLE_TOKEN,
                "case {case:?}: expected the unusable-token sentence, got {:?}",
                message(&answered)
            );
        }
    }
}

/// RULE: an unusable pagination token is refused in the words SageMaker words that refusal
/// in, whichever listing it reached and whichever way the token is unusable.
#[tokio::test]
async fn an_unusable_pagination_token_is_refused_in_the_services_own_words() {
    let emulator = Emulator::new();

    // Rows differ along the listing the token reached (three whose result set is a list of
    // records, one of names) and along the way the token is unusable: one no listing ever
    // minted, one that is hex of a boundary no result set holds, and one that is empty of
    // everything but its encoding.
    let rows: [(&str, &str, Value); 6] = [
        (
            "a token no listing minted",
            "ListTransformJobs",
            json!({ "NextToken": "not-a-page-token" }),
        ),
        (
            "a token no listing minted, on a listing of routers",
            "ListInferenceRouters",
            json!({ "NextToken": "not-a-page-token" }),
        ),
        (
            "hex of a boundary the set does not hold, on a listing of routers",
            "ListInferenceRouters",
            json!({ "NextToken": encode_page_token("no-such-inference-router") }),
        ),
        (
            "hex of a boundary the set does not hold",
            "ListTransformJobs",
            json!({ "NextToken": encode_page_token("no-such-transform-job") }),
        ),
        (
            "a token no listing minted, on another listing",
            "ListArtifacts",
            json!({ "NextToken": "not-a-page-token" }),
        ),
        (
            "hex of a boundary the set does not hold, on a listing of names",
            "ListPipelines",
            json!({ "NextToken": encode_page_token("no-such-pipeline") }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, refused) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {operation} with {case:?}: expected 400 ValidationException, got {status} \
             with {refused}"
        );
        assert_eq!(
            message(&refused),
            UNUSABLE_TOKEN,
            "case {operation} with {case:?}: expected the unusable-token sentence, got {:?}",
            message(&refused)
        );
    }
}
