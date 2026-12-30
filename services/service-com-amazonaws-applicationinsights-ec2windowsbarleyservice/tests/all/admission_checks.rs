// SPDX-License-Identifier: CC0-1.0

//! The admission checks every Application Insights operation runs before it answers —
//! the refusals a request earns for what it NAMES, rather than for a modelled
//! constraint.
//!
//! Four rules, each asserted over a table that spans what it generalises over:
//!
//! * an operation addressing a monitored application is refused when no application
//!   answers to the resource group it named, with the service's fixed sentence;
//! * a custom component groups standalone EC2 instances, so a resource list naming
//!   anything else is refused and nothing is stored;
//! * an operation addressing a component is refused when the application exists and
//!   holds no component of that name, naming both in its sentence;
//! * `AccountId` selects the resource-group owner a read is served for, and an account
//!   that is not the caller's is refused rather than answered from local state.
//!
//! Every refusal is read off the RESPONSE BODY — its status, its `__type` and its
//! `Message` — because a client branches on all three, and every row names itself in
//! the failure message.
//!
//! The four tables above mount no Resource Groups service, which is one half of
//! `CreateApplication`'s group resolution: with nobody to ask, a create is admitted
//! rather than refused on an assumption. The other half — with Resource Groups mounted
//! beside this service on one engine, where a group the account does not hold is refused
//! — is the fifth rule, at the end of this file.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// An EC2 instance ARN — the one resource a custom component may group.
const INSTANCE_ARN: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-0123456789abcdef0";

/// A second one, so a row can group more than one instance.
const OTHER_INSTANCE_ARN: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-00000000000000002";

/// A third one, for the row that groups two instances: a resource one component
/// already groups is not grouped into a second, so that row names instances no
/// earlier row has taken.
const THIRD_INSTANCE_ARN: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-00000000000000003";

/// The account every emulated resource is owned by, as the vendored runtime defines it.
fn account_id() -> &'static str {
    engine::emulator_account_id()
}

/// A router serving this service alone over a fresh engine, with request authentication
/// off so a suite signs nothing.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_applicationinsights_ec2windowsbarleyservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call one operation of this service and return its HTTP status plus its parsed JSON
/// body, in the region the four tables above are signed for.
///
/// The request itself is built by the ONE builder this suite has ([`send`]), so a row of
/// any table here reaches the router the same way a row of the group-gate rule does.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    call_in(router, "us-east-1", operation, body).await
}

/// The `__type` an awsJson error body names, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` an error body carries, whichever casing the envelope used.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// One row's request builder: an operation name and the request to send it, built
/// around the one value the row varies (a resource group, or an account id).
type Operation = (&'static str, fn(&str) -> Value);

/// Assert one refusal whole: its status, its wire error code and its sentence.
fn assert_refused(case: &str, status: u16, body: &Value, expected_code: &str, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        error_code(body),
        expected_code,
        "case {case:?}: expected {expected_code}, got body {body:?}"
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got body {body:?}"
    );
}

/// Create an application over `name`, which is admitted because this router has no
/// Resource Groups to resolve the group against.
async fn create_application(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        "CreateApplication",
        json!({ "ResourceGroupName": name }),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateApplication({name:?}): {body:?}");
}

