// SPDX-License-Identifier: CC0-1.0

//! What a stack reports, and what the owning service still holds, when an update REPLACES a
//! child resource the TEMPLATE names by re-pointing it at another parent — end to end over the
//! awsQuery wire with the services that own those children mounted beside CloudFormation.
//!
//! RULE under test: **a replacement that would be created under the very identifier the resource
//! it supersedes holds is announced BEFORE the create and takes nothing down** — the identifier
//! is the one handle CloudFormation addresses a managed resource by, so once the create has run
//! there is no second resource a clean-up delete could be addressed to. The logical resource's
//! own event stream therefore carries the update opening on the instance it has, that instance's
//! DELETE pair with CloudFormation's own account of why it is being deleted and of which
//! instance was deleted, the CREATE pair of the instance replacing it and the update's close —
//! while the physical resource the stack stops recording is RELEASED: it is left in the parent
//! it was created in, with everything written to it, orphaned outside the stack. The stack's own
//! deletion then takes down only the child it tracks.
//!
//! The rows differ along what the rule generalises over: WHICH service owns the child and what a
//! parent is there (an Amazon CloudWatch Logs stream inside its log group, an Amazon Cognito
//! resource server inside its user pool), whether the two parents are the stack's OWN resources
//! or ones that already exist in the owning service, and how the move is submitted — a revised
//! template body, or only a changed `Parameters` value over the stack's own template
//! (`UsePreviousTemplate`). The BOUNDARY is the second test: the same move of a child
//! CloudFormation NAMES, whose replacement carries a fresh name of its own, so none of this
//! account is reported for it and the superseded child really is taken out of the parent it was
//! in.
//!
//! Every expected record is computed from the identifiers the stack itself published, never read
//! back out of the stream being checked.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_delete_complete, resource_status, status, RESOURCE_CREATION_INITIATED,
    RESOURCE_REPLACEMENT_DELETES_FIRST,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_named_replacement::cognito_idp;
use crate::harness::{stack_event_reasons, xml_blocks, REGION};
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, output_value, router, settled_stack, xml_text,
};

/// The logical id every row declares its child under, and the ones the parents it may live in
/// are declared under where the stack declares them itself.
const CHILD: &str = "Child";
const FIRST: &str = "First";
const SECOND: &str = "Second";

/// The parameter key the rows whose parents live outside the stack read the parent from.
const PARENT_PARAMETER: &str = "ParentName";

/// The message a log-stream row writes to its child BEFORE the move, which the former group must
/// still serve afterwards.
const WRITTEN_BEFORE_THE_MOVE: &str = "written before the move";

/// The name of the sibling stream a log-stream row puts in the former group itself, which no
/// deployment of the stack declares: it is untouched throughout, which is what tells a group
/// emptied by a delete apart from one the move simply left behind.
const UNRELATED_SIBLING: &str = "unrelated";

/// Which child a row declares, which decides the parents it lives in and the wire its reads are
/// taken over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    /// `AWS::Logs::LogStream`, whose `LogStreamName` identifies it inside its log group —
    /// `CreateLogStream`, `DeleteLogStream` and `PutLogEvents` each take `logGroupName` beside
    /// it.
    LogStream,
    /// `AWS::Cognito::UserPoolResourceServer`, whose `Identifier` identifies it inside its user
    /// pool — every `cognito-idp` call on one takes the `UserPoolId` beside it.
    ResourceServer,
}

/// Where the two parents of a row come from, which also decides how its move is submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parents {
    /// The stack declares both parents itself, and the move is a revised TEMPLATE BODY that
    /// points the child at the other one.
    DeclaredByTheStack,
    /// Both parents already exist in the owning service, and the move is a changed `Parameters`
    /// value over the stack's own template (`UsePreviousTemplate`).
    AlreadyInTheOwningService,
}

