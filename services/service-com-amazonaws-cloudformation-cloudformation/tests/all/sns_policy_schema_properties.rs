// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with the members of Amazon SNS's TOPIC and POLICY resource types
//! that no handler of the type takes — the ones its schema marks READ-ONLY, and the ones its
//! schema states no property for at all — end to end over the awsQuery wire and read back in
//! Amazon SNS itself.
//!
//! Two rules, one per test:
//!
//! * **a property a resource type's schema marks read-only is left out of the document the
//!   owning service is asked to apply, so the declaration deploys as though it had not carried
//!   it and the value every reader reports is the one that service (or CloudFormation itself)
//!   assigned** — `AWS::SNS::Topic`'s `TopicArn` and the `Id` of the policy types over a LIST of
//!   resources (`state::template::READ_ONLY_PROPERTIES`);
//! * **a member the type's schema states no property for fails the operation in
//!   CloudFormation's own pre-deployment validation, naming that member, so nothing is
//!   provisioned and the stack settles `ROLLBACK_COMPLETE`**
//!   (`state::property_validation::declared_properties`) — the INLINE policy types state the
//!   document and the one resource they belong to, and nothing else.
//!
//! Why it matters: templates emitted by the CDK or SAM, and templates round-tripped out of a
//! stack read, routinely carry a type's read-only members; a deploy that fails on one refuses a
//! template AWS deploys, and a caller cannot tell a genuine template error from a harmless one.
//! The other way round, a stack reported `CREATE_COMPLETE` for a member real CloudFormation
//! refuses tells a caller an unsupported property took effect.
//!
//! The rows differ along what each rule generalises over: which type the declaration is of,
//! which member it carries, the FORM of the stated value (a well-formed value of the right
//! shape, one that is no such value at all, one that is not even text), several at once, and —
//! as the control — the same stack with none of them.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, settled_stack_status, stack_event_reasons,
    xml_blocks, xml_text, REGION,
};
use crate::stack_lifecycle::{output_value, sns};
use crate::stack_resources::sns_arn;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids every template below declares its three resources under.
const TOPIC: &str = "Topic";
const TOPIC_POLICY: &str = "TopicPolicy";
const INLINE_POLICY: &str = "InlinePolicy";

/// The name the declared topic asks for, which is the name Amazon SNS holds it under and the
/// last segment of the ARN that service mints for it.
const TOPIC_NAME: &str = "policy-schema-properties-topic";

/// The `Sid` both declared documents carry, which is what says a document really reached the
/// topic it was declared on.
const SID: &str = "DeclaredByTheStack";

/// The ARN a declaration SPELLS for the topic: well formed, in the shape Amazon SNS mints one
/// in, and naming a topic nothing ever created. It may reach no call and no reader.
const FORGED_TOPIC_ARN: &str = "arn:aws:sns:us-east-1:111122223333:a-topic-no-one-created";

/// ...and a value that is no topic ARN at all, for the same member.
const MALFORMED_TOPIC_ARN: &str = "not-an-arn";

/// The identifier a declaration SPELLS for the policy resource itself, which CloudFormation
/// assigns.
const FORGED_POLICY_ID: &str = "a-policy-id-the-template-chose";

/// One member a row's declaration states BESIDE the members of its own its type's schema states:
/// the logical id of the resource carrying it, the property's name, and the value.
type Stated<'a> = (&'a str, &'a str, Value);

/// One row of the read-only table: the case, and the members its declaration states.
type ReadOnlyRow<'a> = (&'a str, &'a [Stated<'a>]);

/// One row of the unsupported-member table: the case, the members its declaration states, and the
/// resource and member the validation must name — `None` for a declaration every member of which
/// its type's schema states.
type UnsupportedRow<'a> = (&'a str, &'a [Stated<'a>], Option<(&'a str, &'a str)>);

/// The policy document a declared policy carries: one statement allowing `action` on the topic
/// the declaration is about.
fn document(action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": SID,
            "Effect": "Allow",
            "Principal": {"AWS": "*"},
            "Action": action,
            "Resource": {"Ref": TOPIC},
        }],
    })
}

