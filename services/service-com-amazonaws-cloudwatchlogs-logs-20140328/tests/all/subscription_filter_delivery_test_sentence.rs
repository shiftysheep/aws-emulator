// SPDX-License-Identifier: CC0-1.0

//! WHICH SENTENCE `PutSubscriptionFilter` refuses a configuration with when the TEST RECORD it
//! writes to the stream its `destinationArn` names cannot be put under the delivery role the
//! configuration carries — end to end on the router this target already assembles for the fan-out
//! ([`crate::subscription_fan_out::Emulator::with_iam`]: CloudWatch Logs beside Kinesis, IAM and
//! CloudWatch on one engine), so the policy set read is the one IAM holds and the stream, with the
//! policy it carries itself, the one Kinesis holds.
//!
//! RULE: the put validates the wiring it configures by writing one test record to the destination
//! under the role the configuration names, and refuses the put with `InvalidParameterException` at
//! HTTP 400 — storing no filter — where nothing in force allows that write. WHICH SENTENCE that
//! refusal carries is whether that write was ATTEMPTED and judged. Where it was, the refusal
//! passes the AUTHORIZATION ANSWER of the service that owns the destination through, built from the
//! delivery role's assumed-role session, that service's own write action and the destination the
//! request named, closed by the document that withheld the write: the statement that denied it
//! where one did — on the role or on the destination — and otherwise IAM's default deny over the
//! role's identity-based policies, which names the action nothing granted. HOW the role's policy set
//! is spelled does not change that answer: a role carrying no identity-based policy of any kind,
//! neither embedded in it nor attached to it, holds none allowing the write, which is the plainest
//! case of that same default deny.
//!
//! This service's own fixed text — the stream state to check, whose single variable part is the KIND
//! of stream the destination names, and which therefore carries no role, no resource and no account
//! of the request or of state — is what a refusal NO WRITE WAS ATTEMPTED FOR carries instead: a
//! destination whose stream the owning service reports in a status other than the one it takes
//! records in, and a role this service cannot assume at all. Those are the refusals a look again
//! resolves, and the third test below is that half of the rule.
//!
//! The rows differ along what the rule generalises over: what the role's policy set holds (nothing
//! at all, one inline document covering another action of the destination's service, one covering
//! another service entirely, two such documents, a managed policy attached rather than embedded, an
//! explicit deny of the write, an allow of it) and what the destination stream's OWN policy states
//! about the write (nothing, an allow, a deny) — which grants it where the role's permissions state
//! nothing, and which judges it where it denies it.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::statement;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::error_code;
use crate::subscription_fan_out::{stream_arn, Emulator, LOGS_TARGET_PREFIX};

/// The refusal `PutSubscriptionFilter` models for a parameter specified incorrectly, which is what
/// it refuses a configuration whose test message could not be delivered with.
///
/// `pub(crate)` from here down for the wordings this rule's refusals are built from: the suite
/// about the probe an UPDATE of a stored filter makes
/// (`crate::subscription_filter_probe_on_an_update`) reads the same answers, so this target holds
/// one spelling of them and the two suites cannot drift apart.
pub(crate) const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The action a write to a data stream is authorized under. Source: `PutDestination$roleArn` —
/// "the Amazon Kinesis PutRecord operation on the destination stream" — which is the call
/// `PutSubscriptionFilter$roleArn` grants "permissions to deliver ingested log events to the
/// destination stream".
pub(crate) const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// The kind of stream a Kinesis `destinationArn` names: the one variable part of the fixed
/// sentence.
const KIND: &str = "Kinesis";

/// The name of the session a delivery is made under — the last segment of the assumed-role ARN an
/// authorization refusal of the write names as the principal.
const SESSION: &str = "CloudWatchLogsSubscriptionDelivery";

/// The principal a delivery role trusts, as a client writing one for this service spells it.
pub(crate) const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";

/// The filter name every put here configures.
const FILTER: &str = "delivery-test-filter";

