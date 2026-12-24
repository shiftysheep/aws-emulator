// SPDX-License-Identifier: CC0-1.0

//! The REPLACEMENT a stack update requires when it re-points a CHILD resource at another
//! PARENT, end to end over the awsQuery wire with the services that own those resources
//! mounted beside CloudFormation.
//!
//! RULE under test: **a resource whose name identifies it only inside its parent is REPLACED by
//! an update that re-points it at another parent, and the replacement is a new physical
//! resource exactly when CloudFormation is the one that names it** — so
//!
//! * a child whose name CloudFormation GENERATED is created under a FRESH generated name: the
//!   value the stack publishes for it differs from the one before the update, the parent now
//!   declared holds that new name, and the parent it left holds nothing of the stack's;
//! * a child the TEMPLATE names keeps that name as its physical resource id, so the
//!   replacement's id is the one the resource it replaces was created under — once that create
//!   has run there is no second resource a clean-up delete could be addressed to, so the
//!   replacement is announced before it ([`crate::released_child_of_a_moved_replacement`] owns
//!   that account) and nothing of the replaced resource is taken down: BOTH parents end up
//!   holding a resource under the one name, the one the stack no longer manages orphaned
//!   exactly as it stands.
//!
//! The rows differ along what the rule generalises over: which SERVICE owns the child and what
//! a parent is there (an Amazon Cognito user-pool group and resource server inside their user
//! pools, an Amazon CloudWatch Logs stream inside its log group), and whether the name is
//! CloudFormation's to generate or the template's to state — the two halves above, each on
//! both services.
//!
//! The second test is the recorded pair of reads the rule exists for, taken through Amazon
//! Cognito's own wire: the group the replacement superseded is gone from the pool it was in
//! (`ResourceNotFoundException`), while the resource server is served in the pool the stack now
//! manages AND in the one it left, with the name and the scopes the template declares.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::GROUP_NOT_FOUND_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_named_replacement::cognito_idp;
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, output_value, resource_event_reason, router, settled_stack,
    xml_text,
};

/// The identifier the resource-server rows declare, which is that type's physical resource id
/// ("a unique resource server identifier for the resource server", the member every
/// `cognito-idp` call on one takes beside its pool).
const RESOURCE_SERVER_IDENTIFIER: &str = "https://billing.example.com";

/// The resource server's declared name and the two custom scopes it defines, read back from
/// both pools after the move.
const RESOURCE_SERVER_NAME: &str = "billing api";
const RESOURCE_SERVER_SCOPES: [&str; 2] = ["invoices.read", "invoices.write"];

/// Which child a row declares, which decides the two parents the template declares and the
/// wire its reads are taken over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    /// `AWS::Cognito::UserPoolGroup`, whose `GroupName` identifies it inside its user pool.
    Group,
    /// `AWS::Cognito::UserPoolResourceServer`, whose `Identifier` does.
    ResourceServer,
    /// `AWS::Logs::LogStream`, whose `LogStreamName` identifies it inside its log group.
    LogStream,
}

/// One row: a stack deployed with the child inside the FIRST parent, then updated with the
/// identical template but the child inside the SECOND.
struct Row {
    case: &'static str,
    stack: &'static str,
    child: Child,
    /// The name the template states for the child, or `None` where CloudFormation names it.
    declared_name: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The reported case: a user-pool group with no `GroupName`, moved to another pool.
            case: "a user-pool group CloudFormation named, moved to another pool",
            stack: "moved-child-group",
            child: Child::Group,
            declared_name: None,
        },
        Row {
            // The same move with the name the TEMPLATE states — a resource server's
            // `Identifier` is always one, the type publishing no other identity.
            case: "a user-pool resource server the template names, moved to another pool",
            stack: "moved-child-resource-server",
            child: Child::ResourceServer,
            declared_name: Some(RESOURCE_SERVER_IDENTIFIER),
        },
        Row {
            // Both halves again on another service, whose parent is a log group.
            case: "a log stream CloudFormation named, moved to another log group",
            stack: "moved-child-stream",
            child: Child::LogStream,
            declared_name: None,
        },
        Row {
            case: "a log stream the template names, moved to another log group",
            stack: "moved-child-named-stream",
            child: Child::LogStream,
            declared_name: Some("moved-child-declared-stream"),
        },
    ]
}

