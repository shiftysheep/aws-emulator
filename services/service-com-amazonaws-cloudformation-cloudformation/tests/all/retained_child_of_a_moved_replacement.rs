// SPDX-License-Identifier: CC0-1.0

//! What a stack REPORTS when an update replaces a child resource the template names by
//! re-pointing it at another parent and the declaration being deployed RETAINS the resource it
//! supersedes — end to end over the awsQuery wire, with the services that own those children
//! mounted beside CloudFormation.
//!
//! RULE under test: **the `UpdateReplacePolicy` of the declaration being deployed decides the
//! PHASE a replacement is carried out in.** `Retain` asks the owning service for NOTHING, so a
//! replacement under it has nothing to take down before the create: it is create-before-delete
//! like every other replacement — the logical resource's update announces the replacement, then
//! completes on the instance that replaces it — and what became of the superseded instance is
//! reported AFTERWARDS, in the update's cleanup phase ("the stack update was successful, but
//! CloudFormation is cleaning up the old resources"), by exactly one delete-family event whose
//! `ResourceStatus` is `DELETE_SKIPPED`. That event names NO instance: the identifier the two
//! halves of such a move share now names the resource the stack RECORDS, and an event names the
//! physical instance it is about. Any other value for the attribute takes the superseded
//! instance down, which — where the replacement is created under the very identifier that
//! instance holds — has to happen BEFORE the create, so the delete pair is reported ahead of it
//! (the second test is that boundary).
//!
//! Why it matters: `DELETE_SKIPPED` is the only signal that a resource SURVIVED a replacement. A
//! client reading the stack's events to confirm `UpdateReplacePolicy: Retain` took effect cannot
//! otherwise tell a retained replacement from one where the attribute was ignored and the old
//! resource silently dropped.
//!
//! The rows differ along what the rule generalises over: WHICH service owns the child and what a
//! parent is there (a stage of an Amazon API Gateway REST API, an Amazon CloudWatch Logs stream
//! inside its log group, an Amazon Cognito resource server inside its user pool) — each a type
//! whose name identifies it only inside one parent — and, in the second test, the value the
//! attribute states.
//!
//! Every expected record is computed from the identifiers the stack itself published, never read
//! back out of the stream being checked.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_delete_complete, resource_status, status, RESOURCE_REPLACEMENT_DELETES_FIRST,
    RESOURCE_REPLACEMENT_IN_PROGRESS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::custom_named_replacement::cognito_idp;
use crate::harness::{stack_event_reasons, xml_blocks, REGION};
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, output_value, router, settled_stack, xml_text,
};

/// The logical ids every template below declares: the child, and the two parents it may live in.
const CHILD: &str = "Child";
const FIRST: &str = "First";
const SECOND: &str = "Second";

/// What the whole delete-family of one logical resource is read as: the status of each
/// `DELETE_*` event and the `PhysicalResourceId` it names.
type DeleteRows = Vec<(String, String)>;

/// Which child a row declares, which decides the parents it lives in and the wire its reads are
/// taken over.
///
/// Each of these is a type whose physical id is the NAME its own declaration states and whose
/// name identifies it only inside one parent, so a declaration that re-points it at another
/// parent asks for a resource the one that exists cannot become — a replacement created under
/// the identifier the resource it supersedes holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    /// `AWS::ApiGateway::Stage`, whose `StageName` identifies it inside its REST API —
    /// `GetStage` and `DeleteStage` each take `restApiId` beside `stageName`, and "Ref returns
    /// the stage name".
    Stage,
    /// `AWS::Logs::LogStream`, whose `LogStreamName` identifies it inside its log group —
    /// `CreateLogStream` and `DeleteLogStream` each take `logGroupName` beside it.
    LogStream,
    /// `AWS::Cognito::UserPoolResourceServer`, whose `Identifier` identifies it inside its user
    /// pool — every `cognito-idp` call on one takes the `UserPoolId` beside it.
    ResourceServer,
}