/// An action on the destination's own service that says nothing about the write: a read of the
/// stream rather than a put onto it.
const UNRELATED_ACTION: &str = "kinesis:DescribeStream";

/// A grant on another service entirely, which likewise says nothing about the write.
const OTHER_SERVICE_ACTION: &str = "logs:PutLogEvents";

/// AWS's whole message for a test delivery NO WRITE WAS EVER ATTEMPTED FOR: fixed text for the
/// class, naming nothing of the request and nothing of state. It is what a destination whose stream
/// the owning service reports unready earns, and what a role this service cannot assume at all
/// earns — a configuration whose test record no destination service ever saw.
pub(crate) const FIXED_SENTENCE: &str = "Could not deliver test message to specified Kinesis \
                                         stream. Check if the given Kinesis stream is in ACTIVE \
                                         state.";

/// The reason clause closing the authorization answer for a write a statement said no to.
pub(crate) const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// That clause for a write the DESTINATION's own policy said no to.
const RESOURCE_DENY: &str = "with an explicit deny in a resource-based policy";

/// The reason clause closing it for a write no readable identity-based document allows — IAM's
/// default deny, which names the action nothing granted.
pub(crate) fn no_identity_policy_allows() -> String {
    format!("because no identity-based policy allows the {DELIVERY_ACTION} action")
}

/// The whole message for a test delivery the destination's own service DID judge: this service's
/// undeliverable sentence for the kind of stream, then that service's authorization answer — the
/// session the write was made as, the action it authorizes the write under, the destination the
/// request named, and which document withheld it.
pub(crate) fn authorization_message(role: &str, stream: &str, reason: &str) -> String {
    format!(
        "Could not deliver test message to specified {KIND} stream. User: arn:aws:sts::{}:\
         assumed-role/{role}/{SESSION} is not authorized to perform: {DELIVERY_ACTION} on \
         resource: {} {reason}",
        engine::emulator_account_id(),
        stream_arn(stream),
    )
}

/// The ARN of the delivery role `role` of this account. An IAM ARN carries no Region.
pub(crate) fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", engine::emulator_account_id())
}

/// The ARN of the managed policy `policy` of this account, as IAM publishes one under the default
/// path: `arn:aws:iam::<account>:policy/<name>`.
fn policy_arn(policy: &str) -> String {
    format!(
        "arn:aws:iam::{}:policy/{policy}",
        engine::emulator_account_id()
    )
}

/// The policy a STREAM carries itself, stating `effect` for the delivery role's write on that
/// stream — the document `kinesis:PutResourcePolicy` "attaches [as] a resource-based policy to [a]
/// data stream".
fn stream_policy(effect: &str, role: &str, stream: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": {"AWS": role_arn(role)},
            "Action": DELIVERY_ACTION,
            "Resource": stream_arn(stream),
        }],
    })
    .to_string()
}

/// One identity-based grant a row's role holds: the effect and the fully qualified action.
type Grant = (&'static str, &'static str);

/// The resource a grant is written for: the row's own destination stream where the action is one
/// the destination's service authorizes, and every resource for a grant on another service, whose
/// resources this stream is not one of.
fn grant_document(grant: Grant, stream: &str) -> String {
    let (effect, action) = grant;
    if action.starts_with("kinesis:") {
        statement(effect, action, &stream_arn(stream))
    } else {
        statement(effect, action, "*")
    }
}

/// What the put is answered.
enum Expected {
    /// Served, and the filter reads back.
    Served,
    /// Refused with the authorization answer the destination's service produced, closing with the
    /// default deny's reason clause: the role's identity-based policies cover the write nowhere,
    /// which is what an EMPTY policy set does too.
    NoGrant,
    /// Refused with that answer closing with the explicit deny's clause instead: a statement in
    /// force said no to the write.
    ExplicitDeny,
    /// Refused with that answer closing with the resource-based deny's clause: the destination's
    /// own policy said no to the write.
    ResourceDeny,
}

