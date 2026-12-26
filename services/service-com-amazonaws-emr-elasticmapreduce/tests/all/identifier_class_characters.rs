// SPDX-License-Identifier: CC0-1.0

//! What Amazon EMR SAYS when a member that names a resource by its id carries a character no
//! id Amazon EMR mints is drawn from, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE. An id Amazon EMR mints is a short prefixed token of letters, digits and the
//! punctuation that joins them, so a value carrying anything else names no resource the
//! service could ever hold. Such a value is refused as a bad REQUEST — HTTP 400 in the
//! request-validation envelope (`__type` `ValidationException`, a lowercase `message`, no
//! `ErrorCode`), stating Amazon EMR's own sentence `<member> '<value>' is not valid.`: the
//! member as a validator member path spells it and the value as Amazon EMR reports an id of
//! that member's class. That holds for the member WHATEVER shape it targets, so an operation
//! whose member targets a shape declaring the printable-XML `@pattern` answers it exactly as
//! one whose member targets a shape declaring no expression does, and the counted constraint
//! envelope (`1 validation error detected: …`) is never the answer for such a member.
//!
//! A member of a structure the request body NESTS is not a member that names the resource the
//! call is about: no surface of this service resolves an id from it, so a value outside the
//! expression its target declares keeps the counted envelope, naming the position the
//! validating walk reports it at.
//!
//! The rows span what the rule generalises over: WHICH member carries the id (a cluster, a
//! legacy job flow, a notebook execution and a persistent application UI), which operation it
//! arrives on, whether that operation's member targets a shape that declares the expression,
//! whether the operation declares Amazon EMR's own client error, WHICH character sits outside
//! the class and where in the value it sits, and the case the body of the id was sent in.

use serde_json::{json, Value};

use crate::declared_character_range::one_pattern_error;
use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::resource_tags::error_code;

/// The request-validation envelope's `__type`: the layer that answers for a value no id of
/// the member it came in on could be.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The counted envelope's opening, which no refusal of an identifier member may state.
const COUNTED_ENVELOPE: &str = "1 validation error detected";

/// One request that carries an identifier member, with everything else the operation needs
/// beside it.
struct Carrier {
    /// The operation, as `X-Amz-Target` names it.
    operation: &'static str,
    /// The member the identifier arrives on, as the wire spells it.
    member: &'static str,
    /// That member as a validator member path spells it, which is how the refusal names it.
    path: &'static str,
    /// The prefix an id of this member's class is minted with.
    prefix: &'static str,
    /// The prefix the refusal QUOTES such an id under: the minted one for every member but
    /// the persistent-application-UI id, which that surface quotes as the cluster-prefixed id
    /// it derives from.
    quoted_prefix: &'static str,
    /// The rest of the request: the members the operation needs beside the identifier.
    beside: Value,
}

/// The members that name a resource by an id whose SHAPE this service reads, on operations
/// that span both halves of what the model declares for them: `AddInstanceGroups$JobFlowId`,
/// `AddJobFlowSteps$JobFlowId`, `CancelSteps$ClusterId` and
/// `GetOnClusterAppUIPresignedURL$ClusterId` target `XmlStringMaxLen256`, which declares the
/// printable-XML `@pattern`, while `DescribeStep$ClusterId`, `ListSteps$ClusterId` and
/// `DescribeCluster$ClusterId` target `ClusterId`, which declares none
/// (`smithy_query(query="operation", operation="AddInstanceGroups,AddJobFlowSteps,CancelSteps,
/// GetOnClusterAppUIPresignedURL,DescribeStep,ListSteps,DescribeCluster")`). The job-flow and
/// instance-group operations declare NO client error of their own; the rest declare
/// `InvalidRequestException`.
fn carriers() -> Vec<Carrier> {
    vec![
        Carrier {
            operation: "AddInstanceGroups",
            member: "JobFlowId",
            path: "jobFlowId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({
                "InstanceGroups": [{
                    "InstanceRole": "TASK",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                }],
            }),
        },
        Carrier {
            operation: "AddJobFlowSteps",
            member: "JobFlowId",
            path: "jobFlowId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({
                "Steps": [{
                    "Name": "step",
                    "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["true"] },
                }],
            }),
        },
        Carrier {
            operation: "GetOnClusterAppUIPresignedURL",
            member: "ClusterId",
            path: "clusterId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({ "OnClusterAppUIType": "ApplicationMaster" }),
        },
        Carrier {
            operation: "CancelSteps",
            member: "ClusterId",
            path: "clusterId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({ "StepIds": ["s-2AKJHE8T6QQQQ"] }),
        },
        Carrier {
            operation: "DescribeStep",
            member: "ClusterId",
            path: "clusterId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({ "StepId": "s-2AKJHE8T6QQQQ" }),
        },
        Carrier {
            operation: "ListSteps",
            member: "ClusterId",
            path: "clusterId",
            prefix: "j-",
            quoted_prefix: "j-",
            beside: json!({}),
        },
        Carrier {
            operation: "DescribeNotebookExecution",
            member: "NotebookExecutionId",
            path: "notebookExecutionId",
            prefix: "ex-",
            quoted_prefix: "ex-",
            beside: json!({}),
        },
        Carrier {
            operation: "DescribePersistentAppUI",
            member: "PersistentAppUIId",
            path: "persistentAppUIId",
            prefix: "p-",
            // That surface judges the id as the cluster-prefixed id it derives from, and
            // quotes it back under that prefix.
            quoted_prefix: "j-",
            beside: json!({}),
        },
    ]
}