/// One row: the child, where its parents come from, and the name the template states for it —
/// which is the child's physical resource id, and so the identifier its replacement is created
/// under.
struct Row {
    case: &'static str,
    stack: &'static str,
    child: Child,
    parents: Parents,
    name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a log stream the template names, moved between the stack's own log groups",
            stack: "released-child-stream-declared",
            child: Child::LogStream,
            parents: Parents::DeclaredByTheStack,
            name: "released-child-declared-stream",
        },
        Row {
            // The recorded shape: the groups are the client's own and the update changes only
            // the parameter the child reads its group from.
            case: "a log stream the template names, moved by a parameter between groups outside \
                   the stack",
            stack: "released-child-stream-parameter",
            child: Child::LogStream,
            parents: Parents::AlreadyInTheOwningService,
            name: "released-child-parameter-stream",
        },
        Row {
            case: "a resource server the template names, moved between the stack's own user pools",
            stack: "released-child-resource-server",
            child: Child::ResourceServer,
            parents: Parents::DeclaredByTheStack,
            name: "https://billing.released-child.example.com",
        },
    ]
}

/// One recorded event of one logical resource, read off the three members a replacement's account
/// of itself is carried on: `StackEvent$ResourceStatus`, `ResourceStatusReason` ("success/failure
/// message associated with the resource") and `PhysicalResourceId` ("the name or unique
/// identifier associated with the physical instance of the resource").
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    status: String,
    reason: String,
    physical_id: String,
}