/// The template one row deploys: the two parents, and the child inside the one `parent` names.
///
/// Every property but the parent is identical across the two revisions, so the only change the
/// update asks for is the move.
fn template(row: &Row, parent: &str) -> String {
    let (parents, mut properties, child_type) = match row.child {
        Child::Group => (
            cognito_pools(row.stack),
            json!({"Description": "the moved group", "Precedence": 1}),
            "AWS::Cognito::UserPoolGroup",
        ),
        Child::ResourceServer => (
            cognito_pools(row.stack),
            json!({
                "Name": RESOURCE_SERVER_NAME,
                "Scopes": RESOURCE_SERVER_SCOPES
                    .iter()
                    .map(|scope| json!({"ScopeName": scope, "ScopeDescription": scope}))
                    .collect::<Vec<Value>>(),
            }),
            "AWS::Cognito::UserPoolResourceServer",
        ),
        Child::LogStream => (log_groups(row.stack), json!({}), "AWS::Logs::LogStream"),
    };
    properties[parent_property(row.child)] = json!({"Ref": parent});
    if let Some(name) = row.declared_name {
        properties[name_property(row.child)] = json!(name);
    }
    let mut resources = parents;
    resources["Child"] = json!({"Type": child_type, "Properties": properties});
    json!({
        "Resources": resources,
        "Outputs": {
            "ChildRef": {"Value": {"Ref": "Child"}},
            "FirstRef": {"Value": {"Ref": "First"}},
            "SecondRef": {"Value": {"Ref": "Second"}},
        },
    })
    .to_string()
}

/// The two user pools the Cognito rows declare their child in.
fn cognito_pools(stack: &str) -> Value {
    json!({
        "First": {
            "Type": "AWS::Cognito::UserPool",
            "Properties": {"UserPoolName": format!("{stack}-first")},
        },
        "Second": {
            "Type": "AWS::Cognito::UserPool",
            "Properties": {"UserPoolName": format!("{stack}-second")},
        },
    })
}

/// The two log groups the CloudWatch Logs rows declare their stream in.
fn log_groups(stack: &str) -> Value {
    json!({
        "First": {
            "Type": "AWS::Logs::LogGroup",
            "Properties": {"LogGroupName": format!("{stack}-first"), "RetentionInDays": 1},
        },
        "Second": {
            "Type": "AWS::Logs::LogGroup",
            "Properties": {"LogGroupName": format!("{stack}-second"), "RetentionInDays": 1},
        },
    })
}

/// The property a child of this kind names its PARENT in — the one that scopes its name, as
/// every call of the owning service on one takes it beside the child's own name.
fn parent_property(child: Child) -> &'static str {
    match child {
        Child::Group | Child::ResourceServer => "UserPoolId",
        Child::LogStream => "LogGroupName",
    }
}

/// The property a child of this kind takes its NAME from: `CreateGroup`'s `GroupName`,
/// `CreateResourceServer`'s `Identifier`, `CreateLogStream`'s `logStreamName`.
fn name_property(child: Child) -> &'static str {
    match child {
        Child::Group => "GroupName",
        Child::ResourceServer => "Identifier",
        Child::LogStream => "LogStreamName",
    }
}

/// The child of `name` as the service that OWNS it reports it inside `parent`, or `None` where
/// that service holds no such child there.
///
/// The read a client takes of exactly that resource: `GetGroup` and `DescribeResourceServer`
/// each address one by its pool and its own name, and `DescribeLogStreams` reports the streams
/// of one group under a name prefix.
async fn child_as_reported(
    router: &MultiServiceRouter,
    child: Child,
    parent: &str,
    name: &str,
) -> Option<Value> {
    match child {
        Child::Group => {
            let (http_status, answer) = cognito_idp(
                router,
                "GetGroup",
                &json!({"UserPoolId": parent, "GroupName": name}),
            )
            .await;
            (http_status == 200).then(|| answer["Group"].clone())
        }
        Child::ResourceServer => {
            let (http_status, answer) = cognito_idp(
                router,
                "DescribeResourceServer",
                &json!({"UserPoolId": parent, "Identifier": name}),
            )
            .await;
            (http_status == 200).then(|| answer["ResourceServer"].clone())
        }
        Child::LogStream => {
            let (http_status, answer) = logs(
                router,
                "DescribeLogStreams",
                &json!({"logGroupName": parent, "logStreamNamePrefix": name}),
            )
            .await;
            if http_status != 200 {
                return None;
            }
            answer["logStreams"]
                .as_array()
                .and_then(|streams| {
                    streams
                        .iter()
                        .find(|stream| stream["logStreamName"].as_str() == Some(name))
                })
                .cloned()
        }
    }
}

