// SPDX-License-Identifier: CC0-1.0

//! How this service's list operations judge their FILTER and CURSOR inputs, over the
//! wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<operation>`).
//!
//! Three rules, each asserted over a table of inputs rather than one request:
//!
//! * a `regionFilter` whose value satisfies `AWSRegionName`'s length bound but names no
//!   AWS Region selects nothing that exists, so the listing is refused rather than
//!   answered with the unfiltered catalog;
//! * a pagination cursor this service never issued describes no page of any resource, so
//!   it is refused before the resource the page would be read from is resolved;
//! * an execution id that arrived in a FILTER is reported back in the not-found sentence
//!   as the member that carried it states it: the filter's own `pipelineExecutionId` names
//!   the id, exactly as the id an operation's own member addresses the execution with is,
//!   while the nested `latestInPipelineExecution` member leaves that slot unresolved.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{creation_run, declaration, Emulator, ACCOUNT_ID};

/// How a case builds the filter that carries one execution id.
type ExecutionFilter = fn(&str) -> Value;

/// The bounds `AWSRegionName` is held to (`smithy_query(query="shape",
/// shape="AWSRegionName")` -> `length 4..30`), which both `regionFilter` members target.
const REGION_FILTER_LENGTH: (usize, usize) = (4, 30);

/// Regions the shared catalog holds, chosen to span its commercial, China and GovCloud
/// partitions and the shortest and longest labels it carries — the catalog every
/// Region-valued member of this emulator is checked against, so a row here is a row that
/// catalog has to admit.
const KNOWN_REGION_ROWS: [&str; 5] = [
    "us-east-1",
    "eu-west-1",
    "ap-southeast-2",
    "cn-north-1",
    "us-gov-west-1",
];

/// The two listings that take a `regionFilter` (`smithy_query(query="operation",
/// operation="ListActionTypes,ListRuleTypes")`), with the member their page reports.
const REGION_FILTERED_LISTINGS: [(&str, &str); 2] = [
    ("ListActionTypes", "actionTypes"),
    ("ListRuleTypes", "ruleTypes"),
];

/// RULE: a `regionFilter` inside `AWSRegionName`'s length bound that names no AWS Region
/// is refused HTTP 400 `ValidationException`, naming the value it rejected; a value
/// outside that bound is refused by the modelled constraint instead, and a value naming a
/// Region is served.
///
/// The rows differ in the label's alphabet, its shape and its length — both bounds of the
/// admitted length, one character past each, and well-formed labels of no Region — and in
/// which of the two Region-filtered listings is presented with it.
#[tokio::test]
async fn a_region_filter_naming_no_region_is_refused_by_every_region_filtered_listing() {
    let emulator = Emulator::new();
    let (shortest, longest) = REGION_FILTER_LENGTH;

    // (case, a label inside the length bound that names no Region)
    let no_such_region: Vec<(&str, String)> = vec![
        ("the shortest label the member admits", "r".repeat(shortest)),
        ("a well-formed label of no Region", "us-nowhere-1".to_string()),
        ("a Region's own label mis-cased", "US-EAST-1".to_string()),
        ("a Region label with a trailing digit", "eu-west-99".to_string()),
        ("the longest label the member admits", "a".repeat(longest)),
    ];

    for (operation, items) in REGION_FILTERED_LISTINGS {
        for (case, filter) in &no_such_region {
            let refusal = emulator
                .refusal(operation, &json!({"regionFilter": filter}))
                .await;
            assert_eq!(
                refusal,
                (
                    400,
                    "ValidationException".to_string(),
                    format!(
                        "The region filter {filter} for the request is not a valid AWS \
                         region. Check the configured Region and try again."
                    )
                ),
                "case {case:?} via {operation}: a filter naming no Region is refused, \
                 got {refusal:?}"
            );
        }

        // One character past either bound never reaches the Region lookup: the modelled
        // constraint is what refuses it, and that refusal names the member and the bound.
        for (case, filter, requirement) in [
            (
                "one character under the lower bound",
                "r".repeat(shortest - 1),
                format!("Member must have length greater than or equal to {shortest}"),
            ),
            (
                "one character over the upper bound",
                "r".repeat(longest + 1),
                format!("Member must have length less than or equal to {longest}"),
            ),
        ] {
            let refusal = emulator
                .refusal(operation, &json!({"regionFilter": filter}))
                .await;
            assert_eq!(
                refusal,
                (
                    400,
                    "ValidationException".to_string(),
                    format!(
                        "1 validation error detected: Value at 'regionFilter' failed to \
                         satisfy constraint: {requirement}"
                    )
                ),
                "case {case:?} via {operation}: a value outside the modelled bound is \
                 refused by the constraint, got {refusal:?}"
            );
        }

        // And a value that DOES name a Region is served: the rule is the lookup, not a
        // refusal of every filter.
        for region in KNOWN_REGION_ROWS {
            let (status, response) = emulator
                .call(operation, &json!({"regionFilter": region}))
                .await;
            assert_eq!(
                status, 200,
                "case {region:?} via {operation}: a filter naming a Region is served, \
                 got {status} with {response}"
            );
            assert!(
                response[items].as_array().is_some_and(|page| !page.is_empty()),
                "case {region:?} via {operation}: the published catalog belongs to every \
                 Region, got {response}"
            );
        }
    }
}