/// The template every case deploys: a topic, the policy over a LIST of topics that names it,
/// and the INLINE policy that belongs to it — with each `(logical id, property, value)` of
/// `stated` written into that resource's `Properties` beside the members of its own the type
/// states.
fn template(stated: &[Stated<'_>]) -> String {
    let mut resources = json!({
        TOPIC: {"Type": "AWS::SNS::Topic", "Properties": {"TopicName": TOPIC_NAME}},
        TOPIC_POLICY: {
            "Type": "AWS::SNS::TopicPolicy",
            "Properties": {
                "Topics": [{"Ref": TOPIC}],
                "PolicyDocument": document("sns:Publish"),
            },
        },
        INLINE_POLICY: {
            "Type": "AWS::SNS::TopicInlinePolicy",
            "Properties": {
                "TopicArn": {"Ref": TOPIC},
                "PolicyDocument": document("sns:Subscribe"),
            },
        },
    });
    for (logical_id, property, value) in stated {
        resources[*logical_id]["Properties"][*property] = value.clone();
    }
    json!({
        "Resources": resources,
        "Outputs": {
            "TopicRef": {"Value": {"Ref": TOPIC}},
            "TopicArnAttr": {"Value": {"Fn::GetAtt": [TOPIC, "TopicArn"]}},
            "PolicyRef": {"Value": {"Ref": TOPIC_POLICY}},
            "InlineRef": {"Value": {"Ref": INLINE_POLICY}},
        },
    })
    .to_string()
}

/// The `Policy` attribute Amazon SNS itself reports for the topic at `arn`, and the HTTP status
/// of the read — the proof that the ARN the stack published names a topic that service really
/// holds, carrying the document the stack declared.
async fn held_policy(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let (code, body) = sns(router, "GetTopicAttributes", &[("TopicArn", arn)]).await;
    let policy = xml_blocks(&body, "entry")
        .iter()
        .find(|entry| xml_text(entry, "key").as_deref() == Some("Policy"))
        .and_then(|entry| xml_text(entry, "value"))
        .unwrap_or_default();
    (code, policy)
}

/// A declaration carrying a member its type's schema marks READ-ONLY deploys: the stack reaches
/// `CREATE_COMPLETE`, the topic's ARN is the one Amazon SNS minted (which really names a topic
/// there, carrying the declared document) rather than the one the template spelled, and the
/// policy over a list of topics keeps the id CloudFormation assigned it.
#[tokio::test]
async fn a_declared_read_only_member_is_ignored_and_the_assigned_value_is_in_force() {
    // (case, the members the declaration states beside its own).
    let rows: &[ReadOnlyRow] = &[
        (
            "a topic stating a well-formed ARN Amazon SNS never minted",
            &[(TOPIC, "TopicArn", Value::String(FORGED_TOPIC_ARN.to_string()))],
        ),
        (
            "a topic stating a value that is no topic ARN at all",
            &[(
                TOPIC,
                "TopicArn",
                Value::String(MALFORMED_TOPIC_ARN.to_string()),
            )],
        ),
        (
            "a topic stating that member as something other than text",
            &[(TOPIC, "TopicArn", Value::from(7))],
        ),
        (
            "the policy over a list of topics stating the id CloudFormation assigns it",
            &[(
                TOPIC_POLICY,
                "Id",
                Value::String(FORGED_POLICY_ID.to_string()),
            )],
        ),
        (
            "both of them at once",
            &[
                (TOPIC, "TopicArn", Value::String(FORGED_TOPIC_ARN.to_string())),
                (
                    TOPIC_POLICY,
                    "Id",
                    Value::String(FORGED_POLICY_ID.to_string()),
                ),
            ],
        ),
        ("the same stack stating neither", &[]),
    ];
    for (case, stated) in rows {
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();
        let stack = "sns-policy-schema-read-only";

        let (code, created) = create_stack(&router, stack, &template(stated), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to settle {}, got {settled:?} with the stack's \
             own account {:?}",
            status::CREATE_COMPLETE,
            stack_event_reasons(&router, REGION, stack).await
        );

        // The ARN in force is Amazon SNS's own — the one its `CreateTopic` answered for the
        // declared name — reported identically by the type's `Ref` and by its `Fn::GetAtt`.
        let described = settled_stack(case, &router, REGION, stack).await;
        let published = output_value(&described, "TopicRef").unwrap_or_default();
        assert_eq!(
            (published.as_str(), published.as_str()),
            (
                output_value(&described, "TopicArnAttr")
                    .unwrap_or_default()
                    .as_str(),
                sns_arn(TOPIC_NAME).as_str()
            ),
            "case {case:?}: expected the ARN Amazon SNS minted for {TOPIC_NAME:?} from both Ref \
             and Fn::GetAtt, got {described}"
        );
        // ...and it really names a topic that service holds, carrying the declared document.
        let (code, policy) = held_policy(&router, &published).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the published ARN {published:?} must name a topic Amazon SNS holds, \
             got {code} {policy}"
        );
        assert!(
            policy.contains(SID),
            "case {case:?}: expected the declared policy on the topic, got {policy:?}"
        );
        // The ARN the template SPELLED reached nothing: no topic of Amazon SNS answers to it.
        let (code, answered) = held_policy(&router, FORGED_TOPIC_ARN).await;
        assert_ne!(
            code, 200,
            "case {case:?}: the ARN the template spelled must name no topic, got {code} \
             {answered}"
        );

        // The policy over a LIST of topics keeps the identifier CloudFormation assigned it: the
        // generated name, which carries the stack and the logical id, and never the stated one.
        let policy_id = output_value(&described, "PolicyRef").unwrap_or_default();
        assert!(
            policy_id.contains(TOPIC_POLICY) && policy_id != FORGED_POLICY_ID,
            "case {case:?}: expected the policy to keep the id CloudFormation assigned, got \
             {policy_id:?}"
        );
        // ...while the INLINE policy is identified by the one topic it belongs to.
        assert_eq!(
            output_value(&described, "InlineRef").unwrap_or_default(),
            published,
            "case {case:?}: expected the inline policy to be identified by its topic, got \
             {described}"
        );
    }
}