/// One row: what IAM holds for the row's delivery role, what the row's destination stream carries
/// itself, and what the put is then answered.
struct Row {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    /// The grants IAM embeds in the role as inline documents, one document each.
    inline: &'static [Grant],
    /// The grant of a managed policy ATTACHED to the role, where the row attaches one.
    attached: Option<Grant>,
    /// The effect the destination stream's OWN policy states for the write, where the row gives
    /// that stream a policy at all.
    stream_states: Option<&'static str>,
    expected: Expected,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        // The recorded case: a role provisioned with no identity-based policy at all, so none of
        // its policies allows the write and the default deny is what withheld it.
        Row {
            case: "a delivery role whose policy set is empty",
            inline: &[],
            attached: None,
            stream_states: None,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a delivery role holding one inline document, for another action on the stream",
            inline: &[("Allow", UNRELATED_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a delivery role holding one inline document, for another service entirely",
            inline: &[("Allow", OTHER_SERVICE_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a delivery role holding two inline documents, neither covering the write",
            inline: &[("Allow", UNRELATED_ACTION), ("Allow", OTHER_SERVICE_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a delivery role whose only document is a managed policy for another action",
            inline: &[],
            attached: Some(("Allow", UNRELATED_ACTION)),
            stream_states: None,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a delivery role whose inline document denies the write outright",
            inline: &[("Deny", DELIVERY_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::ExplicitDeny,
        },
        Row {
            case: "an empty policy set, the destination stream's own policy denying the write",
            inline: &[],
            attached: None,
            stream_states: Some("Deny"),
            expected: Expected::ResourceDeny,
        },
        Row {
            case: "a delivery role whose inline document allows the write on the destination",
            inline: &[("Allow", DELIVERY_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Served,
        },
        Row {
            case: "an empty policy set, the destination stream's own policy allowing the write",
            inline: &[],
            attached: None,
            stream_states: Some("Allow"),
            expected: Expected::Served,
        },
        Row {
            case: "an inline document for another action, the stream's policy allowing the write",
            inline: &[("Allow", UNRELATED_ACTION)],
            attached: None,
            stream_states: Some("Allow"),
            expected: Expected::Served,
        },
    ]
}

/// The whole message the row expects, and `None` where the put is served. The default deny's
/// reason clause is built here rather than stated in the table, because it names the action the
/// destination's service authorizes the write under.
fn expected_message(row: &Row, role: &str, stream: &str) -> Option<String> {
    match row.expected {
        Expected::Served => None,
        Expected::NoGrant => Some(authorization_message(
            role,
            stream,
            &no_identity_policy_allows(),
        )),
        Expected::ExplicitDeny => Some(authorization_message(role, stream, EXPLICIT_DENY)),
        Expected::ResourceDeny => Some(authorization_message(role, stream, RESOURCE_DENY)),
    }
}

/// RULE: a test delivery the destination's service judged and refused is answered with that
/// service's authorization answer — the session the write was made as, the action it authorizes the
/// write under, the destination resource and the document that withheld it, IAM's default deny over
/// the role's identity-based policies included, whether it holds none of them or ones that cover
/// the write nowhere; a write something in force allows is served and stored.
#[tokio::test]
async fn an_undeliverable_test_record_earns_the_answer_that_judged_it() {
    let aws = Emulator::with_iam();
    let table = rows();

    // Every stream is created up front, so the status each one is owed is owed to all of them at
    // once rather than one span after another; each is then waited for where it is used.
    for (index, row) in table.iter().enumerate() {
        aws.create_stream(row.case, &stream_name(index)).await;
    }

    for (index, row) in table.iter().enumerate() {
        let case = row.case;
        let stream = stream_name(index);
        let role = role_name(index);
        let group = group_name(index);
        aws.await_active_stream(case, &stream).await;

        // The role: trusted by this service, so it can be taken on at all, carrying exactly the
        // documents the row names and nothing else.
        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        for (nth, grant) in row.inline.iter().enumerate() {
            aws.iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", format!("inline-{nth}")),
                    ("PolicyDocument", grant_document(*grant, &stream)),
                ],
            )
            .await;
        }
        if let Some(grant) = row.attached {
            let policy = format!("managed-{index}");
            aws.iam(
                case,
                "CreatePolicy",
                &[
                    ("PolicyName", policy.clone()),
                    ("PolicyDocument", grant_document(grant, &stream)),
                ],
            )
            .await;
            aws.iam(
                case,
                "AttachRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyArn", policy_arn(&policy)),
                ],
            )
            .await;
        }
        if let Some(effect) = row.stream_states {
            aws.kinesis(
                case,
                "PutResourcePolicy",
                &json!({
                    "ResourceARN": stream_arn(&stream),
                    "Policy": stream_policy(effect, &role, &stream),
                }),
            )
            .await;
        }

        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;
        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": FILTER,
                    "filterPattern": "",
                    "destinationArn": stream_arn(&stream),
                    "roleArn": role_arn(&role),
                }),
            )
            .await;

        let Some(expected) = expected_message(row, &role, &stream) else {
            assert_eq!(
                status, 200,
                "case {case:?}: a write the documents in force allow is served, got {status} \
                 {answered}"
            );
            let reported = reported_filters(&aws, case, &group).await;
            assert_eq!(
                reported
                    .first()
                    .and_then(|filter| filter["filterName"].as_str()),
                Some(FILTER),
                "case {case:?}: the served put stores the filter, got {reported:?}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: a write nothing in force allows is refused, got {status} {answered}"
        );
        assert_eq!(
            (
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default()
            ),
            (INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {answered}"
        );
        // The refusal of a write a destination service JUDGED is an AUTHORIZATION answer: it names
        // the session the write was made as, the action a grant has to cover and the destination
        // resource, which is what a client acts on. The fixed text belongs to the refusals no write
        // was attempted for, so a judged write is never answered with it.
        let answered_message = answered["message"].as_str().unwrap_or_default();
        let destination = stream_arn(&stream);
        let named = [
            role.as_str(),
            engine::emulator_account_id(),
            DELIVERY_ACTION,
            destination.as_str(),
            "is not authorized to perform",
        ];
        assert_ne!(
            answered_message, FIXED_SENTENCE,
            "case {case:?}: a write a destination service judged is not answered with the fixed \
             text"
        );
        for value in named {
            assert!(
                answered_message.contains(value),
                "case {case:?}: the refusal names {value:?}, got {answered_message:?}"
            );
        }
        let reported = reported_filters(&aws, case, &group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused put stores no filter, got {reported:?}"
        );
    }
}

/// The name of the destination stream the row at `index` delivers to.
fn stream_name(index: usize) -> String {
    format!("delivery-sink-{index}")
}

/// The name of that row's delivery role.
fn role_name(index: usize) -> String {
    format!("CWLtoKinesis-{index}")
}

/// The name of the log group that row's filter is configured on.
fn group_name(index: usize) -> String {
    format!("/aws/emulator/delivery-test-{index}")
}

/// The three states ONE delivery role is taken through below, against one unchanged configuration:
/// what IAM holds for it, and what the identical put is then answered.
const TRANSITION_STREAM: &str = "delivery-sink-transition";
const TRANSITION_ROLE: &str = "CWLtoKinesis-transition";
const TRANSITION_GROUP: &str = "/aws/emulator/delivery-test-transition";

/// RULE: the answer a refused configuration carries is the one the destination's service gave the
/// write, and the spelling of the role's policy set does not move it — so one role, one stream and
/// one put answer the same default-deny authorization answer while the role holds no identity-based
/// policy at all and while the one it holds covers the write nowhere, and the configuration is
/// stored once a policy of its covers the write. The stream is the same ready stream throughout, so
/// no answer here can be explained by its state.
#[tokio::test]
async fn one_role_s_permissions_decide_whether_the_same_put_is_refused_at_all() {
    let aws = Emulator::with_iam();
    let case = "one configuration across three states of its delivery role";
    aws.create_stream(case, TRANSITION_STREAM).await;
    aws.await_active_stream(case, TRANSITION_STREAM).await;
    aws.iam(
        case,
        "CreateRole",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(
                    "Allow",
                    "sts:AssumeRole",
                    &format!("\"{SERVICE_PRINCIPAL}\""),
                    "",
                ),
            ),
        ],
    )
    .await;
    aws.logs(
        case,
        "CreateLogGroup",
        &json!({"logGroupName": TRANSITION_GROUP}),
    )
    .await;
    let put = json!({
        "logGroupName": TRANSITION_GROUP,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(TRANSITION_STREAM),
        "roleArn": role_arn(TRANSITION_ROLE),
    });

    // The answer the destination's own service gives this write while the role's identity-based
    // policies cover it nowhere: IAM's default deny, naming the action nothing granted.
    let withheld = authorization_message(
        TRANSITION_ROLE,
        TRANSITION_STREAM,
        &no_identity_policy_allows(),
    );

    // One: the role holds no identity-based policy at all, so none of its policies allows the
    // write.
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, withheld.as_str()),
        "case {case:?}: a role holding no policy earns the default-deny answer, got {status} \
         {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: the refused put stores no filter, got {reported:?}"
    );

