// SPDX-License-Identifier: CC0-1.0

//! A UNIVERSAL target whose `Target$Input` could not be the request the operation it
//! names is invoked with, driven over the real `restJson1` front door on BOTH operations
//! that write a schedule.
//!
//! RULE: a universal target's `Target$Input` IS the AWS SDK request document the named
//! operation is invoked with, so a write stating a payload that does not carry every
//! member that operation's input REQUIRES is refused where the schedule is written — 400
//! `ValidationException`, `Invalid RequestJson provided. Reason Request payload is missing
//! the following field(s): ` followed by the members the payload does not carry and a
//! period — and nothing is stored for it, so `GetSchedule` answers `Schedule <name> does
//! not exist.` A request document carries the WHOLE request, so a member the invoked
//! operation sends in the URI path or in the query string is owed by that payload exactly
//! as a member of its body is, and a payload carrying all of them is accepted and
//! round-trips.
//!
//! WHICH members an operation's input requires is the invoked service's own fact, read
//! from the tree's single statement of the APIs a universal target may name
//! (`service_common::universal_target_apis`), so the rows below differ along that
//! service, along the BINDING the invoked operation gives the missing member (a path
//! label, a query parameter, a member of the body), along how many members are owed and
//! how many of them the payload carries, and along the SPELLING the payload writes a
//! member in — a request document keys a member by the request document's OWN name for
//! it, so a payload written in the invoked model's spelling carries none of the members
//! it meant to state. The last rows are the payloads the service SERVES, which is what
//! makes the rest falsifiable.
//!
//! The rule is about the REQUEST the target names and not about where the schedule is
//! filed, so the last test drives the same table in a group a client created, where a
//! refused write stores nothing either and leaves the name it asked for free.

use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{call, error_code, error_message, scheduler_router};

/// The expression every schedule below fires on; no occurrence is waited for here, so
/// the suite asserts only what the write answered and what it stored.
const EXPRESSION: &str = "rate(1 hour)";

/// The expression an attempted update states, so an update that was applied anyway is
/// visible on the stored schedule.
const UPDATED_EXPRESSION: &str = "rate(2 hours)";

/// The configuration a tag call addresses, and the queue a send names: the resources the
/// payloads below are requests about.
const CONFIGURATION: &str = "arn:aws:mq:eu-west-2:000000000000:configuration:c-1";

/// A schedule group a client creates, so the rule is driven somewhere other than the group
/// a write naming none lands in.
const CREATED_GROUP: &str = "missing-fields-tenant";

/// The universal target naming `service`'s `operation`.
fn universal_target(service: &str, operation: &str) -> String {
    format!("arn:aws:scheduler:::aws-sdk:{service}:{operation}")
}

/// A write body whose target names `arn`, hands it `input` as the request the call is
/// made with, and fires on `expression`.
fn body(arn: &str, input: &str, expression: &str) -> serde_json::Value {
    serde_json::json!({
        "ScheduleExpression": expression,
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": {
            "Arn": arn,
            "RoleArn": "arn:aws:iam::000000000000:role/r",
            "Input": input
        }
    })
}

/// The whole refusal a payload missing `members` earns: fixed text up to and including
/// the list, then the members the payload does not carry, then a period.
fn missing_fields(members: &[&str]) -> String {
    format!(
        "Invalid RequestJson provided. Reason Request payload is missing the following \
         field(s): {}.",
        members.join(", ")
    )
}

/// One row: the call the target names, the payload the write states, and the members the
/// refusal reports — empty where the write is served.
struct Row {
    case: &'static str,
    service: &'static str,
    operation: &'static str,
    input: &'static str,
    missing: &'static [&'static str],
}