/// Every operation that addresses a monitored application refuses the SAME sentence when
/// no application answers to the resource group the request named — whether the group was
/// never created, was deleted, or merely resembles one that exists.
#[tokio::test]
async fn an_operation_on_an_unmonitored_group_is_refused() {
    let router = router();
    create_application(&router, "monitored-rg").await;
    create_application(&router, "deleted-rg").await;
    let (status, body) = call(
        &router,
        "DeleteApplication",
        json!({ "ResourceGroupName": "deleted-rg" }),
    )
    .await;
    assert_eq!(status, 200, "setup: DeleteApplication: {body:?}");

    // The groups: one never created, one created and then deleted, one whose name only
    // has a monitored group's name as a prefix, and the one-character and 256-character
    // ends of the modelled `ResourceGroupName` length.
    let groups = [
        "never-created",
        "deleted-rg",
        "monitored-rg-extra",
        "x",
        &"y".repeat(256),
    ];
    // Every implemented operation that resolves a resource group, with the rest of the
    // request each one needs.
    let operations: &[Operation] = &[
        ("DeleteApplication", |group| {
            json!({ "ResourceGroupName": group })
        }),
        ("DescribeApplication", |group| {
            json!({ "ResourceGroupName": group })
        }),
        ("ListComponents", |group| {
            json!({ "ResourceGroupName": group })
        }),
        ("DescribeComponent", |group| {
            json!({ "ResourceGroupName": group, "ComponentName": "web-tier" })
        }),
        ("CreateComponent", |group| {
            json!({
                "ResourceGroupName": group,
                "ComponentName": "web-tier",
                "ResourceList": [INSTANCE_ARN],
            })
        }),
    ];

    for group in groups {
        for (operation, request) in operations {
            let case = format!("{operation} on {group:?}");
            let (status, body) = call(&router, operation, request(group)).await;
            assert_refused(
                &case,
                status,
                &body,
                "ResourceNotFoundException",
                "Application does not exist",
            );
        }
    }

    // The monitored group is still served, so what the refusals turn on is the
    // application's absence and nothing about the requests themselves.
    let (status, body) = call(
        &router,
        "DescribeApplication",
        json!({ "ResourceGroupName": "monitored-rg" }),
    )
    .await;
    assert_eq!(status, 200, "the monitored group must be served: {body:?}");
}

/// A custom component groups standalone EC2 instances: a resource list carrying anything
/// else is refused with the service's fixed sentence, and nothing is stored.
#[tokio::test]
async fn a_custom_component_groups_only_ec2_instances() {
    let router = router();
    create_application(&router, "grouping-rg").await;

    // The refused rows span the resource types the `ApplicationComponent$ResourceType`
    // vocabulary names besides an instance ("EC2 instances, Auto Scaling group, Classic
    // ELB, Application ELB, and SQS Queue",
    // `smithy_query(query="shape",shape="ApplicationComponent")`), a type that
    // vocabulary does not name at all, an EC2 resource that is not an instance, a list
    // that mixes instances with one other resource, and the position of the offending
    // ARN in the list.
    let cases: &[(&str, &[&str], bool)] = &[
        ("one instance", &[INSTANCE_ARN], true),
        (
            "two instances",
            &[OTHER_INSTANCE_ARN, THIRD_INSTANCE_ARN],
            true,
        ),
        (
            "an auto scaling group",
            &["arn:aws:autoscaling:us-east-1:000000000000:autoScalingGroup:uuid:autoScalingGroupName/my-asg"],
            false,
        ),
        (
            "a classic load balancer",
            &["arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/my-classic-lb"],
            false,
        ),
        (
            "an application load balancer",
            &["arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/app/my-alb/0123456789abcdef"],
            false,
        ),
        (
            "an SQS queue",
            &["arn:aws:sqs:us-east-1:000000000000:my-queue"],
            false,
        ),
        (
            "a Lambda function, a type the component vocabulary does not name",
            &["arn:aws:lambda:us-east-1:000000000000:function:my-fn"],
            false,
        ),
        (
            // An EC2 resource that is not an instance: the SERVICE is right and the
            // resource kind is not.
            "an EC2 volume",
            &["arn:aws:ec2:us-east-1:000000000000:volume/vol-0123456789abcdef0"],
            false,
        ),
        (
            "an instance first, something else after",
            &[INSTANCE_ARN, "arn:aws:sqs:us-east-1:000000000000:my-queue"],
            false,
        ),
        (
            "something else first, an instance after",
            &["arn:aws:sqs:us-east-1:000000000000:my-queue", INSTANCE_ARN],
            false,
        ),
    ];

    for (index, (case, resources, admitted)) in cases.iter().enumerate() {
        let component = format!("component-{index}");
        let (status, body) = call(
            &router,
            "CreateComponent",
            json!({
                "ResourceGroupName": "grouping-rg",
                "ComponentName": component,
                "ResourceList": resources,
            }),
        )
        .await;

        let (read_status, read) = call(
            &router,
            "DescribeComponent",
            json!({ "ResourceGroupName": "grouping-rg", "ComponentName": component }),
        )
        .await;

        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: grouping instances must be admitted, got {body:?}"
            );
            assert_eq!(
                read_status, 200,
                "case {case:?}: the component must be stored, got {read:?}"
            );
            assert_eq!(
                read["ResourceList"],
                json!(resources),
                "case {case:?}: the stored resource list must round-trip, got {read:?}"
            );
            assert_eq!(
                read["ApplicationComponent"]["ResourceType"],
                json!("AWS::EC2::Instance"),
                "case {case:?}: a component of instances reports their type, got {read:?}"
            );
        } else {
            assert_refused(
                case,
                status,
                &body,
                "ValidationException",
                "Only EC2 Instance can be grouped.",
            );
            assert_eq!(
                read_status, 400,
                "case {case:?}: a refused create must store nothing, got {read:?}"
            );
        }
    }
}