    // Two: the role now states permissions — for another action of the destination's own service —
    // which cover the write no more than the empty set did, so the same put earns the same answer.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            ("PolicyName", "reads-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", UNRELATED_ACTION, &stream_arn(TRANSITION_STREAM)),
            ),
        ],
    )
    .await;
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, withheld.as_str()),
        "case {case:?}: a document that grants the write nothing earns that same answer, got \
         {status} {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: the second refused put stores no filter either, got {reported:?}"
    );

    // Three: those permissions cover the write, so the identical put is served and the filter reads
    // back — which is what makes the two readings above readings that CAN move.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            ("PolicyName", "writes-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(TRANSITION_STREAM)),
            ),
        ],
    )
    .await;
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the granted put is served, got {status} {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert_eq!(
        reported
            .first()
            .and_then(|filter| filter["filterName"].as_str()),
        Some(FILTER),
        "case {case:?}: the served put stores the filter, got {reported:?}"
    );
}

/// The status Kinesis reports for a stream still being created, which is the one state of a
/// destination stream this service's own fixed sentence is about. Source: Kinesis
/// `StreamDescriptionSummary$StreamStatus` — a record is put on a stream in `ACTIVE`, "the stream
/// exists and is ready for read and write operations".
const STREAM_CREATING: &str = "CREATING";