/// Characters no id Amazon EMR mints is drawn from.
///
/// SOURCE: an id is a prefix and a body of ASCII letters and digits, joined by the hyphen or
/// the underscore, so every character here is outside that class. The rows span the
/// characters the member's declared `@pattern` ALSO refuses — one below the lowest range it
/// names (`\u0020`), another C0 control character, the NUL character and one past the second
/// range it names (`\uFFFD`) — and two the expression ADMITS and the class does not: the tab
/// it names on its own and a printable full stop.
const OUTSIDE_THE_CLASS: [(&str, char); 6] = [
    ("one character below the expression's lowest range", '\u{1F}'),
    ("a C0 control character", '\u{7}'),
    ("the NUL character", '\u{0}'),
    ("one character past the expression's second range", '\u{FFFE}'),
    ("a tab the expression names on its own", '\t'),
    ("a printable character the class leaves out", '.'),
];

/// Where in the body the character sits — the rule is about the character, not its position.
fn placements(prefix: &str, character: char) -> Vec<(&'static str, String)> {
    vec![
        ("leading", format!("{prefix}{character}ABCDEFGHIJKL")),
        ("inside", format!("{prefix}ABCDEF{character}GHIJKL")),
        ("trailing", format!("{prefix}ABCDEFGHIJKL{character}")),
    ]
}

/// The request a carrier makes for the identifier `value`.
fn request(carrier: &Carrier, value: &str) -> Value {
    let mut body = carrier.beside.clone();
    body[carrier.member] = json!(value);
    body
}

/// The value a refusal of `value` on `carrier` quotes back: the prefix that member's
/// refusals quote an id under, and the body exactly as the request sent it — these rows send
/// an upper-case body, so the case Amazon EMR reports a minted body in is the case it was
/// sent in (the test below is the one that varies it).
fn quoted(carrier: &Carrier, value: &str) -> String {
    format!(
        "{}{}",
        carrier.quoted_prefix,
        value.strip_prefix(carrier.prefix).unwrap_or(value)
    )
}

/// THE RULE: a character outside the class an Amazon EMR id is drawn from is refused with
/// Amazon EMR's own member-named sentence in the request-validation envelope, never with the
/// counted constraint envelope of the expression the member's target happens to declare.
#[tokio::test]
async fn a_character_outside_the_id_class_is_refused_naming_the_member_that_carries_it() {
    let emr = Emr::new();
    // A cluster the account holds, so no row below is refused for an empty service.
    let live = emr.run_job_flow(kept_alive_request("identifier-characters")).await;
    assert!(!live.is_empty(), "the launch must answer a cluster id");

    for carrier in carriers() {
        for (character, offender) in OUTSIDE_THE_CLASS {
            for (placement, value) in placements(carrier.prefix, offender) {
                let case = format!(
                    "{} with {character} {placement} in its {}",
                    carrier.operation, carrier.member
                );
                let (status, payload) = emr.call(carrier.operation, request(&carrier, &value)).await;
                assert_refused(&case, status, &payload, REQUEST_VALIDATION);
                let said = error_message(&payload);
                assert_eq!(
                    said,
                    format!("{} '{}' is not valid.", carrier.path, quoted(&carrier, &value)),
                    "case {case:?}: expected the member-named refusal, got {payload}"
                );
                assert!(
                    !said.starts_with(COUNTED_ENVELOPE),
                    "case {case:?}: the counted envelope is not this refusal's, got {said:?}"
                );
                assert_eq!(
                    error_code(&payload),
                    None,
                    "case {case:?}: the request-validation envelope carries no ErrorCode, got \
                     {payload}"
                );
            }
        }
    }
}