/// A resource one custom component of an application holds is NOT grouped into a
/// second: the create is refused, naming the resource the request asked for, and
/// ungrouping the component that holds it makes the resource groupable again.
///
/// The rows differ along what the rule generalises over: which position in the
/// request's `ResourceList` the already-grouped resource sits in, how many
/// resources the request names, and whether the resource was taken by a component
/// of one instance or of several.
#[tokio::test]
async fn a_resource_another_component_groups_is_refused_and_released_by_ungrouping() {
    let router = router();
    create_application(&router, "exclusive-rg").await;
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "exclusive-rg",
            "ComponentName": "web-tier",
            "ResourceList": [INSTANCE_ARN, OTHER_INSTANCE_ARN],
        }),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateComponent: {body:?}");

    // Each row names one resource that component already holds, in a different
    // position of a list of a different length.
    let rows: &[(&str, &[&str], &str)] = &[
        ("the grouped resource alone", &[INSTANCE_ARN], INSTANCE_ARN),
        (
            "the grouped resource first, a free one after",
            &[OTHER_INSTANCE_ARN, THIRD_INSTANCE_ARN],
            OTHER_INSTANCE_ARN,
        ),
        (
            "a free resource first, a grouped one after",
            &[THIRD_INSTANCE_ARN, INSTANCE_ARN],
            INSTANCE_ARN,
        ),
    ];
    for (index, (case, resources, refused_resource)) in rows.iter().enumerate() {
        let component = format!("second-tier-{index}");
        let (status, body) = call(
            &router,
            "CreateComponent",
            json!({
                "ResourceGroupName": "exclusive-rg",
                "ComponentName": &component,
                "ResourceList": resources,
            }),
        )
        .await;
        assert_refused(
            case,
            status,
            &body,
            "ValidationException",
            &format!("Component {refused_resource} is grouped in another component."),
        );
        // The refused create stored nothing, so the free resource in the row is
        // still free and the component it would have made does not exist.
        let (read_status, read) = call(
            &router,
            "DescribeComponent",
            json!({ "ResourceGroupName": "exclusive-rg", "ComponentName": &component }),
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: a refused create must store nothing, got {read:?}"
        );
    }

    // Ungrouping the component that holds them gives both resources back: each is
    // a standalone component of the application again, and groupable once more.
    let (status, body) = call(
        &router,
        "DeleteComponent",
        json!({ "ResourceGroupName": "exclusive-rg", "ComponentName": "web-tier" }),
    )
    .await;
    assert_eq!(status, 200, "DeleteComponent: got body {body:?}");
    for arn in [INSTANCE_ARN, OTHER_INSTANCE_ARN] {
        let (status, body) = call(
            &router,
            "DescribeComponent",
            json!({ "ResourceGroupName": "exclusive-rg", "ComponentName": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {arn:?}: an ungrouped instance is a standalone component again, got {body:?}"
        );
        assert_eq!(
            body["ResourceList"],
            json!([arn]),
            "case {arn:?}: that component stands for its own resource, got {body:?}"
        );
    }
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "exclusive-rg",
            "ComponentName": "regrouped",
            "ResourceList": [INSTANCE_ARN, OTHER_INSTANCE_ARN],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a released resource must be groupable again, got {body:?}"
    );

    // Only a CUSTOM component is ungrouped: a name the application holds no
    // custom component for is refused with that component's own refusal.
    let (status, body) = call(
        &router,
        "DeleteComponent",
        json!({ "ResourceGroupName": "exclusive-rg", "ComponentName": "no-such-tier" }),
    )
    .await;
    assert_refused(
        "ungrouping a name the application does not hold",
        status,
        &body,
        "ResourceNotFoundException",
        "Custom component no-such-tier does not exist for exclusive-rg",
    );
}

