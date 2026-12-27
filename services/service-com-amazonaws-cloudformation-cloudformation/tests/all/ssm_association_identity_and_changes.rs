// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY an `AWS::SSM::Association` publishes and what a CHANGED declaration does to it,
//! end to end over the awsQuery wire.
//!
//! RULE: a State Manager association is identified by the `AssociationId` AWS Systems Manager
//! MINTED for it — `CreateAssociation` takes no identifier at all and answers that id, and the
//! read, the update and the delete each address one by it — so that id, and not the stand-in a
//! naming rule computed, is what the stack publishes for the resource (`Ref` and the type's
//! `AssociationId` attribute), and it is a handle that service's own read serves. A property no
//! member of `UpdateAssociation` carries is create-only — `InstanceId`, "deprecated. To specify
//! a managed node ID for an association, use the Targets parameter" — so a declaration restating
//! one asks for a DIFFERENT association, which CloudFormation provides by creating one, under a
//! new id, and removing the association it replaced.
//!
//! The cases differ along what the rule generalises over: what the stack publishes for a created
//! association, and what a declaration restating the node it was created for leaves in that
//! service — the association it replaced being gone from it, and the one that took its place
//! created for the node the declaration now names.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack, xml_text, xml_texts, REGION,
};
use crate::update_rollback_recovery::ssm;

/// The logical ids the template declares: the two managed nodes an association may be created
/// for, and the association itself.
const FIRST_NODE: &str = "NodeA";
const SECOND_NODE: &str = "NodeB";
const ASSOCIATION: &str = "Association";

/// The document the association applies, which takes no parameters of its own.
const DOCUMENT: &str = "AWS-UpdateSSMAgent";

/// The statuses the stack operations of this suite must settle in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The error code Systems Manager answers for an association it does not hold.
const ASSOCIATION_DOES_NOT_EXIST: &str = "AssociationDoesNotExist";

/// One revision of the declaration: the label it states, the schedule it runs on and the node
/// it is created for.
struct Declaration {
    association_name: &'static str,
    schedule: &'static str,
    node: &'static str,
}

impl Declaration {
    fn deployed() -> Self {
        Self {
            association_name: "agent-upgrade",
            schedule: "rate(30 minutes)",
            node: FIRST_NODE,
        }
    }

    fn template(&self) -> String {
        let node = |logical_id: &str| {
            json!({
                "Type": "AWS::EC2::Instance",
                "Properties": {"ImageId": "ami-0123456789abcdef0", "InstanceType": "t3.micro"}
            })
            .as_object()
            .cloned()
            .map(|properties| (logical_id.to_string(), Value::Object(properties)))
            .expect("an object")
        };
        let mut resources = serde_json::Map::new();
        let (first, declared) = node(FIRST_NODE);
        resources.insert(first, declared);
        let (second, declared) = node(SECOND_NODE);
        resources.insert(second, declared);
        resources.insert(
            ASSOCIATION.to_string(),
            json!({
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": DOCUMENT,
                    "AssociationName": self.association_name,
                    "ScheduleExpression": self.schedule,
                    "InstanceId": {"Ref": self.node},
                }
            }),
        );
        json!({
            "Resources": resources,
            "Outputs": {
                "AssociationId": {"Value": {"Fn::GetAtt": [ASSOCIATION, "AssociationId"]}},
                "Referenced": {"Value": {"Ref": ASSOCIATION}},
                "NodeA": {"Value": {"Ref": FIRST_NODE}},
                "NodeB": {"Value": {"Ref": SECOND_NODE}},
            }
        })
        .to_string()
    }
}

/// The stack output `key` carries.
fn output(described: &str, key: &str) -> String {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    keys.iter()
        .zip(values.iter())
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// The `AssociationDescription` Systems Manager holds for `association_id`, or the error code
/// it refused the read with.
async fn described_association(
    router: &MultiServiceRouter,
    association_id: &str,
) -> Result<Value, String> {
    let (code, body) = ssm(
        router,
        "DescribeAssociation",
        &json!({"AssociationId": association_id}),
    )
    .await;
    if code != 200 {
        return Err(body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string());
    }
    Ok(body
        .get("AssociationDescription")
        .cloned()
        .unwrap_or_default())
}

/// Deploy `revision` onto the stack and answer the settled `DescribeStacks` body.
async fn update_to(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    revision: &Declaration,
) -> String {
    let (code, updated) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &revision.template()),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, UPDATE_COMPLETE,
        "case {case:?}: expected {UPDATE_COMPLETE}, got {settled:?} in {described}"
    );
    described
}

#[tokio::test]
async fn the_published_association_id_is_the_one_state_manager_minted() {
    const CASE: &str = "the id a deployed association publishes";
    const STACK: &str = "association-identity";
    let (router, _engine) = router_with_engine();

    let (code, created) = create_stack(
        &router,
        STACK,
        &Declaration::deployed().template(),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(CASE, &router, REGION, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {CASE:?}: expected {CREATE_COMPLETE}, got {settled:?} in {described}"
    );

    // `Ref` and the type's own attribute answer the same value...
    let published = output(&described, "AssociationId");
    assert_eq!(
        output(&described, "Referenced"),
        published,
        "case {CASE:?}: expected Ref and Fn::GetAtt to answer the same id, got {described}"
    );
    // ...and that value is a handle Systems Manager's own read of ONE association serves.
    let held = described_association(&router, &published)
        .await
        .unwrap_or_else(|code| panic!("case {CASE:?}: DescribeAssociation({published}) was refused {code}"));
    assert_eq!(
        held.get("AssociationId").and_then(Value::as_str),
        Some(published.as_str()),
        "case {CASE:?}: expected that service to report the id the stack published, got {held}"
    );
    assert_eq!(
        held.get("InstanceId").and_then(Value::as_str),
        Some(output(&described, "NodeA").as_str()),
        "case {CASE:?}: expected the association to be created for the declared node, got {held}"
    );
}

#[tokio::test]
async fn restating_the_node_replaces_the_association_the_stack_published() {
    const STACK: &str = "association-changes";
    let (router, _engine) = router_with_engine();

    let (code, created) = create_stack(
        &router,
        STACK,
        &Declaration::deployed().template(),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack("the created association", &router, REGION, STACK).await;
    let created_id = output(&described, "AssociationId");
    let second_node = output(&described, "NodeB");

    // The NODE an association was created for is a member of no update of that service at all,
    // so a declaration restating it asks for a different association.
    const MOVED: &str = "the managed node, which no update carries";
    let moved = Declaration {
        association_name: Declaration::deployed().association_name,
        schedule: Declaration::deployed().schedule,
        node: SECOND_NODE,
    };
    let described = update_to(&router, MOVED, STACK, &moved).await;
    let replaced_id = output(&described, "AssociationId");
    assert_ne!(
        replaced_id, created_id,
        "case {MOVED:?}: expected a different association, got the id {replaced_id:?} again"
    );
    let held = described_association(&router, &replaced_id)
        .await
        .unwrap_or_else(|code| panic!("case {MOVED:?}: DescribeAssociation was refused {code}"));
    assert_eq!(
        held.get("InstanceId").and_then(Value::as_str),
        Some(second_node.as_str()),
        "case {MOVED:?}: expected the new association to be created for the declared node, got \
         {held}"
    );
    // ...and the one it replaced is gone from that service.
    let gone = described_association(&router, &created_id).await;
    assert_eq!(
        gone.as_ref().err().map(String::as_str),
        Some(ASSOCIATION_DOES_NOT_EXIST),
        "case {MOVED:?}: expected the replaced association to be gone, got {gone:?}"
    );
}