/// RULE: a `nextToken` this service never issued is refused HTTP 400
/// `InvalidNextTokenException` before the resource whose page it names is resolved, so a
/// request carrying both a stale cursor and an ARN that resolves to nothing learns about
/// the cursor; a cursor the listing DID issue is resolved, and the ARN then decides the
/// answer.
///
/// The rows differ in the token (not base64 at all, base64 of text carrying no cursor
/// kind, a cursor of another listing's kind) and in the resource kind the ARN names
/// (pipeline, webhook, custom action type — the three kinds `state::tag_target` resolves),
/// none of which the account holds.
#[tokio::test]
async fn an_unissued_cursor_is_refused_before_the_resource_the_page_names() {
    let emulator = Emulator::new();
    emulator
        .ok("CreatePipeline", &json!({"pipeline": declaration("tagged")}))
        .await;
    let held = format!("arn:aws:codepipeline:us-east-1:{ACCOUNT_ID}:tagged");
    emulator
        .ok(
            "TagResource",
            &json!({
                "resourceArn": held,
                "tags": [{"key": "one", "value": "1"}, {"key": "two", "value": "2"}],
            }),
        )
        .await;

    // (case, an ARN of the right form that names nothing the account holds)
    let absent: Vec<(&str, String)> = vec![
        (
            "a pipeline the account does not hold",
            format!("arn:aws:codepipeline:us-east-1:{ACCOUNT_ID}:no-such-pipeline"),
        ),
        (
            "a webhook the account does not hold",
            format!("arn:aws:codepipeline:us-east-1:{ACCOUNT_ID}:webhook:no-such-webhook"),
        ),
        (
            "an action type the account does not hold",
            format!(
                "arn:aws:codepipeline:us-east-1:{ACCOUNT_ID}:actiontype:Custom/Build/None/1"
            ),
        ),
    ];

    // (case, a token no listing of this service issued)
    let unissued: Vec<(&str, String)> = vec![
        ("not base64 at all", "not-a-token-this-service-issued".to_string()),
        ("base64 of text with no cursor kind", "ZGVtbw==".to_string()),
        (
            "base64 of a cursor kind no listing of this service issues",
            "a2luZDpkZW1v".to_string(),
        ),
    ];

    for (arn_case, arn) in &absent {
        // Without a cursor the ARN is what the request is refused on, so the ordering
        // below is the cursor winning and not the resource never being resolved.
        let (status, code, _) = emulator
            .refusal("ListTagsForResource", &json!({"resourceArn": arn}))
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {arn_case:?}: an ARN naming nothing held is refused on the resource, \
             got {status} {code}"
        );

        for (token_case, token) in &unissued {
            let refusal = emulator
                .refusal(
                    "ListTagsForResource",
                    &json!({"resourceArn": arn, "nextToken": token}),
                )
                .await;
            assert_eq!(
                refusal,
                (
                    400,
                    "InvalidNextTokenException".to_string(),
                    "The provided next token is invalid.".to_string()
                ),
                "case {token_case:?} with {arn_case:?}: the cursor is judged before the \
                 resource, got {refusal:?}"
            );
        }
    }

    // A cursor this listing DID issue is not refused: it resumes the page on the resource
    // that issued it, and names a resource the account does not hold only to be refused on
    // THAT resource.
    let first = emulator
        .ok(
            "ListTagsForResource",
            &json!({"resourceArn": held, "maxResults": 1}),
        )
        .await;
    let issued = first["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a first page of one tag carries a cursor, got {first}"))
        .to_string();
    let second = emulator
        .ok(
            "ListTagsForResource",
            &json!({"resourceArn": held, "nextToken": issued}),
        )
        .await;
    assert_eq!(
        second["tags"],
        json!([{"key": "two", "value": "2"}]),
        "the issued cursor resumes where the first page stopped, got {second}"
    );
    for (arn_case, arn) in &absent {
        let (status, code, _) = emulator
            .refusal(
                "ListTagsForResource",
                &json!({"resourceArn": arn, "nextToken": issued}),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceNotFoundException"),
            "case {arn_case:?}: a cursor this listing issued leaves the ARN to decide, \
             got {status} {code}"
        );
    }
}