/// What the row's destination stream reports when its put arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    /// Created, with the transition its create armed held open, so the stream reports `CREATING`
    /// and no record can be put on it.
    BeingCreated,
    /// Waited for until it reports the status it takes records in.
    Ready,
}

/// What the row's delivery role may do on that stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allowed {
    /// No identity-based policy at all, so none of the role's policies allows the write.
    Nothing,
    /// An inline document allowing the record write on the row's own stream.
    TheWrite,
}

/// One row of the second dimension of the rule: the state of the destination stream, what the role
/// may do, and the answer the put owes.
struct StreamRow {
    case: &'static str,
    /// The row's own suffix: its stream, role and log group are named from it, so no row's answer
    /// can be explained by another's state.
    name: &'static str,
    stream: Stream,
    grant: Allowed,
}

impl StreamRow {
    /// The whole message this row's put must answer, and `None` where it must be served.
    fn expected(&self, role: &str, stream: &str) -> Option<String> {
        match (self.stream, self.grant) {
            // No record was put on the stream at all, whatever the role may do: the refusal is this
            // service's own fixed text, which sends a client to the stream's state.
            (Stream::BeingCreated, _) => Some(FIXED_SENTENCE.to_string()),
            // The record WAS put, and the stream's own service refused the write under a role whose
            // policies allow it nowhere: the refusal carries that authorization answer.
            (Stream::Ready, Allowed::Nothing) => Some(authorization_message(
                role,
                stream,
                &no_identity_policy_allows(),
            )),
            (Stream::Ready, Allowed::TheWrite) => None,
        }
    }
}