/// The names of every child of this kind the owning service holds in `parent`.
async fn children_in(router: &MultiServiceRouter, child: Child, parent: &str) -> Vec<String> {
    let (operation, request, listed, reported_name) = match child {
        Child::Group => (
            "ListGroups",
            json!({"UserPoolId": parent}),
            "Groups",
            "GroupName",
        ),
        Child::ResourceServer => (
            "ListResourceServers",
            json!({"UserPoolId": parent}),
            "ResourceServers",
            "Identifier",
        ),
        Child::LogStream => (
            "DescribeLogStreams",
            json!({"logGroupName": parent}),
            "logStreams",
            "logStreamName",
        ),
    };
    let (http_status, answer) = match child {
        Child::LogStream => logs(router, operation, &request).await,
        _ => cognito_idp(router, operation, &request).await,
    };
    if http_status != 200 {
        return Vec::new();
    }
    answer[listed]
        .as_array()
        .map(|held| {
            held.iter()
                .filter_map(|entry| entry[reported_name].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Deploy a template and assert the create completed, answering the settled `DescribeStacks`
/// body the stack's outputs are read from.
async fn deployed(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let (http_status, answered) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected CreateStack to be accepted, got {http_status} {answered}"
    );
    let described = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {described}; the child reported \
         {:?}",
        resource_event_reason(router, stack, "Child", "CREATE_FAILED").await
    );
    described
}

/// Submit an update and wait for the stack to settle, asserting it completed; answers the
/// settled `DescribeStacks` body.
async fn updated(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let (http_status, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {http_status} {answered}"
    );
    let described = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "case {case:?}: expected the move to complete, got {described}; the child reported {:?}",
        resource_event_reason(router, stack, "Child", "UPDATE_FAILED").await
    );
    described
}

/// The physical id the stack reports for its child resource.
async fn physical_id(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (http_status, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", "Child"),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected DescribeStackResource(Child) to succeed, got {http_status} \
         {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

#[tokio::test]
async fn moving_a_child_resource_to_another_parent_replaces_it_there() {
    let router = router();

    for row in rows() {
        let case = row.case;
        let described = deployed(&router, case, row.stack, &template(&row, "First")).await;
        let before = output_value(&described, "ChildRef").unwrap_or_default();
        let first = output_value(&described, "FirstRef").unwrap_or_default();
        let second = output_value(&described, "SecondRef").unwrap_or_default();
        assert!(
            !before.is_empty() && !first.is_empty() && !second.is_empty(),
            "case {case:?}: expected the stack to publish the child and both parents, got \
             {described}"
        );
        assert!(
            child_as_reported(&router, row.child, &first, &before)
                .await
                .is_some(),
            "case {case:?}: expected the child {before:?} in the parent it was declared in, \
             which holds {:?}",
            children_in(&router, row.child, &first).await
        );

        let described = updated(&router, case, row.stack, &template(&row, "Second")).await;
        let after = output_value(&described, "ChildRef").unwrap_or_default();
        assert_eq!(
            after,
            physical_id(&router, case, row.stack).await,
            "case {case:?}: expected the published value to be the child's physical id"
        );

        match row.declared_name {
            // CloudFormation named it, so the replacement carries a fresh generated name: the
            // published value moves, the parent now declared holds exactly that name, and the
            // parent the child left holds nothing of this stack's.
            None => {
                assert_ne!(
                    after, before,
                    "case {case:?}: expected the replacement to be created under a generated \
                     name of its own, got the one the resource it replaced holds"
                );
                assert!(
                    child_as_reported(&router, row.child, &second, &after)
                        .await
                        .is_some(),
                    "case {case:?}: expected the replacement {after:?} in the parent now \
                     declared, which holds {:?}",
                    children_in(&router, row.child, &second).await
                );
                let left = children_in(&router, row.child, &first).await;
                assert!(
                    left.is_empty(),
                    "case {case:?}: expected the parent the child left to hold none, got {left:?}"
                );
            }
            // The template named it, so the replacement IS the physical resource the record it
            // supersedes names: the published value stands still and both parents serve a
            // resource under it.
            Some(declared) => {
                assert_eq!(
                    after, declared,
                    "case {case:?}: expected the stack to publish the declared name"
                );
                for (which, parent) in [("the parent now declared", &second), ("the parent the \
                     child left", &first)]
                {
                    assert!(
                        child_as_reported(&router, row.child, parent, &after)
                            .await
                            .is_some(),
                        "case {case:?}: expected {which} to serve {after:?}, it holds {:?}",
                        children_in(&router, row.child, parent).await
                    );
                }
            }
        }
    }
}

/// The recorded pair of reads, over Amazon Cognito's own wire: after the move the group the
/// replacement superseded is gone from the pool it was in — `GetGroup` answers 404
/// `ResourceNotFoundException` with that service's own wording — while the resource server the
/// template names is served in BOTH pools, with the name and the scopes declared for it.
#[tokio::test]
async fn the_moved_cognito_children_are_read_back_as_the_replacement_left_them() {
    let router = router();
    let case = "the recorded reads of a group and a resource server moved to another pool";

    let group_row = Row {
        case,
        stack: "moved-cognito-group-reads",
        child: Child::Group,
        declared_name: None,
    };
    let described = deployed(&router, case, group_row.stack, &template(&group_row, "First")).await;
    let source = output_value(&described, "FirstRef").unwrap_or_default();
    let before = output_value(&described, "ChildRef").unwrap_or_default();
    let described = updated(
        &router,
        case,
        group_row.stack,
        &template(&group_row, "Second"),
    )
    .await;
    let target = output_value(&described, "SecondRef").unwrap_or_default();

    let (http_status, answered) = cognito_idp(
        &router,
        "GetGroup",
        &json!({"UserPoolId": source, "GroupName": before}),
    )
    .await;
    // The error CLASS and its message are what a client branches on; the status this endpoint
    // answers a refusal of the caller with is that service's own rule, pinned in its own crate.
    assert_eq!(
        (
            http_status != 200,
            error_code(&answered),
            message(&answered)
        ),
        (
            true,
            "ResourceNotFoundException".to_string(),
            GROUP_NOT_FOUND_MESSAGE.to_string()
        ),
        "case {case:?}: expected the superseded group to be gone from the pool it was in, got \
         {http_status} {answered}"
    );
    let moved = child_as_reported(&router, Child::Group, &target, &before).await;
    assert!(
        moved.is_none(),
        "case {case:?}: expected the generated name of the superseded group to name no group in \
         the pool now declared, got {moved:?}"
    );

    let server_row = Row {
        case,
        stack: "moved-cognito-resource-server-reads",
        child: Child::ResourceServer,
        declared_name: Some(RESOURCE_SERVER_IDENTIFIER),
    };
    let described = deployed(
        &router,
        case,
        server_row.stack,
        &template(&server_row, "First"),
    )
    .await;
    let source = output_value(&described, "FirstRef").unwrap_or_default();
    let described = updated(
        &router,
        case,
        server_row.stack,
        &template(&server_row, "Second"),
    )
    .await;
    let target = output_value(&described, "SecondRef").unwrap_or_default();
    for pool in [&target, &source] {
        let (http_status, answered) = cognito_idp(
            &router,
            "DescribeResourceServer",
            &json!({"UserPoolId": pool, "Identifier": RESOURCE_SERVER_IDENTIFIER}),
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected the resource server to be served in {pool}, got \
             {http_status} {answered}"
        );
        let reported = &answered["ResourceServer"];
        assert_eq!(
            reported["Name"].as_str(),
            Some(RESOURCE_SERVER_NAME),
            "case {case:?}: expected the declared name in {pool}, got {reported}"
        );
        let scopes: Vec<String> = reported["Scopes"]
            .as_array()
            .map(|scopes| {
                scopes
                    .iter()
                    .filter_map(|scope| scope["ScopeName"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            scopes,
            RESOURCE_SERVER_SCOPES.map(str::to_owned).to_vec(),
            "case {case:?}: expected both declared scopes in {pool}, got {reported}"
        );
    }
}

/// The error code of an awsJson error body: its `__type`, without the shape namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message an awsJson error body carries, under either spelling of the member.
fn message(body: &Value) -> String {
    for member in ["message", "Message"] {
        if let Some(text) = body[member].as_str() {
            return text.to_string();
        }
    }
    String::new()
}