impl Record {
    fn of(status: &str, reason: &str, physical_id: &str) -> Self {
        Self {
            status: status.to_string(),
            reason: reason.to_string(),
            physical_id: physical_id.to_string(),
        }
    }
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

/// The properties a row's child declares: the parent it lives in, and the name where the row
/// states one.
fn child_properties(row_child: Child, parent: Value, name: Option<&str>) -> Value {
    let mut properties = match row_child {
        Child::LogStream => json!({ "LogGroupName": parent }),
        Child::ResourceServer => json!({
            "UserPoolId": parent,
            "Name": "billing api",
            "Scopes": [{"ScopeName": "invoices.read", "ScopeDescription": "read invoices"}],
        }),
    };
    if let Some(name) = name {
        let member = match row_child {
            Child::LogStream => "LogStreamName",
            Child::ResourceServer => "Identifier",
        };
        properties[member] = json!(name);
    }
    properties
}

/// The two parents a row declares itself, under [`FIRST`] and [`SECOND`].
fn declared_parents(child: Child, stack: &str) -> Value {
    match child {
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

/// The template a row deploys.
///
/// A row whose parents the STACK declares carries both of them and points the child at
/// `declared_parent`; one whose parents are already in the owning service declares the child
/// alone and reads its parent from the stack's own parameter.
fn template(row: &Row, declared_parent: &str, name: Option<&str>) -> String {
    match row.parents {
        Parents::DeclaredByTheStack => {
            let mut resources = declared_parents(row.child, row.stack);
            resources[CHILD] = json!({
                "Type": child_type(row.child),
                "Properties": child_properties(row.child, json!({"Ref": declared_parent}), name),
            });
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
        Parents::AlreadyInTheOwningService => json!({
            "Parameters": {PARENT_PARAMETER: {"Type": "String"}},
            "Resources": {
                CHILD: {
                    "Type": child_type(row.child),
                    "Properties": child_properties(
                        row.child,
                        json!({"Ref": PARENT_PARAMETER}),
                        name,
                    ),
                },
            },
            "Outputs": {"ChildRef": {"Value": {"Ref": CHILD}}},
        })
        .to_string(),
    }
}

/// The resource type a child of this kind is declared under.
fn child_type(child: Child) -> &'static str {
    match child {
        Child::LogStream => "AWS::Logs::LogStream",
        Child::ResourceServer => "AWS::Cognito::UserPoolResourceServer",
    }
}

/// The names of every child of this kind the owning service holds in `parent`, as that service's
/// own read of one parent's children reports them.
async fn children_in(router: &MultiServiceRouter, child: Child, parent: &str) -> Vec<String> {
    let (operation, request, listed, reported) = match child {
        Child::LogStream => (
            "DescribeLogStreams",
            json!({"logGroupName": parent}),
            "logStreams",
            "logStreamName",
        ),
        Child::ResourceServer => (
            "ListResourceServers",
            json!({"UserPoolId": parent, "MaxResults": 50}),
            "ResourceServers",
            "Identifier",
        ),
    };
    let (code, answered) = match child {
        Child::LogStream => logs(router, operation, &request).await,
        Child::ResourceServer => cognito_idp(router, operation, &request).await,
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

/// Wall-clock milliseconds, the unit every Amazon CloudWatch Logs timestamp member carries: an
/// event is admitted against a clock-relative ingestion window, so one written here is stamped
/// from the clock.
fn now_ms() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("the epoch milliseconds fit in an i64")
}

/// The messages Amazon CloudWatch Logs serves for the stream `stream` of the group `group`.
async fn messages_in(router: &MultiServiceRouter, group: &str, stream: &str) -> Vec<String> {
    let (code, answered) = logs(
        router,
        "GetLogEvents",
        &json!({"logGroupName": group, "logStreamName": stream}),
    )
    .await;
    if code != 200 {
        return Vec::new();
    }
    answered
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event.get("message").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Deploy `template` as `stack` with `parameters`, wait for the create to settle and assert it
/// completed.
async fn created(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    body: &str,
    parameters: &[(String, String)],
) -> String {
    let (code, answered) = create_stack(router, stack, body, parameters).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to answer 200, got {code} {answered}"
    );
    let settled = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {settled} (reasons {:?})",
        stack_event_reasons(router, REGION, stack).await
    );
    settled
}

/// Submit `members` as an `UpdateStack` over `stack`, wait for it to settle and assert it
/// completed.
async fn updated(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    members: &[(String, String)],
) -> String {
    let (code, answered) = call(router, "UpdateStack", members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to answer 200, got {code} {answered}"
    );
    let settled = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "case {case:?}: expected the move to complete, got {settled} (reasons {:?})",
        stack_event_reasons(router, REGION, stack).await
    );
    settled
}

/// The members the move of one row is submitted with: a revised template body, or the stack's own
/// template with the parent parameter changed.
fn move_members(row: &Row, name: Option<&str>, second_parent: &str) -> Vec<(String, String)> {
    let mut members = vec![member("StackName", row.stack)];
    match row.parents {
        Parents::DeclaredByTheStack => members.push(member(
            "TemplateBody",
            &template(row, SECOND, name),
        )),
        Parents::AlreadyInTheOwningService => {
            members.push(member("UsePreviousTemplate", "true"));
            members.push(member("Parameters.member.1.ParameterKey", PARENT_PARAMETER));
            members.push(member("Parameters.member.1.ParameterValue", second_parent));
        }
    }
    members
}

/// The parents a row is deployed against: the two identifiers the child may live in, and the
/// `Parameters` the create carries.
///
/// A row whose parents are already in the owning service has them CREATED here, through that
/// service's own API, exactly as a client holding its own log groups does.
async fn parents_of(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
) -> (String, String, Vec<(String, String)>) {
    match row.parents {
        Parents::DeclaredByTheStack => (String::new(), String::new(), Vec::new()),
        Parents::AlreadyInTheOwningService => {
            let first = format!("{}-first", row.stack);
            let second = format!("{}-second", row.stack);
            for group in [&first, &second] {
                let (code, answered) =
                    logs(router, "CreateLogGroup", &json!({"logGroupName": group})).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected CreateLogGroup({group}) to answer 200, got {code} \
                     {answered}"
                );
            }
            let parameters = vec![
                member("Parameters.member.1.ParameterKey", PARENT_PARAMETER),
                member("Parameters.member.1.ParameterValue", &first),
            ];
            (first, second, parameters)
        }
    }
}

#[tokio::test]
async fn a_moved_child_the_template_names_announces_its_delete_and_is_released_where_it_was() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (mut first, mut second, parameters) = parents_of(&router, case, &row).await;