impl Child {
    /// The resource type a child of this kind is declared under.
    fn resource_type(self) -> &'static str {
        match self {
            Child::Stage => "AWS::ApiGateway::Stage",
            Child::LogStream => "AWS::Logs::LogStream",
            Child::ResourceServer => "AWS::Cognito::UserPoolResourceServer",
        }
    }
}

/// One row: the child whose declaration is moved, the stack it is deployed as, the name the
/// template states for it — which is its physical resource id — and the `UpdateReplacePolicy`
/// that declaration carries.
struct Row {
    case: &'static str,
    stack: &'static str,
    child: Child,
    name: &'static str,
    policy: Option<&'static str>,
}

/// The rows whose declaration RETAINS the resource it supersedes, over the three services that
/// own one of these children.
fn retained_rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: a stage moved to the other REST API of the same stack.
            case: "a stage moved to another REST API under UpdateReplacePolicy Retain",
            stack: "retained-child-stage",
            child: Child::Stage,
            name: "live",
            policy: Some("Retain"),
        },
        Row {
            case: "a log stream moved to another log group under UpdateReplacePolicy Retain",
            stack: "retained-child-stream",
            child: Child::LogStream,
            name: "retained-child-stream-name",
            policy: Some("Retain"),
        },
        Row {
            case: "a resource server moved to another user pool under UpdateReplacePolicy Retain",
            stack: "retained-child-resource-server",
            child: Child::ResourceServer,
            name: "https://billing.retained-child.example.com",
            policy: Some("Retain"),
        },
    ]
}

/// The BOUNDARY rows: the same move, under every other value the attribute takes and under a
/// declaration that states none at all (the documented default, which deletes the resource).
fn deleted_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a log stream moved to another log group under UpdateReplacePolicy Delete",
            stack: "deleted-child-stream-delete",
            child: Child::LogStream,
            name: "deleted-child-stream-delete-name",
            policy: Some("Delete"),
        },
        Row {
            case: "a stage moved to another REST API with no UpdateReplacePolicy declared",
            stack: "deleted-child-stage-default",
            child: Child::Stage,
            name: "live",
            policy: None,
        },
    ]
}

/// One recorded event of one logical resource, read off the three members a replacement's
/// account of itself is carried on: `StackEvent$ResourceStatus`, `ResourceStatusReason`
/// ("success/failure message associated with the resource") and `PhysicalResourceId` ("the name
/// or unique identifier associated with the physical instance of the resource").
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    status: String,
    reason: String,
    physical_id: String,
}

/// Every event the stack recorded for `logical_id`, OLDEST FIRST — `DescribeStackEvents`
/// "returns all stack related events for a specified stack in reverse chronological order", so
/// the stream is un-reversed here to read as the deployment made it.
async fn records_of(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<Record> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackEvents({stack}) to answer 200, got {code} {body}"
    );
    let mut oldest_first: Vec<Record> = xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|event| Record {
            status: xml_text(event, "ResourceStatus").unwrap_or_default(),
            reason: xml_text(event, "ResourceStatusReason").unwrap_or_default(),
            physical_id: xml_text(event, "PhysicalResourceId").unwrap_or_default(),
        })
        .collect();
    oldest_first.reverse();
    oldest_first
}

/// The delete-family of one set of records: each `DELETE_*` status beside the instance its event
/// names.
fn delete_rows(records: &[Record]) -> DeleteRows {
    records
        .iter()
        .filter(|record| record.status.starts_with("DELETE_"))
        .map(|record| (record.status.clone(), record.physical_id.clone()))
        .collect()
}