/// The table. Source for every required-member list: the operation's input in that
/// service's own model, read through `smithy_query(query="shape")` —
/// `services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json`,
/// `services/service-com-amazonaws-sqs-amazonsqs/smithy-model/
/// com-amazonaws-sqs-amazonsqs.json`,
/// `services/service-com-amazonaws-securityagent-securityagent/smithy-model/
/// com-amazonaws-securityagent-securityagent.json` and
/// `services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/
/// com-amazonaws-dynamodb-dynamodb-20120810.json`.
const ROWS: &[Row] = &[
    Row {
        // `CreateTags` is `POST /v1/tags/{ResourceArn}`: the member that addresses the
        // resource is the one the payload leaves out.
        case: "a tag write carrying the body member and not the path label",
        service: "mq",
        operation: "createTags",
        input: r#"{"Tags":{"owner":"platform"}}"#,
        missing: &["ResourceArn"],
    },
    Row {
        case: "a tag write carrying neither member",
        service: "mq",
        operation: "createTags",
        input: "{}",
        missing: &["ResourceArn"],
    },
    Row {
        // `DeleteTags` binds `TagKeys` to the query string, which is part of the request
        // document the payload writes just as the path label is.
        case: "a tag removal carrying the path label and not the query parameter",
        service: "mq",
        operation: "deleteTags",
        input: r#"{"ResourceArn":"arn:aws:mq:eu-west-2:000000000000:configuration:c-1"}"#,
        missing: &["TagKeys"],
    },
    Row {
        case: "a tag removal carrying neither of the two it owes",
        service: "mq",
        operation: "deleteTags",
        input: r#"{"Tags":{"owner":"platform"}}"#,
        missing: &["ResourceArn", "TagKeys"],
    },
    Row {
        case: "a user create carrying one of its two path labels and not the body member",
        service: "mq",
        operation: "createUser",
        input: r#"{"BrokerId":"b-1"}"#,
        missing: &["Password", "Username"],
    },
    Row {
        case: "a broker create carrying one of the five members it owes",
        service: "mq",
        operation: "createBroker",
        input: r#"{"EngineType":"ACTIVEMQ"}"#,
        missing: &[
            "BrokerName",
            "DeploymentMode",
            "HostInstanceType",
            "PubliclyAccessible",
        ],
    },
    Row {
        case: "a configuration update carrying the body member and not the path label",
        service: "mq",
        operation: "updateConfiguration",
        input: r#"{"Data":"PGJyb2tlci8+"}"#,
        missing: &["ConfigurationId"],
    },
    Row {
        // Another service, whose own missing member is a member of the request body.
        case: "a queue send carrying one of the two members it owes",
        service: "sqs",
        operation: "sendMessage",
        input: r#"{"QueueUrl":"http://127.0.0.1/000000000000/orders"}"#,
        missing: &["MessageBody"],
    },
    Row {
        // A third service, whose protocol gives its members no URI binding at all: every
        // member of this request forms its body, and the two it requires are reported in the
        // order the single statement of those members holds them, which is alphabetical.
        case: "an item write carrying neither of the two members it owes",
        service: "dynamodb",
        operation: "putItem",
        input: r#"{"ReturnValues":"NONE"}"#,
        missing: &["Item", "TableName"],
    },
    Row {
        case: "an item write carrying one of the two members it owes",
        service: "dynamodb",
        operation: "putItem",
        input: r#"{"TableName":"orders"}"#,
        missing: &["Item"],
    },
    Row {
        case: "an agent-space membership carrying one of the four members it owes",
        service: "securityagent",
        operation: "createMembership",
        input: r#"{"AgentSpaceId":"as-1"}"#,
        missing: &["ApplicationId", "MemberType", "MembershipId"],
    },
    Row {
        // The invoked model spells its own members with a lower-cased first character
        // (`agentSpaceId`), which is NOT how a request document keys them: a payload
        // written that way states none of the members the request requires.
        case: "an agent-space update keyed as the invoked model spells its members",
        service: "securityagent",
        operation: "updateAgentSpace",
        input: r#"{"agentSpaceId":"as-1","name":"space"}"#,
        missing: &["AgentSpaceId"],
    },
    Row {
        // The same payload keyed as a tag write's is, in the invoked model's own
        // spelling: the one member that request requires is missing from it too.
        case: "a tag write keyed as the invoked model spells its members",
        service: "mq",
        operation: "createTags",
        input: r#"{"resourceArn":"arn:aws:mq:eu-west-2:000000000000:configuration:c-1","tags":{"owner":"platform"}}"#,
        missing: &["ResourceArn"],
    },
    // The payloads the service SERVES.
    Row {
        case: "a tag write carrying the path label beside the body member",
        service: "mq",
        operation: "createTags",
        input: r#"{"ResourceArn":"arn:aws:mq:eu-west-2:000000000000:configuration:c-1","Tags":{"owner":"platform"}}"#,
        missing: &[],
    },
    Row {
        // The request document's own spelling of the same two members, which is what the
        // invoked call is built from.
        case: "an agent-space update keyed as the request document names its members",
        service: "securityagent",
        operation: "updateAgentSpace",
        input: r#"{"AgentSpaceId":"as-1","Name":"space"}"#,
        missing: &[],
    },
    Row {
        case: "a tag removal carrying the path label and the query parameter",
        service: "mq",
        operation: "deleteTags",
        input: r#"{"ResourceArn":"arn:aws:mq:eu-west-2:000000000000:configuration:c-1","TagKeys":["owner"]}"#,
        missing: &[],
    },
    Row {
        case: "a queue send carrying both members it owes",
        service: "sqs",
        operation: "sendMessage",
        input: r#"{"QueueUrl":"http://127.0.0.1/000000000000/orders","MessageBody":"m"}"#,
        missing: &[],
    },
    Row {
        case: "an item write carrying both members it owes",
        service: "dynamodb",
        operation: "putItem",
        input: r#"{"TableName":"orders","Item":{"id":{"S":"o-1"}}}"#,
        missing: &[],
    },
    Row {
        // An operation whose required members this tree holds no list for: nothing is
        // claimed about its payload, so the write is served.
        case: "an operation nothing is claimed about",
        service: "securityagent",
        operation: "updateIntegration",
        input: "{}",
        missing: &[],
    },
];