        let settled = created(
            &router,
            case,
            row.stack,
            &template(&row, FIRST, Some(row.name)),
            &parameters,
        )
        .await;
        if row.parents == Parents::DeclaredByTheStack {
            first = output_value(&settled, "FirstRef").unwrap_or_default();
            second = output_value(&settled, "SecondRef").unwrap_or_default();
        }
        assert_eq!(
            output_value(&settled, "ChildRef").as_deref(),
            Some(row.name),
            "case {case:?}: expected the stack to publish the declared name, got {settled}"
        );
        assert!(
            !first.is_empty() && !second.is_empty(),
            "case {case:?}: expected both parents to be identified, got {first:?} and {second:?}"
        );
        assert_eq!(
            children_in(&router, row.child, &first).await,
            vec![row.name.to_string()],
            "case {case:?}: expected the child in the parent it was declared in"
        );

        // What a client puts INTO the child before the move, which the parent it is left in must
        // still serve afterwards — beside a sibling of the client's own that no deployment of
        // this stack declares.
        if row.child == Child::LogStream {
            for (group, stream, message) in [
                (&first, UNRELATED_SIBLING, "a sibling's own line"),
                (&first, row.name, WRITTEN_BEFORE_THE_MOVE),
            ] {
                if stream == UNRELATED_SIBLING {
                    let (code, answered) = logs(
                        &router,
                        "CreateLogStream",
                        &json!({"logGroupName": group, "logStreamName": stream}),
                    )
                    .await;
                    assert_eq!(
                        code, 200,
                        "case {case:?}: expected CreateLogStream({stream}) to answer 200, got \
                         {code} {answered}"
                    );
                }
                let (code, answered) = logs(
                    &router,
                    "PutLogEvents",
                    &json!({
                        "logGroupName": group,
                        "logStreamName": stream,
                        "logEvents": [{"timestamp": now_ms(), "message": message}],
                    }),
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected PutLogEvents({stream}) to answer 200, got {code} \
                     {answered}"
                );
            }
        }

        let before = records_of(&router, case, row.stack, CHILD).await.len();
        let settled = updated(
            &router,
            case,
            row.stack,
            &move_members(&row, Some(row.name), &second),
        )
        .await;
        assert_eq!(
            output_value(&settled, "ChildRef").as_deref(),
            Some(row.name),
            "case {case:?}: expected the replacement to carry the declared name, got {settled}"
        );

        // The account the stack gives of the replacement: the update opening on the instance it
        // had, that instance's delete pair, the create of the instance replacing it, and the
        // update's close. Both instances carry the one identifier the template states.
        let recorded: Vec<Record> = records_of(&router, case, row.stack, CHILD)
            .await
            .split_off(before);
        let expected = vec![
            Record::of(resource_status::UPDATE_IN_PROGRESS, "", row.name),
            Record::of(
                resource_status::DELETE_IN_PROGRESS,
                RESOURCE_REPLACEMENT_DELETES_FIRST,
                row.name,
            ),
            Record::of(
                resource_status::DELETE_COMPLETE,
                &resource_delete_complete(row.name),
                row.name,
            ),
            Record::of(
                resource_status::CREATE_IN_PROGRESS,
                RESOURCE_CREATION_INITIATED,
                row.name,
            ),
            Record::of(resource_status::CREATE_COMPLETE, "", row.name),
            Record::of(resource_status::UPDATE_COMPLETE, "", row.name),
        ];
        assert_eq!(
            recorded, expected,
            "case {case:?}: expected the records of a replacement that keeps the identifier, got \
             {recorded:?}"
        );