/// The two parents one row declares, under [`FIRST`] and [`SECOND`], and — for a child whose
/// parent needs resources of its own before it can hold one — those resources.
///
/// An Amazon API Gateway REST API holds a stage only through a DEPLOYMENT of it, and
/// `CreateDeployment` refuses an api with no method ("the REST API doesn't contain any
/// methods"), so each api carries a method on its own root resource and a deployment that
/// snapshots it.
fn declared_parents(child: Child, stack: &str) -> Value {
    match child {
        Child::Stage => json!({
            FIRST: api_declaration(&format!("{stack}-first")),
            "FirstMethod": method_declaration(FIRST),
            "FirstDeployment": deployment_declaration(FIRST, "FirstMethod"),
            SECOND: api_declaration(&format!("{stack}-second")),
            "SecondMethod": method_declaration(SECOND),
            "SecondDeployment": deployment_declaration(SECOND, "SecondMethod"),
        }),
        Child::LogStream => json!({
            FIRST: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": format!("{stack}-first"), "RetentionInDays": 1},
            },
            SECOND: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": format!("{stack}-second"), "RetentionInDays": 1},
            },
        }),
        Child::ResourceServer => json!({
            FIRST: {
                "Type": "AWS::Cognito::UserPool",
                "Properties": {"UserPoolName": format!("{stack}-first")},
            },
            SECOND: {
                "Type": "AWS::Cognito::UserPool",
                "Properties": {"UserPoolName": format!("{stack}-second")},
            },
        }),
    }
}

/// One `AWS::ApiGateway::RestApi` a stage of a row may be declared in.
fn api_declaration(name: &str) -> Value {
    json!({
        "Type": "AWS::ApiGateway::RestApi",
        "Properties": {"Name": name, "EndpointConfiguration": {"Types": ["REGIONAL"]}},
    })
}