/// RULE: the execution an execution-history filter names is reported in
/// `PipelineExecutionNotFoundException`'s sentence as the FILTER MEMBER that carried it
/// states it — the filter's own `pipelineExecutionId` names the id, exactly as the id an
/// operation's own member addresses the execution with is, and the nested
/// `latestInPipelineExecution` member leaves that slot unresolved — while the pipeline-name
/// slot is filled from the request either way.
///
/// The rows differ in the id (one nothing minted, the all-zero id, and a REAL execution of
/// ANOTHER pipeline), in the filter member it arrived on (`pipelineExecutionId` and
/// `latestInPipelineExecution`, both `PipelineExecutionId`-targeted) and in the listing
/// presented with it; the pipeline's OWN execution is still served, so the rule is the
/// lookup and not a refusal of every filter.
#[tokio::test]
async fn an_execution_id_a_filter_named_is_reported_as_its_member_states_it() {
    let emulator = Emulator::new();
    for name in ["filtered", "elsewhere"] {
        emulator
            .ok("CreatePipeline", &json!({"pipeline": declaration(name)}))
            .await;
    }
    let own = creation_run(&emulator, "filtered").await;
    let other_pipelines = creation_run(&emulator, "elsewhere").await;

    // (case, an id that is no execution of "filtered") — every value satisfies
    // `PipelineExecutionId`'s modelled pattern, so each reaches the lookup.
    let ids: Vec<(&str, String)> = vec![
        (
            "an id nothing minted",
            "6f9619ff-8b86-4011-b42d-00c04fc964ff".to_string(),
        ),
        ("the all-zero id", "00000000-0000-0000-0000-000000000000".to_string()),
        ("a real execution of another pipeline", other_pipelines.clone()),
    ];

    // (case, the filter carrying the id, what the refusal's execution-id slot states for
    // that member) — the nested member's id is left unresolved in the sentence, which the
    // recorded service states as the four characters below.
    let filters: Vec<(&str, ExecutionFilter, Option<&str>)> = vec![
        (
            "filter.pipelineExecutionId",
            (|id| json!({"pipelineExecutionId": id})) as ExecutionFilter,
            None,
        ),
        (
            "filter.latestInPipelineExecution",
            (|id| {
                json!({
                    "latestInPipelineExecution": {
                        "pipelineExecutionId": id,
                        "startTimeRange": "Latest",
                    }
                })
            }) as ExecutionFilter,
            Some("null"),
        ),
    ];

    for operation in ["ListActionExecutions", "ListRuleExecutions"] {
        for (id_case, id) in &ids {
            for (filter_case, build, unresolved) in &filters {
                let stated = unresolved.unwrap_or(id.as_str());
                let refusal = emulator
                    .refusal(
                        operation,
                        &json!({"pipelineName": "filtered", "filter": build(id)}),
                    )
                    .await;
                assert_eq!(
                    refusal,
                    (
                        400,
                        "PipelineExecutionNotFoundException".to_string(),
                        format!(
                            "Pipeline Execution with id '{stated}' does not exist in pipeline \
                             with name 'filtered'"
                        )
                    ),
                    "case {id_case:?} on {filter_case} via {operation}: the sentence states \
                     the execution as that member states it, got {refusal:?}"
                );
            }

            // The id the operation's OWN member addresses is reported as sent: that
            // request names the execution rather than filtering on it.
            let refusal = emulator
                .refusal(
                    "GetPipelineExecution",
                    &json!({"pipelineName": "filtered", "pipelineExecutionId": id}),
                )
                .await;
            assert_eq!(
                refusal,
                (
                    400,
                    "PipelineExecutionNotFoundException".to_string(),
                    format!(
                        "Pipeline Execution with id '{id}' does not exist in pipeline with \
                         name 'filtered'"
                    )
                ),
                "case {id_case:?} via GetPipelineExecution: the addressed id is reported as \
                 sent, got {refusal:?}"
            );
        }

        // And the pipeline's own execution is served through either filter member.
        for (filter_case, build, _) in &filters {
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({"pipelineName": "filtered", "filter": build(&own)}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {filter_case} via {operation}: the pipeline's own execution is \
                 served, got {status} with {response}"
            );
        }
    }
}
