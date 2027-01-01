// SPDX-License-Identifier: CC0-1.0

//! The children of an Amazon Cognito USER POOL a CloudFormation stack declares: the users it
//! seeds the pool with, and what CloudFormation does with a child whose name the pool already
//! holds.
//!
//! The rules under test:
//!
//! * **a resource of a type this emulator provisions is created in the service that OWNS it,
//!   through that service's own public API** — an `AWS::Cognito::UserPoolUser` through
//!   `AdminCreateUser` — so a stack that reports `CREATE_COMPLETE` leaves
//!   `cognito-idp AdminGetUser(UserPoolId, Username)` resolving the account the template
//!   declared, and the stack's own deletion takes it away again;
//! * **CloudFormation's pre-deployment existence check reads a candidate back from the owning
//!   service by the WHOLE identity that service addresses it with** — for a child of a user
//!   pool, the pool its declaration names beside the child's own name — so a name held
//!   outside CloudFormation fails that check: the stack ends `ROLLBACK_COMPLETE` with its own
//!   `CREATE_FAILED` event carrying the aggregate validation summary, the per-error detail is
//!   the one `DescribeEvents` `VALIDATION_ERROR` result naming `NAME_CONFLICT_VALIDATION` and
//!   the identifier a client names such a resource by (`<UserPoolId>|<name>`), and NOTHING is
//!   provisioned;
//! * **a name one of the Region's own live stacks manages is left to the deployment only where
//!   the owning service answers a name in use as an ALREADY-EXISTS refusal** — Amazon
//!   Cognito's `CreateResourceServer` models none, so a second stack asking for an identifier
//!   the first stack's resource server holds is stopped at the validation stage instead;
//! * **a resource-handler failure quotes the owning service's own message TOGETHER with the
//!   diagnostic that service's SDK appends to it** — `(Service: CognitoIdentityProvider,
//!   Status Code: …, Request ID: …) (SDK Attempt Count: …)` — inside CloudFormation's
//!   `Resource handler returned message: "…" (RequestToken: …, HandlerErrorCode: …)` wrapper;
//! * **drift detection covers the resource types CloudFormation publishes support for and no
//!   others**, so a stack whose resource server and user were both deleted out of band
//!   reports the resource server as `DELETED` and no drift entry at all for the user or for
//!   the pool that held them.
//!
//! Two crates have to agree for any of that to hold (CloudFormation makes the calls, Amazon
//! Cognito user pools serves them), and this crate's own harness mounts exactly those two on
//! ONE engine beside the rest of the owning services, the same assembly
//! `core/router/src/lib.rs` makes — so the suite reads here what it read in
//! `core/router/tests/all/cloudformation_cognito_user_pool_children.rs`, where it used to
//! live. It moved because that target links every service crate and every suite beside it and
//! had reached the size the x86-64 release links under; a suite needing only services this
//! crate's harness already carries costs that binary the most and buys it nothing.
//!
//! The rows differ along what each rule generalises over: for the user, whether the pool is
//! one a client already had or one the SAME stack creates, which of the type's properties the
//! declaration carries and whether the user's name is a literal or a template parameter; for
//! the existence check, WHICH child of the pool is contested (a group, a resource server, a
//! user), each named by its own property.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

use crate::harness::{call_in, member, router, xml_blocks, xml_text, xml_texts};
use crate::stack_lifecycle::output_value;

/// How long a stack operation is given to leave `*_IN_PROGRESS`.
///
/// The wait below is on the CONDITION — it looks again until the stack has settled — so this
/// is only the point at which nothing settled it at all. Generous, so a loaded host cannot
/// decide the outcome; nothing here is asserted about elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long between two looks at a stack that has not settled yet.
const SETTLE_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses a stack reaches in these cases, as `DescribeStacks` and the stack's own
/// events report them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The validation CloudFormation names for the check that a resource an operation would
/// create does not already exist, and the `EventType` its result is reported under. Source:
/// `service-com-amazonaws-cloudformation-cloudformation`'s `state::early_validation`.
const NAME_CONFLICT_VALIDATION: &str = "NAME_CONFLICT_VALIDATION";
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation that failed, and
/// `OperationEvent$ValidationFailureMode` for one whose failure stops the operation, from the
/// model's own enums.
const VALIDATION_STATUS_FAILED: &str = "FAILED";
const VALIDATION_FAILURE_MODE_FAIL: &str = "FAIL";