/// An operation addressing a component of an application that EXISTS is refused, naming
/// the component and the group it was asked for, when the application holds no component
/// of that name.
#[tokio::test]
async fn an_unknown_component_of_a_known_application_is_refused() {
    let router = router();
    // Two applications, so the refusal names the group FROM THE REQUEST rather than any
    // one of them.
    for group in ["left-rg", "right-rg"] {
        create_application(&router, group).await;
    }
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "left-rg",
            "ComponentName": "web-tier",
            "ResourceList": [INSTANCE_ARN],
        }),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateComponent: {body:?}");

    // The rows: a name nothing was ever created under, the name of a component of the
    // OTHER application, a name that only has an existing component's name as a prefix,
    // and the one-character and 128-character ends of the modelled `CustomComponentName`
    // length (1..128).
    let cases: &[(&str, &str)] = &[
        ("left-rg", "no-such-tier"),
        ("right-rg", "web-tier"),
        ("left-rg", "web-tier-extra"),
        ("left-rg", "c"),
        ("right-rg", "d"),
    ];

    for (group, component) in cases {
        let case = format!("DescribeComponent({group:?}, {component:?})");
        let (status, body) = call(
            &router,
            "DescribeComponent",
            json!({ "ResourceGroupName": group, "ComponentName": component }),
        )
        .await;
        assert_refused(
            &case,
            status,
            &body,
            "ResourceNotFoundException",
            &format!("Custom component {component} does not exist for {group}"),
        );
    }

    let longest = "e".repeat(128);
    let (status, body) = call(
        &router,
        "DescribeComponent",
        json!({ "ResourceGroupName": "left-rg", "ComponentName": longest }),
    )
    .await;
    assert_refused(
        "the longest component name the model admits",
        status,
        &body,
        "ResourceNotFoundException",
        &format!("Custom component {longest} does not exist for left-rg"),
    );

    // The component that WAS created is still served, so what the refusals turn on is
    // the component's absence.
    let (status, body) = call(
        &router,
        "DescribeComponent",
        json!({ "ResourceGroupName": "left-rg", "ComponentName": "web-tier" }),
    )
    .await;
    assert_eq!(status, 200, "the created component must be served: {body:?}");
}