        // ...and what the owning service really holds: the replacement in the parent now
        // declared, and the child the stack RELEASED still in the parent it was created in, with
        // what was written to it before the move.
        assert_eq!(
            children_in(&router, row.child, &second).await,
            vec![row.name.to_string()],
            "case {case:?}: expected the replacement in the parent now declared"
        );
        let mut left_behind = vec![row.name.to_string()];
        if row.child == Child::LogStream {
            left_behind.push(UNRELATED_SIBLING.to_string());
            left_behind.sort();
            assert_eq!(
                messages_in(&router, &first, row.name).await,
                vec![WRITTEN_BEFORE_THE_MOVE.to_string()],
                "case {case:?}: expected the released child to still serve what was written to it"
            );
        }
        assert_eq!(
            children_in(&router, row.child, &first).await,
            left_behind,
            "case {case:?}: expected the released child to be left where it was"
        );

        // The stack's own deletion takes down the child it TRACKS, which is the one in the parent
        // now declared; the released one is no longer the stack's to delete.
        let (code, answered) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DeleteStack to answer 200, got {code} {answered}"
        );
        settled_stack(&router, case, row.stack).await;
        assert!(
            children_in(&router, row.child, &second).await.is_empty(),
            "case {case:?}: expected the deletion to take down the child the stack tracked, the \
             parent now declared holds {:?}",
            children_in(&router, row.child, &second).await
        );
        if row.parents == Parents::AlreadyInTheOwningService {
            // The parents are the client's own here, so the group the child was left in is still
            // there to read it out of.
            assert_eq!(
                children_in(&router, row.child, &first).await,
                left_behind,
                "case {case:?}: expected the released child to survive the stack's deletion"
            );
        }
    }
}

/// RULE, the boundary: a child CloudFormation NAMES is replaced by an instance of its own — the
/// rename pass gives it a fresh generated name — so the replacement is create-before-delete and
/// none of the account above is reported for it: no `CREATE_*` record of its own, neither of the
/// delete-first reasons, and the superseded child is really taken out of the parent it was in.
#[tokio::test]
async fn a_moved_child_cloudformation_names_is_taken_out_of_the_parent_it_was_in() {
    let case = "a log stream CloudFormation named, moved to another log group";
    let stack = "released-child-generated-stream";
    let row = Row {
        case,
        stack,
        child: Child::LogStream,
        parents: Parents::DeclaredByTheStack,
        name: "",
    };
    let router = router();

    let settled = created(&router, case, stack, &template(&row, FIRST, None), &[]).await;
    let first = output_value(&settled, "FirstRef").unwrap_or_default();
    let second = output_value(&settled, "SecondRef").unwrap_or_default();
    let replaced = output_value(&settled, "ChildRef").unwrap_or_default();
    assert!(
        !replaced.is_empty(),
        "case {case:?}: expected the stack to publish the generated name, got {settled}"
    );
    assert_eq!(
        children_in(&router, row.child, &first).await,
        vec![replaced.clone()],
        "case {case:?}: expected the child in the group it was declared in"
    );

    let before = records_of(&router, case, stack, CHILD).await.len();
    let settled = updated(&router, case, stack, &move_members(&row, None, &second)).await;
    let replacement = output_value(&settled, "ChildRef").unwrap_or_default();
    assert_ne!(
        replacement, replaced,
        "case {case:?}: expected the replacement to carry a generated name of its own, both are \
         {replacement:?}"
    );

    let recorded: Vec<Record> = records_of(&router, case, stack, CHILD)
        .await
        .split_off(before);
    assert!(
        recorded
            .iter()
            .all(|record| !record.status.starts_with("CREATE_")),
        "case {case:?}: expected a create-before-delete replacement to be reported as the \
         update's own records, got {recorded:?}"
    );
    assert!(
        recorded
            .iter()
            .all(|record| record.reason != RESOURCE_REPLACEMENT_DELETES_FIRST
                && record.reason != resource_delete_complete(&replaced)),
        "case {case:?}: expected none of the delete-first reasons, got {recorded:?}"
    );
    assert_eq!(
        children_in(&router, row.child, &second).await,
        vec![replacement],
        "case {case:?}: expected the replacement in the group now declared"
    );
    assert!(
        children_in(&router, row.child, &first).await.is_empty(),
        "case {case:?}: expected the superseded child to be taken out of the group it was in, it \
         holds {:?}",
        children_in(&router, row.child, &first).await
    );
}