/// The payload a tag write of `CONFIGURATION` is really made from: the one request document
/// this suite's served writes hand their target, stated once.
fn tag_write_payload() -> String {
    format!(r#"{{"ResourceArn":"{CONFIGURATION}","Tags":{{"owner":"platform"}}}}"#)
}

/// The schedule every row's UPDATE is attempted against: a universal target the service
/// serves, carrying the request its own call is made from.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let input = tag_write_payload();
    let (status, answer) = call(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(body(
            &universal_target("mq", "createTags"),
            &input,
            EXPRESSION,
        )),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSchedule {name} must succeed, got {status} {answer}"
    );
    input
}

/// The member `member` of the stored schedule's target, or an empty string.
fn target_member(read: &serde_json::Value, member: &str) -> String {
    read.get("Target")
        .and_then(|target| target.get(member))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every row, on `CreateSchedule`: a payload the invoked request could not be made from
/// is refused naming the members it is missing, and nothing is stored for it.
#[tokio::test]
async fn a_universal_target_whose_input_omits_a_required_member_is_refused_on_create() {
    let router = scheduler_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("missing-{index}");
        let arn = universal_target(row.service, row.operation);
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/schedules/{name}"),
            Some(body(&arn, row.input, EXPRESSION)),
        )
        .await;
        let (read_status, read) = call(&router, "GET", &format!("/schedules/{name}"), None).await;

        if row.missing.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule must accept {arn} with {:?}, got {status} \
                 {answer}",
                row.input
            );
            assert_eq!(
                (
                    read_status,
                    target_member(&read, "Arn"),
                    target_member(&read, "Input")
                ),
                (200, arn.clone(), row.input.to_string()),
                "case {case:?}: the accepted target must round-trip, got {read_status} {read}"
            );
            continue;
        }

        let expected = missing_fields(row.missing);
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case:?}: CreateSchedule must refuse {:?} 400 ValidationException, got \
             {status} {answer}",
            row.input
        );
        assert_eq!(
            error_message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&answer)
        );
        assert_eq!(
            (
                read_status,
                error_code(&read).as_str(),
                error_message(&read).as_str()
            ),
            (
                404,
                "ResourceNotFoundException",
                format!("Schedule {name} does not exist.").as_str()
            ),
            "case {case:?}: a refused create persists nothing, got {read_status} {read}"
        );
    }
}