/// A `NextToken` this service did not issue is refused by the payload-wrapping schema
/// the token declares, named with the operation that was called.
///
/// The schema id in each row is worked out by hand from the token's own text, not read
/// from the implementation: a pagination token is base64, so its first three characters
/// carry the two bytes the schema id is read from, big-endian and signed.
#[tokio::test]
async fn a_pagination_token_this_service_did_not_issue_is_refused() {
    let router = router();
    create_application(&router, "paged-rg").await;

    // "not" is base64 for the bytes 0x9E 0x8B (characters 39, 40, 45 of the alphabet),
    // and 0x9E8B read as a signed 16-bit big-endian integer is -24949. The remaining
    // characters are past the group the schema id comes from, so they do not change it.
    let not_a_token = "not-a-token-this-service-issued";
    // "616" is base64 for the bytes 0xEB 0x5E (characters 58, 53, 58), which read the
    // same way is -5282. Well-formed hex, so it decodes cleanly as one of this
    // service's own tokens would — and is still refused, because it carries none of the
    // payload this service writes.
    let forged_hex = "6162";

    let cases: &[(&str, &str, i32)] = &[
        ("ListApplications", not_a_token, -24949),
        ("ListApplications", forged_hex, -5282),
        ("ListComponents", not_a_token, -24949),
        ("ListComponents", forged_hex, -5282),
    ];

    for (operation, token, schema) in cases {
        let case = format!("{operation} with {token:?}");
        let mut request = json!({ "NextToken": token });
        if *operation == "ListComponents" {
            request["ResourceGroupName"] = json!("paged-rg");
        }
        let (status, body) = call(&router, operation, request).await;
        assert_refused(
            &case,
            status,
            &body,
            "ValidationException",
            &format!(
                "Pagination token exception in operation '{operation}': invalid payload \
                 wrapping schema {schema}"
            ),
        );
        // The layer that reads the token words its body with the lowercase `message`
        // member, which is what a client reads this refusal out of.
        assert!(
            body.get("message").and_then(Value::as_str).is_some(),
            "case {case:?}: expected a lowercase `message` member, got {body:?}"
        );
    }

    // A token this service DID issue still continues the listing it came from, so what
    // the refusals turn on is the payload the token carries.
    create_application(&router, "paged-rg-2").await;
    let (status, first) = call(&router, "ListApplications", json!({ "MaxResults": 1 })).await;
    assert_eq!(status, 200, "the first page must be served: {first:?}");
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page must carry a token, got {first:?}"))
        .to_string();
    let (status, second) = call(&router, "ListApplications", json!({ "NextToken": token })).await;
    assert_eq!(status, 200, "the issued token must be accepted: {second:?}");
}

/// `AccountId` selects the resource-group owner a read is served for: the caller's own
/// account is served, and every other account is refused — on each operation that models
/// the member.
#[tokio::test]
async fn an_account_that_is_not_the_callers_is_refused() {
    let router = router();
    create_application(&router, "owned-rg").await;
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "owned-rg",
            "ComponentName": "web-tier",
            "ResourceList": [INSTANCE_ARN],
        }),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateComponent: {body:?}");

    // Each implemented operation that models `AccountId`, with the rest of the request
    // it needs.
    let operations: &[Operation] = &[
        ("ListApplications", |account| {
            json!({ "AccountId": account })
        }),
        ("DescribeApplication", |account| {
            json!({ "ResourceGroupName": "owned-rg", "AccountId": account })
        }),
        ("ListComponents", |account| {
            json!({ "ResourceGroupName": "owned-rg", "AccountId": account })
        }),
        ("DescribeComponent", |account| {
            json!({
                "ResourceGroupName": "owned-rg",
                "ComponentName": "web-tier",
                "AccountId": account,
            })
        }),
    ];

    // `AccountId` is exactly 12 digits (`^\d{12}$`), so every row below is a value the
    // boundary validator admits: the lowest, the highest, and one in between.
    let foreign = ["000000000001", "999999999999", "123456789012"];

    for (operation, request) in operations {
        // The caller's own account is served, whether it is named or left out.
        for account in [Some(account_id()), None] {
            let case = format!("{operation} for {account:?}");
            let mut body = request(account_id());
            if account.is_none() {
                body.as_object_mut()
                    .expect("the request is a JSON object")
                    .remove("AccountId");
            }
            let (status, answered) = call(&router, operation, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the caller's own account must be served, got {answered:?}"
            );
        }

        for account in foreign {
            let case = format!("{operation} for {account}");
            let (status, body) = call(&router, operation, request(account)).await;
            assert_refused(
                &case,
                status,
                &body,
                "ValidationException",
                &format!(
                    "Account {} is not able to access applications that belong to account \
                     {account}",
                    account_id()
                ),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// The OTHER half of `CreateApplication`'s group resolution: with Resource Groups mounted,
// the group a create names is resolved against the service that OWNS resource groups.
//
// It needs that one service beside this one on a shared engine, which this crate's own test
// target links, so it lives here rather than in `core/router/tests/all/`: that target links
// every service crate of the workspace and its compiled code has to stay inside the link
// budget the merge gate measures.
// ---------------------------------------------------------------------------------------

/// The region every request of the group-gate rule is signed for, unless a row says
/// otherwise.
const GATE_REGION: &str = "eu-west-2";

/// Another region, for the row whose group is created through a different endpoint: a
/// resource group is regional, so a group of another region answers no lookup here.
const GATE_OTHER_REGION: &str = "ap-south-1";

/// This service beside Resource Groups over ONE engine, the way the assembled emulator
/// mounts them: this service reaches Resource Groups through the in-process callback, so a
/// single-service router has nobody to ask and the group a row names has to be creatable.
fn router_with_resource_groups() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_applicationinsights_ec2windowsbarleyservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_resourcegroups_ardi::EmulatedService::new(engine),
    );
    router
}

/// Dispatch one request addressed to `signing_name` in `region`, the way a signed SDK call
/// is: the credential scope is what names the service and the region the handler resolves a
/// resource group in.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    path: &str,
    target: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let content_type = if target.is_some() {
        "application/x-amz-json-1.1"
    } else {
        "application/json"
    };
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", content_type)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{region}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    if let Some(target) = target {
        request = request.header("x-amz-target", format!("EC2WindowsBarleyService.{target}"));
    }
    let request = request
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One operation of this service, in `region`.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    send(
        router,
        "applicationinsights",
        region,
        "/",
        Some(operation),
        body,
    )
    .await
}