/// THE RULE's quoting half: the value the sentence states is the id as Amazon EMR REPORTS
/// one of that class — the prefix it mints such an id with and the body behind it in the
/// upper case it mints a body in — while a value carrying no such prefix is no id of that
/// form at all and is quoted exactly as sent.
#[tokio::test]
async fn the_refused_value_is_quoted_as_amazon_emr_reports_an_id_of_that_class() {
    let emr = Emr::new();
    let offender = '\u{1F}';
    // (case, the operation, the member, the member path, the value sent, the value quoted)
    let rows: [(&str, &str, &str, &str, String, String); 5] = [
        (
            "a lower-case job flow id on the legacy addition",
            "AddInstanceGroups",
            "JobFlowId",
            "jobFlowId",
            format!("j-4kq{offender}7mzr2"),
            format!("j-4KQ{offender}7MZR2"),
        ),
        (
            "a lower-case job flow id on the legacy step submission",
            "AddJobFlowSteps",
            "JobFlowId",
            "jobFlowId",
            format!("j-4kq{offender}7mzr2"),
            format!("j-4KQ{offender}7MZR2"),
        ),
        (
            "a lower-case cluster id on the on-cluster interface read",
            "GetOnClusterAppUIPresignedURL",
            "ClusterId",
            "clusterId",
            format!("j-wwwwww{offender}wwwwww"),
            format!("j-WWWWWW{offender}WWWWWW"),
        ),
        (
            "a lower-case cluster id on a step read",
            "DescribeStep",
            "ClusterId",
            "clusterId",
            format!("j-abcdef{offender}ghijkl"),
            format!("j-ABCDEF{offender}GHIJKL"),
        ),
        (
            "a cluster ARN, which carries no minted prefix at all",
            "DescribeStep",
            "ClusterId",
            "clusterId",
            "arn:aws:elasticmapreduce:us-east-1:000000000000:cluster/j-abcdef".to_string(),
            "arn:aws:elasticmapreduce:us-east-1:000000000000:cluster/j-abcdef".to_string(),
        ),
    ];

    for (case, operation, member, path, sent, reported) in rows {
        let mut body = match operation {
            "AddInstanceGroups" => json!({
                "InstanceGroups": [{
                    "InstanceRole": "TASK",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                }],
            }),
            "AddJobFlowSteps" => json!({
                "Steps": [{
                    "Name": "step",
                    "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["true"] },
                }],
            }),
            "DescribeStep" => json!({ "StepId": "s-2AKJHE8T6QQQQ" }),
            _ => json!({ "OnClusterAppUIType": "ApplicationMaster" }),
        };
        body[member] = json!(sent);
        let (status, payload) = emr.call(operation, body).await;
        assert_refused(case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            format!("{path} '{reported}' is not valid."),
            "case {case:?}: expected the value as Amazon EMR reports one, got {payload}"
        );
    }
}

/// THE OTHER HALF: a member of a structure the body NESTS names no resource this service
/// resolves an id from, so the same character is refused in the counted constraint envelope,
/// naming the position the validating walk reports it at — ahead of the resolution of the
/// cluster or the group the call also names.
#[tokio::test]
async fn a_nested_members_expression_keeps_the_counted_envelope() {
    let emr = Emr::new();
    let offender = '\u{1}';
    let group_id = format!("ig-2KD7RM9QX4TWB{offender}");
    let bid_price = format!("0.20{offender}");
    let group_name = format!("task{offender}group");
    // (case, the operation, the request, the value refused, the position the clause names)
    let rows: [(&str, &str, Value, String, &str); 4] = [
        (
            "the id of the first group an instance-group modification names",
            "ModifyInstanceGroups",
            json!({ "InstanceGroups": [{ "InstanceGroupId": &group_id, "InstanceCount": 2 }] }),
            group_id.clone(),
            "instanceGroups.1.member.instanceGroupId",
        ),
        (
            "the id of the second group it names",
            "ModifyInstanceGroups",
            json!({
                "ClusterId": "j-2AKJHE8T6QQQQ",
                "InstanceGroups": [
                    { "InstanceGroupId": "ig-2KD7RM9QX4TWB", "InstanceCount": 1 },
                    { "InstanceGroupId": &group_id, "InstanceCount": 2 },
                ],
            }),
            group_id.clone(),
            "instanceGroups.2.member.instanceGroupId",
        ),
        (
            "the bid price of a group an instance-group addition names",
            "AddInstanceGroups",
            json!({
                "JobFlowId": "j-2AKJHE8T6QQQQ",
                "InstanceGroups": [{
                    "InstanceRole": "TASK",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                    "Market": "SPOT",
                    "BidPrice": &bid_price,
                }],
            }),
            bid_price.clone(),
            "instanceGroups.1.member.bidPrice",
        ),
        (
            "the name of a group it adds",
            "AddInstanceGroups",
            json!({
                "JobFlowId": "j-2AKJHE8T6QQQQ",
                "InstanceGroups": [{
                    "InstanceRole": "TASK",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                    "Name": &group_name,
                }],
            }),
            group_name.clone(),
            "instanceGroups.1.member.name",
        ),
    ];

    for (case, operation, body, refused, position) in rows {
        let (status, payload) = emr.call(operation, body).await;
        assert_refused(case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            one_pattern_error(&refused, position),
            "case {case:?}: expected the counted envelope naming the nested position, got \
             {payload}"
        );
    }
}