/// Every row, on `UpdateSchedule`: the same payload earns the same sentence, and a
/// refused update leaves the stored schedule's own target and expression alone.
#[tokio::test]
async fn a_universal_target_whose_input_omits_a_required_member_is_refused_on_update() {
    let router = scheduler_router();
    let held = "held.missing_fields";
    let seeded_input = seeded(&router, held).await;

    for row in ROWS {
        let case = row.case;
        let arn = universal_target(row.service, row.operation);
        let (status, answer) = call(
            &router,
            "PUT",
            &format!("/schedules/{held}"),
            Some(body(&arn, row.input, UPDATED_EXPRESSION)),
        )
        .await;
        let (_, read) = call(&router, "GET", &format!("/schedules/{held}"), None).await;

        if row.missing.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSchedule must accept {arn} with {:?}, got {status} \
                 {answer}",
                row.input
            );
            assert_eq!(
                (
                    target_member(&read, "Arn"),
                    target_member(&read, "Input")
                ),
                (arn, row.input.to_string()),
                "case {case:?}: an accepted update must be applied, got {read}"
            );
            // Put the held schedule back the way the refused rows read it.
            let (status, answer) = call(
                &router,
                "PUT",
                &format!("/schedules/{held}"),
                Some(body(
                    &universal_target("mq", "createTags"),
                    &seeded_input,
                    EXPRESSION,
                )),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: restoring the held schedule, got {status} {answer}"
            );
            continue;
        }

        let expected = missing_fields(row.missing);
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case:?}: UpdateSchedule must refuse {:?} 400 ValidationException, got \
             {status} {answer}",
            row.input
        );
        assert_eq!(
            error_message(&answer),
            expected,
            "case {case:?}: expected the same sentence from the update, got {:?}",
            error_message(&answer)
        );
        assert_eq!(
            (
                target_member(&read, "Arn"),
                target_member(&read, "Input"),
                read["ScheduleExpression"].as_str().unwrap_or_default().to_string()
            ),
            (
                universal_target("mq", "createTags"),
                seeded_input.clone(),
                EXPRESSION.to_string()
            ),
            "case {case:?}: a refused update leaves the stored schedule alone, got {read}"
        );
    }
}

/// The payload is the request the named operation is invoked with, which is no fact of the
/// group the schedule is filed under: every refused row earns the same sentence in a group
/// a client created, stores nothing there, and leaves the name it asked for free — so the
/// corrected write re-sent under that very name is stored and reads back as itself.
#[tokio::test]
async fn the_same_payload_earns_the_same_refusal_in_a_created_schedule_group() {
    let router = scheduler_router();
    let (status, created) = call(
        &router,
        "POST",
        &format!("/schedule-groups/{CREATED_GROUP}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateScheduleGroup {CREATED_GROUP} must succeed, got {status} {created}"
    );
    // The payload the corrected write states: a request the operation it names really
    // could be made from, so what the retry proves is that the name was free.
    let corrected = tag_write_payload();

    for (index, row) in ROWS
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.missing.is_empty())
    {
        let case = row.case;
        let name = format!("grouped-{index}");
        let arn = universal_target(row.service, row.operation);
        let mut write = body(&arn, row.input, EXPRESSION);
        write["GroupName"] = serde_json::json!(CREATED_GROUP);
        let (status, answer) =
            call(&router, "POST", &format!("/schedules/{name}"), Some(write)).await;
        let expected = missing_fields(row.missing);
        assert_eq!(
            (
                status,
                error_code(&answer).as_str(),
                error_message(&answer).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the same refusal in {CREATED_GROUP}, got {status} {answer}"
        );

        let read_uri = format!("/schedules/{name}?groupName={CREATED_GROUP}");
        let (read_status, read) = call(&router, "GET", &read_uri, None).await;
        assert_eq!(
            (
                read_status,
                error_code(&read).as_str(),
                error_message(&read).as_str()
            ),
            (
                404,
                "ResourceNotFoundException",
                format!("Schedule {name} does not exist.").as_str()
            ),
            "case {case:?}: a refused create persists nothing in {CREATED_GROUP}, got \
             {read_status} {read}"
        );

        let mut retry = body(&universal_target("mq", "createTags"), &corrected, EXPRESSION);
        retry["GroupName"] = serde_json::json!(CREATED_GROUP);
        let (status, accepted) =
            call(&router, "POST", &format!("/schedules/{name}"), Some(retry)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the corrected write under the same name must be stored, got \
             {status} {accepted}"
        );
        let (read_status, read) = call(&router, "GET", &read_uri, None).await;
        assert_eq!(
            (read_status, target_member(&read, "Input")),
            (200, corrected.clone()),
            "case {case:?}: the corrected schedule must round-trip, got {read_status} {read}"
        );
    }
}