/// A `GET` on the ROOT resource of `api`, answered by a mock integration: the one method its
/// deployment snapshots.
fn method_declaration(api: &str) -> Value {
    json!({
        "Type": "AWS::ApiGateway::Method",
        "Properties": {
            "RestApiId": {"Ref": api},
            "ResourceId": {"Fn::GetAtt": [api, "RootResourceId"]},
            "HttpMethod": "GET",
            "AuthorizationType": "NONE",
            "MethodResponses": [{"StatusCode": "200"}],
            "Integration": {
                "Type": "MOCK",
                "RequestTemplates": {"application/json": r#"{"statusCode":200}"#},
                "IntegrationResponses": [{"StatusCode": "200"}],
            },
        },
    })
}

/// The deployment of `api` a stage declared in it serves, taken once its method is there.
fn deployment_declaration(api: &str, method: &str) -> Value {
    json!({
        "Type": "AWS::ApiGateway::Deployment",
        "DependsOn": [method],
        "Properties": {"RestApiId": {"Ref": api}},
    })
}

/// The properties a row's child declares: the parent it lives in, and the name it is identified
/// inside that parent by.
fn child_properties(child: Child, parent: &str, name: &str) -> Value {
    match child {
        Child::Stage => json!({
            "RestApiId": {"Ref": parent},
            "DeploymentId": {"Ref": format!("{parent}Deployment")},
            "StageName": name,
            "Description": "the stage as first declared",
            "Variables": {"Backend": "primary"},
        }),
        Child::LogStream => json!({"LogGroupName": {"Ref": parent}, "LogStreamName": name}),
        Child::ResourceServer => json!({
            "UserPoolId": {"Ref": parent},
            "Identifier": name,
            "Name": "billing api",
            "Scopes": [{"ScopeName": "invoices.read", "ScopeDescription": "read invoices"}],
        }),
    }
}

/// The template a row deploys with its child in `parent`: both parents, and the child under the
/// `UpdateReplacePolicy` the row states.
fn template(row: &Row, parent: &str) -> String {
    let mut resources = declared_parents(row.child, row.stack);
    let mut child = json!({
        "Type": row.child.resource_type(),
        "Properties": child_properties(row.child, parent, row.name),
    });
    if let Some(policy) = row.policy {
        child["UpdateReplacePolicy"] = json!(policy);
    }
    resources[CHILD] = child;
    json!({
        "Resources": resources,
        "Outputs": {
            "ChildRef": {"Value": {"Ref": CHILD}},
            "FirstRef": {"Value": {"Ref": FIRST}},
            "SecondRef": {"Value": {"Ref": SECOND}},
        },
    })
    .to_string()
}

/// The names of every child of this kind the owning service holds in `parent`, as that service's
/// own read of one parent's children reports them.
async fn children_in(router: &MultiServiceRouter, child: Child, parent: &str) -> Vec<String> {
    let (code, answered, listed, reported) = match child {
        Child::Stage => {
            let (code, answered) =
                apigateway(router, "GET", &format!("/restapis/{parent}/stages")).await;
            (code, answered, "item", "stageName")
        }
        Child::LogStream => {
            let (code, answered) = logs(
                router,
                "DescribeLogStreams",
                &json!({"logGroupName": parent}),
            )
            .await;
            (code, answered, "logStreams", "logStreamName")
        }
        Child::ResourceServer => {
            let (code, answered) = cognito_idp(
                router,
                "ListResourceServers",
                &json!({"UserPoolId": parent, "MaxResults": 50}),
            )
            .await;
            (code, answered, "ResourceServers", "Identifier")
        }
    };
    if code != 200 {
        return Vec::new();
    }
    let mut names: Vec<String> = answered
        .get(listed)
        .and_then(Value::as_array)
        .map(|held| {
            held.iter()
                .filter_map(|entry| entry.get(reported).and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Deploy a row's template, wait for the create to settle and answer the body that reported it.
async fn created(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let (code, answered) = create_stack(router, row.stack, &template(row, FIRST), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to answer 200, got {code} {answered}"
    );
    let settled = settled_stack(router, case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {settled} (reasons {:?})",
        stack_event_reasons(router, REGION, row.stack).await
    );
    settled
}

/// Submit the MOVE of a row's child — the same template with the child declared in the second
/// parent — wait for it to settle and assert it completed.
async fn moved(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let (code, answered) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &template(row, SECOND)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to answer 200, got {code} {answered}"
    );
    let settled = settled_stack(router, case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "case {case:?}: expected the move to complete, got {settled} (reasons {:?})",
        stack_event_reasons(router, REGION, row.stack).await
    );
    settled
}

/// The identifiers of the two parents a settled create published, and the name it published for
/// the child.
fn published(settled: &str, case: &str) -> (String, String, String) {
    let first = output_value(settled, "FirstRef").unwrap_or_default();
    let second = output_value(settled, "SecondRef").unwrap_or_default();
    let child = output_value(settled, "ChildRef").unwrap_or_default();
    assert!(
        !first.is_empty() && !second.is_empty() && !child.is_empty(),
        "case {case:?}: expected the stack to publish both parents and the child, got {first:?}, \
         {second:?} and {child:?}"
    );
    (first, second, child)
}

/// RULE: see the module header — a replacement the deployed declaration RETAINS is
/// create-before-delete, and the one delete-family event it records is `DELETE_SKIPPED`, naming
/// no instance, after the update completed on the instance that replaces it.
#[tokio::test]
async fn a_retained_child_moved_to_another_parent_is_skipped_after_the_update_completes() {
    for row in retained_rows() {
        let case = row.case;
        let router = router();

        let settled = created(&router, &row).await;
        let (first, second, child) = published(&settled, case);
        assert_eq!(
            child, row.name,
            "case {case:?}: expected the stack to publish the declared name, got {child:?}"
        );
        assert_eq!(
            children_in(&router, row.child, &first).await,
            vec![row.name.to_string()],
            "case {case:?}: expected the child in the parent it was declared in"
        );

        let before = records_of(&router, case, row.stack, CHILD).await.len();
        let settled = moved(&router, &row).await;
        assert_eq!(
            output_value(&settled, "ChildRef").as_deref(),
            Some(row.name),
            "case {case:?}: expected the replacement to carry the declared name, got {settled}"
        );

        let recorded: Vec<Record> = records_of(&router, case, row.stack, CHILD)
            .await
            .split_off(before);
        // The update ANNOUNCES the replacement rather than opening a delete: nothing is taken
        // down for a resource the attribute keeps.
        assert_eq!(
            recorded.first().map(|record| record.reason.as_str()),
            Some(RESOURCE_REPLACEMENT_IN_PROGRESS),
            "case {case:?}: expected the create-before-delete announcement to open the records, \
             got {recorded:?}"
        );
        assert!(
            recorded
                .iter()
                .all(|record| !record.status.starts_with("CREATE_")
                    && record.reason != RESOURCE_REPLACEMENT_DELETES_FIRST
                    && record.reason != resource_delete_complete(row.name)),
            "case {case:?}: expected none of the delete-first account, got {recorded:?}"
        );
        // ...and the ONE delete-family event is the skip, naming no instance of its own.
        assert_eq!(
            delete_rows(&recorded),
            vec![(resource_status::DELETE_SKIPPED.to_string(), String::new())],
            "case {case:?}: expected exactly one DELETE_SKIPPED naming no instance, got \
             {recorded:?}"
        );
        // ...recorded AFTER the update completed on the instance that replaces the one kept.
        let completed = recorded.iter().position(|record| {
            record.status == resource_status::UPDATE_COMPLETE && record.physical_id == row.name
        });
        let skipped = recorded
            .iter()
            .position(|record| record.status == resource_status::DELETE_SKIPPED);
        assert!(
            completed < skipped && completed.is_some(),
            "case {case:?}: expected the update to complete on {:?} before the skip, got \
             {recorded:?}",
            row.name
        );

        // ...and what the owning services really hold: the replacement in the parent now
        // declared, and the retained child still in the parent it was created in.
        assert_eq!(
            children_in(&router, row.child, &second).await,
            vec![row.name.to_string()],
            "case {case:?}: expected the replacement in the parent now declared"
        );
        assert_eq!(
            children_in(&router, row.child, &first).await,
            vec![row.name.to_string()],
            "case {case:?}: expected the retained child to be left where it was"
        );
    }
}

/// RULE, the boundary: the same move under any OTHER value of the attribute — and under a
/// declaration stating none, the documented default — takes the superseded instance down, which
/// a replacement created under the very identifier that instance holds has to do BEFORE the
/// create: the delete pair is reported ahead of the create's own records and no skip is
/// recorded.
#[tokio::test]
async fn a_moved_child_the_deployed_declaration_does_not_retain_reports_its_delete_first() {
    for row in deleted_rows() {
        let case = row.case;
        let router = router();

        let settled = created(&router, &row).await;
        let (_, _, child) = published(&settled, case);
        assert_eq!(
            child, row.name,
            "case {case:?}: expected the stack to publish the declared name, got {child:?}"
        );

        let before = records_of(&router, case, row.stack, CHILD).await.len();
        moved(&router, &row).await;
        let recorded: Vec<Record> = records_of(&router, case, row.stack, CHILD)
            .await
            .split_off(before);
        assert_eq!(
            delete_rows(&recorded),
            vec![
                (
                    resource_status::DELETE_IN_PROGRESS.to_string(),
                    row.name.to_string()
                ),
                (
                    resource_status::DELETE_COMPLETE.to_string(),
                    row.name.to_string()
                ),
            ],
            "case {case:?}: expected the superseded instance's delete pair, got {recorded:?}"
        );
        let deleted = recorded
            .iter()
            .position(|record| record.status == resource_status::DELETE_COMPLETE);
        let created_at = recorded
            .iter()
            .position(|record| record.status == resource_status::CREATE_IN_PROGRESS);
        assert!(
            deleted < created_at && created_at.is_some(),
            "case {case:?}: expected the delete to be reported before the create, got {recorded:?}"
        );
    }
}