/// `POST /groups` — Resource Groups' own `CreateGroup` in `region`. A create DEFINES the
/// group's membership, so a group that carries no service configuration carries a resource
/// query.
async fn create_group(router: &MultiServiceRouter, region: &str, name: &str) {
    let (status, body) = send(
        router,
        "resource-groups",
        region,
        "/groups",
        None,
        json!({
            "Name": name,
            "ResourceQuery": {
                "Type": "TAG_FILTERS_1_0",
                "Query": "{\"ResourceTypeFilters\":[\"AWS::AllSupported\"],\"TagFilters\":[]}",
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateGroup({name:?}) in {region} must succeed, got {body:?}"
    );
}

/// What this service answers a create over a group the account does not hold.
fn group_missing_message(name: &str) -> String {
    format!("Resource Group with name {name} does not exist in {}", account_id())
}

/// Whether `DescribeApplication` reports an application for `name` — what decides whether
/// the create persisted anything.
async fn application_exists(router: &MultiServiceRouter, name: &str) -> bool {
    let (status, _) = call_in(
        router,
        GATE_REGION,
        "DescribeApplication",
        json!({ "ResourceGroupName": name }),
    )
    .await;
    status == 200
}

/// The longest `ResourceGroupName` the model admits (length 1..256).
fn longest_group_name() -> String {
    let name = format!("ai-gate-{}", "a".repeat(248));
    assert_eq!(
        name.chars().count(),
        256,
        "the longest-name row must be 256 characters"
    );
    name
}

/// RULE: a create whose input names a resource of ANOTHER service resolves that resource
/// against the owning service before it persists anything, and answers its own modelled
/// `ResourceNotFoundException` when the owner reports it absent, leaving no application
/// behind — `CreateApplication` "Adds an application that is created from a resource
/// group", and a resource group is Resource Groups' resource, so its existence is Resource
/// Groups' to answer.
///
/// The rows span what the rule generalises over: whether the group was ever created, the
/// group name's length (the modelled `ResourceGroupName` is 1..256 characters) and form
/// (dots, hyphens, underscores, digits), the region the group was created in, and a name
/// that merely HAS an existing group's name as a prefix — so the resolution is exact-name,
/// not prefix, matching.
#[tokio::test]
async fn an_application_is_created_only_for_a_group_resource_groups_holds() {
    let router = router_with_resource_groups();

    /// One row: the group to create through Resource Groups before the call and the region
    /// to create it in, the `ResourceGroupName` the create carries, and whether the create
    /// must be admitted.
    struct Row {
        case: &'static str,
        create: Option<(String, &'static str)>,
        resource_group_name: String,
        admitted: bool,
    }

    let existing = "ai-gate-plain";
    let rows: Vec<Row> = vec![
        Row {
            case: "a group that exists",
            create: Some((existing.to_string(), GATE_REGION)),
            resource_group_name: existing.to_string(),
            admitted: true,
        },
        Row {
            case: "a group that was never created",
            create: None,
            resource_group_name: "ai-gate-ghost".to_string(),
            admitted: false,
        },
        Row {
            // The shortest name the modelled length admits.
            case: "the shortest group name, created",
            create: Some(("a".to_string(), GATE_REGION)),
            resource_group_name: "a".to_string(),
            admitted: true,
        },
        Row {
            case: "the shortest group name, never created",
            create: None,
            resource_group_name: "b".to_string(),
            admitted: false,
        },
        Row {
            case: "the longest group name, created",
            create: Some((longest_group_name(), GATE_REGION)),
            resource_group_name: longest_group_name(),
            admitted: true,
        },
        Row {
            case: "a dotted, underscored, digit-bearing name, created",
            create: Some(("ai.gate_7-group".to_string(), GATE_REGION)),
            resource_group_name: "ai.gate_7-group".to_string(),
            admitted: true,
        },
        Row {
            case: "a dotted, underscored name that was never created",
            create: None,
            resource_group_name: "ai.gate_9-group".to_string(),
            admitted: false,
        },
        Row {
            // Resolution is exact-name: a name that merely STARTS WITH an existing group's
            // name is a different group.
            case: "a name that only has an existing group's name as its prefix",
            create: None,
            resource_group_name: format!("{existing}-extra"),
            admitted: false,
        },
        Row {
            // A resource group lives in the region whose endpoint created it, so the same
            // name in another region names no group here.
            case: "a group created in another region",
            create: Some(("ai-gate-elsewhere".to_string(), GATE_OTHER_REGION)),
            resource_group_name: "ai-gate-elsewhere".to_string(),
            admitted: false,
        },
    ];

    for row in rows {
        let Row {
            case,
            create,
            resource_group_name,
            admitted,
        } = row;
        if let Some((name, region)) = &create {
            create_group(&router, region, name).await;
        }

        let (status, body) = call_in(
            &router,
            GATE_REGION,
            "CreateApplication",
            json!({ "ResourceGroupName": resource_group_name }),
        )
        .await;

        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a group Resource Groups holds must be accepted, got {body:?}"
            );
            assert_eq!(
                body["ApplicationInfo"]["ResourceGroupName"],
                json!(resource_group_name),
                "case {case:?}: the create must report the group it stored, got {body:?}"
            );
            // Round trip: the create is readable back through DescribeApplication, which
            // answers from the same stored record.
            assert!(
                application_exists(&router, &resource_group_name).await,
                "case {case:?}: the application must be persisted"
            );
        } else {
            assert_refused(
                case,
                status,
                &body,
                "ResourceNotFoundException",
                &group_missing_message(&resource_group_name),
            );
            assert!(
                !application_exists(&router, &resource_group_name).await,
                "case {case:?}: a refused create must persist nothing"
            );
        }
    }

    // The identical request, sent twice around one group's creation: refused first,
    // accepted after — so what decides is the group's existence and nothing about the
    // request itself.
    let name = "ai-gate-created-later";
    let (status, body) = call_in(
        &router,
        GATE_REGION,
        "CreateApplication",
        json!({ "ResourceGroupName": name }),
    )
    .await;
    assert_refused(
        "before the group exists",
        status,
        &body,
        "ResourceNotFoundException",
        &group_missing_message(name),
    );
    assert!(
        !application_exists(&router, name).await,
        "a refused create must leave the group with no application"
    );

    create_group(&router, GATE_REGION, name).await;

    let (status, body) = call_in(
        &router,
        GATE_REGION,
        "CreateApplication",
        json!({ "ResourceGroupName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "once the group exists the identical create must succeed, got {body:?}"
    );
    assert!(
        application_exists(&router, name).await,
        "the accepted create must be readable back"
    );
}