/// `StackEvent$DetailedStatus` for an operation a pre-deployment validation failed.
const DETAILED_STATUS_VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// The logical ids the contested declaration and the uncontested one beside it are declared
/// at: nothing is asked of any owning service once the validation stage fails, so the sibling
/// is not created either.
const CONTESTED: &str = "Contested";
const SIBLING: &str = "Sibling";

/// The SDK name Amazon Cognito user pools' own client reports the service under, which the
/// diagnostic a resource handler quotes names it by.
const COGNITO_SDK_NAME: &str = "CognitoIdentityProvider";

/// CloudFormation's own sentence for a resource it cannot create because one already exists
/// under the identifier the declaration asked for: fixed text around the declared type and
/// that identifier. Source: `state::early_validation::already_exists`.
fn already_exists(resource_type: &str, identifier: &str) -> String {
    format!("Resource of type '{resource_type}' with identifier '{identifier}' already exists.")
}

/// What the STACK reports for a failure of ANY of CloudFormation's pre-deployment
/// validations: the count of errors the stage collected and where each one's detail is read.
/// All fixed text apart from that count. Source:
/// `state::early_validation::validation_failure_summary`.
fn validation_summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// The path into the submitted template a validation about ONE RESOURCE was applied at.
/// Source: `state::early_validation::resource_path`.
fn resource_path(logical_id: &str) -> String {
    format!("/Resources/{logical_id}")
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`, through the
/// one calling convention this crate's suites share (`harness::call_in`).
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let members: Vec<(String, String)> = members
        .iter()
        .map(|(key, value)| member(key, value))
        .collect();
    call_in(router, region, action, &members).await
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one Amazon Cognito user-pools operation over its awsJson1_1 wire, signed for
/// `region`.
async fn cognito(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization("cognito-idp", region))
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one Amazon Cognito operation, requiring success, and answer its body.
async fn cognito_ok(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = cognito(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with body {answered}"
    );
    answered
}

/// A user pool a CLIENT created, as that service minted its id — the pool a stack's children
/// are declared in, exactly as a caller would hand it to a template.
async fn client_user_pool(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    name: &str,
) -> String {
    cognito_ok(
        router,
        region,
        case,
        "CreateUserPool",
        &json!({ "PoolName": name }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no minted UserPool.Id for {name:?}"))
        .to_string()
}

/// The `DescribeStacks` answer for `stack` once its operation has left `*_IN_PROGRESS`, or a
/// panic when nothing settled it inside [`SETTLE_DEADLINE`].
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks({stack}), got {status} with \
             body {described}"
        );
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {stack} was still {reached:?} after {SETTLE_DEADLINE:?}, so nothing \
             settled it: {described}"
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }
}

/// `CreateStack` with `template` and `parameters`, each parameter as the key/value pair the
/// awsQuery wire carries it in.
async fn create_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    template: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let mut members: Vec<(String, String)> = vec![
        ("StackName".to_string(), stack.to_string()),
        ("TemplateBody".to_string(), template.to_string()),
    ];
    for (index, (key, value)) in parameters.iter().enumerate() {
        let at = index + 1;
        members.push((
            format!("Parameters.member.{at}.ParameterKey"),
            (*key).to_string(),
        ));
        members.push((
            format!("Parameters.member.{at}.ParameterValue"),
            (*value).to_string(),
        ));
    }
    call_in(router, region, "CreateStack", &members).await
}

/// One stack event, as a client reads it off `DescribeStackEvents`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StackEvent {
    logical_id: String,
    status: String,
    detailed_status: String,
    reason: String,
}

/// Every event `DescribeStackEvents` reports for `stack`, newest first.
async fn stack_events(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> Vec<StackEvent> {
    let (status, body) =
        cloudformation(router, region, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents({stack}), got {status} with \
         body {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|event| StackEvent {
            logical_id: text(event, "LogicalResourceId"),
            status: text(event, "ResourceStatus"),
            detailed_status: text(event, "DetailedStatus"),
            reason: text(event, "ResourceStatusReason"),
        })
        .collect()
}

/// The text of one element of an answer, with the entities the XML serializer escaped decoded
/// back — so a reason quoting an identifier compares as the service wrote it.
fn text(xml: &str, tag: &str) -> String {
    xml_texts(xml, tag).into_iter().next().unwrap_or_default()
}

/// One validation RESULT, as a client reads it off `DescribeEvents`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ValidationResult {
    logical_id: String,
    resource_type: String,
    physical_id: String,
    event_type: String,
    name: String,
    status: String,
    failure_mode: String,
    reason: String,
    path: String,
}

/// The validation results `DescribeEvents` reports for `stack`: one per operation event that
/// carries a `ValidationName`.
async fn validation_results(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> Vec<ValidationResult> {
    let (status, body) =
        cloudformation(router, region, "DescribeEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeEvents({stack}), got {status} with body \
         {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| ValidationResult {
            logical_id: text(event, "LogicalResourceId"),
            resource_type: text(event, "ResourceType"),
            physical_id: text(event, "PhysicalResourceId"),
            event_type: text(event, "EventType"),
            name: text(event, "ValidationName"),
            status: text(event, "ValidationStatus"),
            failure_mode: text(event, "ValidationFailureMode"),
            reason: text(event, "ValidationStatusReason"),
            path: text(event, "ValidationPath"),
        })
        .collect()
}

/// The logical ids `ListStackResources` reports for `stack`, sorted.
async fn listed_resources(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let (status, body) =
        cloudformation(router, region, "ListStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListStackResources({stack}), got {status} with \
         body {body}"
    );
    let mut listed = xml_texts(&body, "LogicalResourceId");
    listed.sort();
    listed
}

/// One row of the user table: the template a stack deploys, and what the rule says the user it
/// declares must then be.
struct UserRow {
    case: &'static str,
    /// The Region the row deploys in, which is the Region the pool and the user live in.
    region: &'static str,
    stack: &'static str,
    /// Whether the pool is one the SAME stack creates (`true`) or one a client already had.
    pool_from_the_stack: bool,
    /// The template body, around the pool id a client's own pool carries (empty for a row
    /// whose stack creates the pool).
    template: fn(&str) -> String,
    /// The `Parameters` the row's `CreateStack` carries beyond the pool.
    parameters: &'static [(&'static str, &'static str)],
    /// The user name the declaration resolves to, which is the resource's physical id.
    username: &'static str,
    /// The user attributes the declaration states, each of which the account must report.
    attributes: &'static [(&'static str, &'static str)],
}

const USER_ROWS: &[UserRow] = &[
    UserRow {
        case: "a user in a pool a client already had, named by a literal",
        region: "us-east-1",
        stack: "cognito-user-literal",
        pool_from_the_stack: false,
        template: |pool| {
            json!({
                "Resources": {
                    "User": {
                        "Type": "AWS::Cognito::UserPoolUser",
                        "Properties": {
                            "UserPoolId": pool,
                            "Username": "ada",
                        },
                    },
                },
                "Outputs": {
                    "PoolId": { "Value": pool },
                    "UserRef": { "Value": { "Ref": "User" } },
                },
            })
            .to_string()
        },
        parameters: &[],
        username: "ada",
        attributes: &[],
    },
    UserRow {
        case: "a user in the pool the same stack creates, beside a resource server, with \
               attributes and a delivery medium",
        region: "us-west-2",
        stack: "cognito-user-own-pool",
        pool_from_the_stack: true,
        template: |_| {
            json!({
                "Resources": {
                    "Pool": {
                        "Type": "AWS::Cognito::UserPool",
                        "Properties": { "UserPoolName": "seeded-pool" },
                    },
                    "Api": {
                        "Type": "AWS::Cognito::UserPoolResourceServer",
                        "Properties": {
                            "UserPoolId": { "Ref": "Pool" },
                            "Identifier": "https://api.example.com",
                            "Name": "example api",
                        },
                    },
                    "User": {
                        "Type": "AWS::Cognito::UserPoolUser",
                        "Properties": {
                            "UserPoolId": { "Ref": "Pool" },
                            "Username": "grace",
                            "DesiredDeliveryMediums": ["EMAIL"],
                            "UserAttributes": [
                                { "Name": "email", "Value": "grace@example.com" },
                                { "Name": "given_name", "Value": "Grace" },
                            ],
                        },
                    },
                },
                "Outputs": {
                    "PoolId": { "Value": { "Ref": "Pool" } },
                    "UserRef": { "Value": { "Ref": "User" } },
                },
            })
            .to_string()
        },
        parameters: &[],
        username: "grace",
        attributes: &[
            ("email", "grace@example.com"),
            ("given_name", "Grace"),
        ],
    },
    UserRow {
        case: "a user whose name and pool both reach the resource through template parameters, \
               with the invitation suppressed",
        region: "eu-west-1",
        stack: "cognito-user-parameters",
        pool_from_the_stack: false,
        template: |_| {
            [
                "Parameters:",
                "  PoolId:",
                "    Type: String",
                "  Who:",
                "    Type: String",
                "Resources:",
                "  User:",
                "    Type: AWS::Cognito::UserPoolUser",
                "    Properties:",
                "      UserPoolId: !Ref PoolId",
                "      Username: !Ref Who",
                "      MessageAction: SUPPRESS",
                "Outputs:",
                "  PoolId:",
                "    Value: !Ref PoolId",
                "  UserRef:",
                "    Value: !Ref User",
                "",
            ]
            .join("\n")
        },
        parameters: &[("Who", "linus")],
        username: "linus",
        attributes: &[],
    },
];

/// Every row: the user the stack declares really exists in the pool, under the name the
/// template states, and the stack's own deletion takes it away again.
#[tokio::test]
async fn a_declared_user_is_created_in_the_pool_and_read_back() {
    for row in USER_ROWS {
        let case = row.case;
        let region = row.region;
        let router = router();
        let client_pool = if row.pool_from_the_stack {
            String::new()
        } else {
            client_user_pool(&router, region, case, "user-host-pool").await
        };

        let template = (row.template)(&client_pool);
        let mut parameters: Vec<(&str, &str)> = Vec::new();
        if !row.pool_from_the_stack && template.contains("PoolId:") {
            parameters.push(("PoolId", client_pool.as_str()));
        }
        parameters.extend_from_slice(row.parameters);
        let (status, created) =
            create_stack(&router, region, row.stack, &template, &parameters).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} with body {created}"
        );
        let settled = settled_stack(&router, region, case, row.stack).await;
        let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the stack to settle {CREATE_COMPLETE}, got {reached:?} in \
             {settled}"
        );

        // The pool the user was created in, and the identifier the stack publishes for the
        // user: both read off the stack's own outputs rather than assumed.
        let pool = output_value(&settled, "PoolId")
            .unwrap_or_else(|| panic!("case {case:?}: no PoolId output in {settled}"));
        assert_eq!(
            output_value(&settled, "UserRef").as_deref(),
            Some(row.username),
            "case {case:?}: expected Ref of the user to be the declared name {:?}, got {:?}",
            row.username,
            output_value(&settled, "UserRef")
        );

        // ...and Amazon Cognito itself resolves the pair to the account the template
        // declared — the positive control the whole rule is about.
        let read = cognito_ok(
            &router,
            region,
            case,
            "AdminGetUser",
            &json!({ "UserPoolId": &pool, "Username": row.username }),
        )
        .await;
        assert_eq!(
            read.get("Username").and_then(Value::as_str),
            Some(row.username),
            "case {case:?}: expected AdminGetUser to report the name {:?}, got {read}",
            row.username
        );
        let reported: Vec<(String, String)> = read
            .get("UserAttributes")
            .and_then(Value::as_array)
            .map(|attributes| {
                attributes
                    .iter()
                    .filter_map(|attribute| {
                        Some((
                            attribute.get("Name")?.as_str()?.to_string(),
                            attribute.get("Value")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (name, value) in row.attributes {
            assert!(
                reported
                    .iter()
                    .any(|(held, carried)| held == name && carried == value),
                "case {case:?}: expected the account to carry {name}={value:?}, got {reported:?}"
            );
        }

        // Deleting the stack deletes the user Amazon Cognito holds for it.
        let (status, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, gone) = cognito(
            &router,
            region,
            "AdminGetUser",
            &json!({ "UserPoolId": &pool, "Username": row.username }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected AdminGetUser to refuse once the stack deleted the user, \
             got {status} with body {gone}"
        );
        // The user is gone — reported as the account not being there, or, for a stack that
        // owns the POOL as well, as the pool that held it not being there.
        let expected_code = if row.pool_from_the_stack {
            "ResourceNotFoundException"
        } else {
            "UserNotFoundException"
        };
        assert!(
            gone.get("__type")
                .and_then(Value::as_str)
                .is_some_and(|code| code.ends_with(expected_code)),
            "case {case:?}: expected {expected_code} once the user was deleted, got {gone}"
        );
    }
}

/// One row of the existence-check table: which child of the pool is contested, and how it is
/// created out of band and read back.
struct ChildRow {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    /// The property the declaration names the child in, and the names the two declarations
    /// carry: the contested one (which a client already created) and the free one beside it.
    name_property: &'static str,
    contested: &'static str,
    sibling: &'static str,
    /// The operation a CLIENT creates such a child with, and the one that reads one back.
    create_operation: &'static str,
    read_operation: &'static str,
    /// The further members both of those calls take beyond the pool and the name.
    extra_members: &'static [(&'static str, &'static str)],
}

const CHILD_ROWS: &[ChildRow] = &[
    ChildRow {
        case: "a group name the pool already holds",
        region: "eu-central-1",
        stack: "cognito-group-conflict",
        resource_type: "AWS::Cognito::UserPoolGroup",
        name_property: "GroupName",
        contested: "already-there",
        sibling: "free-name",
        create_operation: "CreateGroup",
        read_operation: "GetGroup",
        extra_members: &[],
    },
    ChildRow {
        case: "a resource server identifier the pool already holds",
        region: "us-east-2",
        stack: "cognito-resource-server-conflict",
        resource_type: "AWS::Cognito::UserPoolResourceServer",
        name_property: "Identifier",
        contested: "https://taken.example.com",
        sibling: "https://free.example.com",
        create_operation: "CreateResourceServer",
        read_operation: "DescribeResourceServer",
        extra_members: &[("Name", "an api")],
    },
    ChildRow {
        case: "a user name the pool already holds",
        region: "ap-southeast-2",
        stack: "cognito-user-conflict",
        resource_type: "AWS::Cognito::UserPoolUser",
        name_property: "Username",
        contested: "ada",
        sibling: "grace",
        create_operation: "AdminCreateUser",
        read_operation: "AdminGetUser",
        extra_members: &[],
    },
];

/// The request a client's own create or read of such a child carries: the pool, the child's
/// name under the property the API spells it with, and whatever else that call takes.
fn child_request(row: &ChildRow, pool: &str, name: &str, with_extras: bool) -> Value {
    let mut request = serde_json::Map::new();
    request.insert("UserPoolId".to_string(), Value::String(pool.to_string()));
    request.insert(
        row.name_property.to_string(),
        Value::String(name.to_string()),
    );
    if with_extras {
        for (member, value) in row.extra_members {
            request.insert((*member).to_string(), Value::String((*value).to_string()));
        }
    }
    Value::Object(request)
}

/// Whether Amazon Cognito holds such a child of `pool` under `name`, read through that
/// service's OWN wire — the only place the answer lives.
async fn child_is_held(
    router: &MultiServiceRouter,
    row: &ChildRow,
    pool: &str,
    name: &str,
) -> bool {
    let (status, _) = cognito(
        router,
        row.region,
        row.read_operation,
        &child_request(row, pool, name, false),
    )
    .await;
    status == 200
}

/// One template declaring the contested child beside an uncontested one of the same type.
fn child_template(row: &ChildRow, pool: &str) -> String {
    let declaration = |name: &str| {
        let mut properties = serde_json::Map::new();
        properties.insert("UserPoolId".to_string(), Value::String(pool.to_string()));
        properties.insert(
            row.name_property.to_string(),
            Value::String(name.to_string()),
        );
        for (member, value) in row.extra_members {
            properties.insert((*member).to_string(), Value::String((*value).to_string()));
        }
        json!({ "Type": row.resource_type, "Properties": Value::Object(properties) })
    };
    json!({
        "Resources": {
            CONTESTED: declaration(row.contested),
            SIBLING: declaration(row.sibling),
        },
    })
    .to_string()
}

/// Every row: a child whose name the pool already holds fails CloudFormation's own
/// pre-deployment existence check, which is reported as the validation it is and provisions
/// nothing.
#[tokio::test]
async fn a_child_name_the_pool_already_holds_fails_the_pre_provision_validation() {
    for row in CHILD_ROWS {
        let case = row.case;
        let region = row.region;
        let router = router();
        let pool = client_user_pool(&router, region, case, "conflict-host-pool").await;

        // The child a CLIENT created, outside CloudFormation: what the check establishes is a
        // name held where no record of CloudFormation's own could report it.
        cognito_ok(
            &router,
            region,
            case,
            row.create_operation,
            &child_request(row, &pool, row.contested, true),
        )
        .await;

        let (status, created) = create_stack(
            &router,
            region,
            row.stack,
            &child_template(row, &pool),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {status} with body {created}"
        );
        let settled = settled_stack(&router, region, case, row.stack).await;
        let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached, ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused create to settle {ROLLBACK_COMPLETE}, got \
             {reached:?} in {settled}"
        );

        // The stack's own failure event carries the aggregate sentence beside the detailed
        // status the model gives a validation failure.
        let aggregate = validation_summary(1);
        let recorded = stack_events(&router, region, case, row.stack).await;
        let on_the_stack: Vec<&StackEvent> = recorded
            .iter()
            .filter(|event| event.logical_id == row.stack && event.status == CREATE_FAILED)
            .collect();
        assert_eq!(
            on_the_stack.len(),
            1,
            "case {case:?}: expected exactly one stack-level {CREATE_FAILED} for the refused \
             validation, got {recorded:?}"
        );
        assert_eq!(
            (
                on_the_stack[0].detailed_status.as_str(),
                on_the_stack[0].reason.as_str()
            ),
            (DETAILED_STATUS_VALIDATION_FAILED, aggregate.as_str()),
            "case {case:?}: expected the stack's failure event to report \
             {DETAILED_STATUS_VALIDATION_FAILED} and {aggregate:?}, got {:?}",
            on_the_stack[0]
        );

        // ...and the per-error detail is the one validation result `DescribeEvents` carries,
        // about the resource nothing was done to — naming the identifier a client names such
        // a resource by, which is the pool together with the child's own name.
        let results = validation_results(&router, region, case, row.stack).await;
        let expected = vec![ValidationResult {
            logical_id: CONTESTED.to_string(),
            resource_type: row.resource_type.to_string(),
            // Nothing was created, so the resource has no physical id to report.
            physical_id: String::new(),
            event_type: VALIDATION_ERROR.to_string(),
            name: NAME_CONFLICT_VALIDATION.to_string(),
            status: VALIDATION_STATUS_FAILED.to_string(),
            failure_mode: VALIDATION_FAILURE_MODE_FAIL.to_string(),
            reason: already_exists(row.resource_type, &format!("{pool}|{}", row.contested)),
            path: resource_path(CONTESTED),
        }];
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation results {expected:?}, got {results:?}"
        );

        // Nothing was asked of the owning service: the stack lists no resource, neither
        // declaration reports an event, and the uncontested sibling was never created.
        let listed = listed_resources(&router, region, case, row.stack).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the refused stack to list no resource, got {listed:?}"
        );
        let about_the_resources: Vec<&StackEvent> = recorded
            .iter()
            .filter(|event| event.logical_id == CONTESTED || event.logical_id == SIBLING)
            .collect();
        assert!(
            about_the_resources.is_empty(),
            "case {case:?}: expected no resource of the refused stack to report an event, got \
             {about_the_resources:?}"
        );
        assert!(
            !child_is_held(&router, row, &pool, row.sibling).await,
            "case {case:?}: the uncontested sibling must not have been created, yet Amazon \
             Cognito holds {:?}",
            row.sibling
        );
        // ...and what the client created is untouched by the refusal.
        assert!(
            child_is_held(&router, row, &pool, row.contested).await,
            "case {case:?}: the client's own child must survive the refusal, yet Amazon \
             Cognito no longer holds {:?}",
            row.contested
        );
    }
}

/// A resource-server identifier one of the Region's own live stacks manages is refused at the
/// validation stage too: `CreateResourceServer` models no already-exists error, so nothing of
/// CloudFormation's own could report the holding stack on a failed resource.
#[tokio::test]
async fn a_resource_server_identifier_another_stack_manages_is_refused_at_validation() {
    let case = "a resource server identifier another stack of the Region manages";
    let region = "ca-central-1";
    let router = router();
    let pool = client_user_pool(&router, region, case, "two-stack-pool").await;
    let resource_type = "AWS::Cognito::UserPoolResourceServer";
    let contested = "https://shared.example.com";

    let template = |identifier: &str| {
        json!({
            "Resources": {
                CONTESTED: {
                    "Type": resource_type,
                    "Properties": {
                        "UserPoolId": &pool,
                        "Identifier": identifier,
                        "Name": "the shared api",
                    },
                },
            },
        })
        .to_string()
    };

    // The stack that MANAGES the identifier, which really creates the resource server.
    let (status, created) =
        create_stack(&router, region, "rs-holder", &template(contested), &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack(rs-holder) must answer 200, got {status} with body {created}"
    );
    let settled = settled_stack(&router, region, case, "rs-holder").await;
    let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the holding stack to settle {CREATE_COMPLETE}, got {reached:?} \
         in {settled}"
    );

    // ...and the second stack, asking for that same identifier in the same pool.
    let (status, created) =
        create_stack(&router, region, "rs-second", &template(contested), &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack(rs-second) must answer 200, got {status} with body {created}"
    );
    let settled = settled_stack(&router, region, case, "rs-second").await;
    let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the second stack to settle {ROLLBACK_COMPLETE}, got {reached:?} \
         in {settled}"
    );
    let aggregate = validation_summary(1);
    let recorded = stack_events(&router, region, case, "rs-second").await;
    let on_the_stack: Vec<&StackEvent> = recorded
        .iter()
        .filter(|event| event.logical_id == "rs-second" && event.status == CREATE_FAILED)
        .collect();
    assert_eq!(
        on_the_stack.len(),
        1,
        "case {case:?}: expected exactly one stack-level {CREATE_FAILED}, got {recorded:?}"
    );
    assert_eq!(
        (
            on_the_stack[0].detailed_status.as_str(),
            on_the_stack[0].reason.as_str()
        ),
        (DETAILED_STATUS_VALIDATION_FAILED, aggregate.as_str()),
        "case {case:?}: expected the stack's failure event to report the validation summary, \
         got {:?}",
        on_the_stack[0]
    );
    let results = validation_results(&router, region, case, "rs-second").await;
    assert_eq!(
        results
            .iter()
            .map(|result| (result.name.as_str(), result.reason.as_str()))
            .collect::<Vec<(&str, &str)>>(),
        vec![(
            NAME_CONFLICT_VALIDATION,
            already_exists(resource_type, &format!("{pool}|{contested}")).as_str()
        )],
        "case {case:?}: expected the one name-conflict result, got {results:?}"
    );

    // The resource server the first stack manages is untouched by the second stack's failure.
    let read = cognito_ok(
        &router,
        region,
        case,
        "DescribeResourceServer",
        &json!({ "UserPoolId": &pool, "Identifier": contested }),
    )
    .await;
    assert_eq!(
        read["ResourceServer"]["Name"].as_str(),
        Some("the shared api"),
        "case {case:?}: expected the first stack's resource server to survive, got {read}"
    );
}

/// Drift detection covers the resource types CloudFormation publishes support for and no
/// others: a stack whose resource server AND user a client deleted out of band reports the
/// resource server as `DELETED` and no entry at all for the user — or for the pool that held
/// both — while every one of the three resources stays `CREATE_COMPLETE`, nothing having
/// asked the stack to change.
#[tokio::test]
async fn drift_detection_reports_the_resource_server_and_neither_the_pool_nor_the_user() {
    let case = "a stack whose resource server and user were deleted out of band";
    let region = "eu-north-1";
    let router = router();
    let stack = "cognito-drift-support";
    let template = json!({
        "Resources": {
            "Pool": {
                "Type": "AWS::Cognito::UserPool",
                "Properties": { "UserPoolName": "drift-pool" },
            },
            "ResourceServer": {
                "Type": "AWS::Cognito::UserPoolResourceServer",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "Identifier": "https://drift.example.com",
                    "Name": "the drifting api",
                },
            },
            "User": {
                "Type": "AWS::Cognito::UserPoolUser",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "Username": "ada",
                },
            },
        },
        "Outputs": { "PoolId": { "Value": { "Ref": "Pool" } } },
    })
    .to_string();

    let (status, created) = create_stack(&router, region, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} with body {created}"
    );
    let settled = settled_stack(&router, region, case, stack).await;
    let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle {CREATE_COMPLETE}, got {reached:?} in \
         {settled}"
    );
    let pool = output_value(&settled, "PoolId")
        .unwrap_or_else(|| panic!("case {case:?}: no PoolId output in {settled}"));

    // The out-of-band deletes: both children go, the pool stays.
    cognito_ok(
        &router,
        region,
        case,
        "DeleteResourceServer",
        &json!({ "UserPoolId": &pool, "Identifier": "https://drift.example.com" }),
    )
    .await;
    cognito_ok(
        &router,
        region,
        case,
        "AdminDeleteUser",
        &json!({ "UserPoolId": &pool, "Username": "ada" }),
    )
    .await;

    let (status, detected) =
        cloudformation(&router, region, "DetectStackDrift", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DetectStackDrift, got {status} with body \
         {detected}"
    );
    let detection = xml_text(&detected, "StackDriftDetectionId")
        .unwrap_or_else(|| panic!("case {case:?}: no StackDriftDetectionId in {detected}"));
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(
            &router,
            region,
            "DescribeStackDriftDetectionStatus",
            &[("StackDriftDetectionId", detection.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackDriftDetectionStatus, got \
             {status} with body {body}"
        );
        let reported = xml_text(&body, "DetectionStatus").unwrap_or_default();
        if reported != "DETECTION_IN_PROGRESS" {
            assert_eq!(
                reported, "DETECTION_COMPLETE",
                "case {case:?}: expected the detection to complete, got {reported:?} in {body}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the detection never concluded: {body}"
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }

    let (status, drifts) = cloudformation(
        &router,
        region,
        "DescribeStackResourceDrifts",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResourceDrifts, got {status} with \
         body {drifts}"
    );
    let reported: Vec<(String, String)> = xml_blocks(&drifts, "member")
        .iter()
        .filter_map(|record| {
            let logical_id = xml_texts(record, "LogicalResourceId").into_iter().next()?;
            let status = xml_texts(record, "StackResourceDriftStatus")
                .into_iter()
                .next()?;
            Some((logical_id, status))
        })
        .collect();
    assert_eq!(
        reported,
        vec![("ResourceServer".to_string(), "DELETED".to_string())],
        "case {case:?}: expected only the resource server to be reported, got {reported:?}"
    );

    // ...and the stack goes on reporting every one of its three resources as created:
    // nothing asked it to change, so a resource somebody else removed is drift and not a
    // failed resource.
    let (status, resources) = cloudformation(
        &router,
        region,
        "DescribeStackResources",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with body \
         {resources}"
    );
    let statuses: Vec<(String, String)> = xml_blocks(&resources, "member")
        .iter()
        .filter_map(|record| {
            let logical_id = xml_texts(record, "LogicalResourceId").into_iter().next()?;
            let status = xml_texts(record, "ResourceStatus").into_iter().next()?;
            Some((logical_id, status))
        })
        .collect();
    for logical_id in ["Pool", "ResourceServer", "User"] {
        assert!(
            statuses
                .iter()
                .any(|(id, status)| id == logical_id && status == CREATE_COMPLETE),
            "case {case:?}: expected {logical_id} to stay {CREATE_COMPLETE}, got {statuses:?}"
        );
    }
}

/// A call Amazon Cognito refuses is reported on the failed resource as the exception that
/// service's own SDK raises: its message, the diagnostic of the call, and CloudFormation's own
/// handler wrapper around both.
#[tokio::test]
async fn a_refused_cognito_call_reports_its_sdk_diagnostic_on_the_failed_resource() {
    let case = "a user pool whose verification email message omits the code placeholder";
    let region = "us-east-1";
    let router = router();
    // `VerificationMessageTemplate.EmailMessage` is `@pattern` "[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*\{####\}[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*",
    // so a message carrying no `{####}` is one that service refuses.
    let template = json!({
        "Resources": {
            "Pool": {
                "Type": "AWS::Cognito::UserPool",
                "Properties": {
                    "UserPoolName": "bad-verification-pool",
                    "VerificationMessageTemplate": {
                        "EmailMessage": "Your verification code is ready.",
                    },
                },
            },
        },
    })
    .to_string();
    let (status, created) =
        create_stack(&router, region, "cognito-bad-message", &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} with body {created}"
    );
    let settled = settled_stack(&router, region, case, "cognito-bad-message").await;
    let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the failed create to be rolled back, got {reached:?} in \
         {settled}"
    );

    let recorded = stack_events(&router, region, case, "cognito-bad-message").await;
    let failed: Vec<&StackEvent> = recorded
        .iter()
        .filter(|event| event.logical_id == "Pool" && event.status == CREATE_FAILED)
        .collect();
    assert_eq!(
        failed.len(),
        1,
        "case {case:?}: expected exactly one {CREATE_FAILED} on the pool, got {recorded:?}"
    );
    let reason = failed[0].reason.as_str();
    // The wrapper CloudFormation's resource handler reports a called service's refusal in,
    // with the diagnostic that service's own SDK appends inside the quoted message.
    assert!(
        reason.starts_with("Resource handler returned message: \""),
        "case {case:?}: expected the handler wrapper, got {reason:?}"
    );
    assert!(
        reason.ends_with(", HandlerErrorCode: InvalidRequest)"),
        "case {case:?}: expected the handler error class at the end, got {reason:?}"
    );
    for segment in [
        "1 validation error detected: ",
        "verificationMessageTemplate.emailMessage",
        &format!("(Service: {COGNITO_SDK_NAME}, Status Code: 400, Request ID: "),
        ") (SDK Attempt Count: 1)\" (RequestToken: ",
    ] {
        assert!(
            reason.contains(segment),
            "case {case:?}: expected the reason to carry {segment:?}, got {reason:?}"
        );
    }
}