/// A declaration carrying a member its type's schema states no property for fails before
/// anything is provisioned: the operation records the validation error naming that member at the
/// path it was carried, the stack settles `ROLLBACK_COMPLETE` and Amazon SNS holds no topic of
/// the stack's at all.
#[tokio::test]
async fn a_member_the_policy_type_does_not_state_rolls_the_stack_back() {
    // (case, the members the declaration states beside its own, the member the stage must name
    // — `None` for a declaration every member of which its type's schema states).
    let rows: &[UnsupportedRow] = &[
        (
            "an inline policy carrying the tags its type publishes no property for",
            &[(
                INLINE_POLICY,
                "Tags",
                json!([{"Key": "team", "Value": "ops"}]),
            )],
            Some((INLINE_POLICY, "Tags")),
        ),
        (
            "an inline policy carrying those tags as a map",
            &[(INLINE_POLICY, "Tags", json!({"team": "ops"}))],
            Some((INLINE_POLICY, "Tags")),
        ),
        (
            "an inline policy carrying the member the plural policy type has",
            &[(INLINE_POLICY, "Topics", json!([FORGED_TOPIC_ARN]))],
            Some((INLINE_POLICY, "Topics")),
        ),
        (
            "an inline policy carrying the id the plural policy type publishes",
            &[(
                INLINE_POLICY,
                "Id",
                Value::String(FORGED_POLICY_ID.to_string()),
            )],
            Some((INLINE_POLICY, "Id")),
        ),
        (
            "the policy over a list of topics carrying those tags",
            &[(
                TOPIC_POLICY,
                "Tags",
                json!([{"Key": "team", "Value": "ops"}]),
            )],
            Some((TOPIC_POLICY, "Tags")),
        ),
        (
            "the same stack carrying only members the schemas state",
            &[],
            None,
        ),
    ];
    for (case, stated, unsupported) in rows {
        let router = router();
        let stack = "sns-policy-schema-unsupported";

        let (code, created) = create_stack(&router, stack, &template(stated), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request itself is valid — got \
             {code} {created}"
        );
        let expected = match unsupported {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the stack to settle {expected}, got {settled:?} with the \
             stack's own account {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );

        // What the operation recorded for it: the member the type does not have, at the path it
        // was carried at — and nothing at all for the declaration the schemas admit.
        let (code, events) = call(&router, "DescribeEvents", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the operation's events must be readable, got {code} {events}"
        );
        let reported: Vec<(String, String)> = xml_blocks(&events, "member")
            .iter()
            .filter(|event| xml_text(event, "ValidationStatusReason").is_some())
            .map(|event| {
                (
                    xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                    xml_text(event, "ValidationPath").unwrap_or_default(),
                )
            })
            .collect();
        let wanted: Vec<(String, String)> = unsupported
            .map(|(logical_id, property)| {
                vec![(
                    format!("Unsupported property [{property}]"),
                    format!("/Resources/{logical_id}/Properties/{property}"),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the validation errors {wanted:?}, got {events}"
        );

        // Nothing was provisioned for a refused declaration: Amazon SNS holds no topic under the
        // declared name, while the admitted declaration really created one.
        let (code, answered) = held_policy(&router, &sns_arn(TOPIC_NAME)).await;
        match unsupported {
            Some(_) => assert_ne!(
                code, 200,
                "case {case:?}: a refused declaration must leave no topic behind, got {code} \
                 {answered}"
            ),
            None => assert_eq!(
                code, 200,
                "case {case:?}: the deployed topic must be readable in Amazon SNS, got {code} \
                 {answered}"
            ),
        }
    }
}