/// The table: the two states the destination can be in crossed with the two things the role can be
/// allowed, so which answer a refusal carries is read off both dimensions rather than one.
fn stream_rows() -> Vec<StreamRow> {
    vec![
        StreamRow {
            case: "a stream still being created, under a role allowed nothing",
            name: "creating-ungranted",
            stream: Stream::BeingCreated,
            grant: Allowed::Nothing,
        },
        StreamRow {
            case: "a stream still being created, under a role allowed the write",
            name: "creating-granted",
            stream: Stream::BeingCreated,
            grant: Allowed::TheWrite,
        },
        StreamRow {
            case: "a ready stream, under a role allowed nothing",
            name: "ready-ungranted",
            stream: Stream::Ready,
            grant: Allowed::Nothing,
        },
        StreamRow {
            case: "a ready stream, under a role allowed the write",
            name: "ready-granted",
            stream: Stream::Ready,
            grant: Allowed::TheWrite,
        },
    ]
}

/// RULE: this service's own fixed sentence is the answer for a destination NO TEST RECORD WAS PUT
/// ON — a stream its owning service reports in a status other than the one it takes records in —
/// and for nothing else; a stream that CAN take the record answers with the destination service's
/// own authorization answer where that service refused the write, whether the role holds no
/// identity-based policy at all or ones that cover the write nowhere. So the stream's state and the
/// role's permissions each decide one half of the answer, and neither is reported for the other.
#[tokio::test]
async fn the_stream_state_sentence_answers_a_destination_that_took_no_record() {
    let aws = Emulator::with_iam();
    let table = stream_rows();

    for row in &table {
        let case = row.case;
        let stream = format!("delivery-state-{}", row.name);
        let role = format!("CWLtoKinesis-state-{}", row.name);
        let group = format!("/aws/emulator/delivery-state-{}", row.name);

        aws.create_stream(case, &stream).await;
        match row.stream {
            // The transition the create armed is pushed out of reach, so the put below lands on a
            // stream still being created whatever the host's speed — no case here waits for time to
            // pass.
            Stream::BeingCreated => {
                aws.hold_stream_creating(case, &stream);
                let summary = aws
                    .kinesis(case, "DescribeStreamSummary", &json!({"StreamName": &stream}))
                    .await;
                assert_eq!(
                    summary["StreamDescriptionSummary"]["StreamStatus"].as_str(),
                    Some(STREAM_CREATING),
                    "case {case:?}: this row is about a stream still being created, got {summary}"
                );
            }
            Stream::Ready => aws.await_active_stream(case, &stream).await,
        }

        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        if row.grant == Allowed::TheWrite {
            aws.iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", "delivery".to_string()),
                    (
                        "PolicyDocument",
                        statement("Allow", DELIVERY_ACTION, &stream_arn(&stream)),
                    ),
                ],
            )
            .await;
        }
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": FILTER,
                    "filterPattern": "",
                    "destinationArn": stream_arn(&stream),
                    "roleArn": role_arn(&role),
                }),
            )
            .await;

        let Some(expected) = row.expected(&role, &stream) else {
            assert_eq!(
                status, 200,
                "case {case:?}: a record the stream takes under a role allowed the write is \
                 served, got {status} {answered}"
            );
            let reported = reported_filters(&aws, case, &group).await;
            assert_eq!(
                reported
                    .first()
                    .and_then(|filter| filter["filterName"].as_str()),
                Some(FILTER),
                "case {case:?}: the served put stores the filter, got {reported:?}"
            );
            continue;
        };
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default()
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {status} {answered}"
        );
        let reported = reported_filters(&aws, case, &group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused put stores no filter, got {reported:?}"
        );
    }
}

/// The filters the service reports for `group`.
async fn reported_filters(aws: &Emulator, case: &str, group: &str) -> Vec<Value> {
    let page = aws
        .logs(
            case,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": group}),
        )
        .await;
    page["subscriptionFilters"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeSubscriptionFilters reports a list, got {page}")
        })
}
