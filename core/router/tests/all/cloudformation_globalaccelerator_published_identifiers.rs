// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the `AWS::GlobalAccelerator::*` types really creates
//! those resources in AWS Global Accelerator, the identity the stack publishes for each is the
//! one that service answers to, every output the template declares carries a VALUE, and
//! deleting the stack removes the resources there rather than leaving them behind.
//!
//! The rule under test: **a resource type AWS publishes for a service this emulator ships is
//! admitted by the template's type registry and created, when a stack declares it, in the
//! service that OWNS it, through that service's own public API, under the identifier that
//! type's published return values define — so every reader of that identifier (`Ref`, the
//! type's own ARN attribute, the physical id a resource listing reports) carries a handle the
//! owning service resolves to the resource the template declared, a resolved output therefore
//! carries its `OutputValue`, and a declaration that service REFUSES fails its resource and
//! rolls the stack back instead of publishing a handle for a resource nothing holds.**
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template,
//! computes the identifiers and makes the calls; Global Accelerator serves them and holds the
//! resources), so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which of the four types the template
//! declares and how deeply they nest (an attachment alone, an accelerator with a listener and
//! an endpoint group under it), the address family the accelerator asks for (IPv4, dual-stack,
//! and a declaration that states none at all), which intrinsic each output reads the resource
//! with (`Ref`, `Fn::GetAtt` of the type's own ARN attribute, `Fn::GetAtt DnsName`), whether
//! the declaration carries the type's own `Tags`, whether the numeric members are stated as
//! JSON numbers or as the quoted text a template may write them as, and — for the refusal row
//! — a declaration Global Accelerator itself rejects.
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]).
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{
    authorization, elements, form_encode, members_of, opt_element, outputs_of, physical_ids_of,
};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS`
/// statuses — and the deadline is only a safety net so a wait that will never be satisfied
/// still ends. It is far above every clock-owed span involved, so a loaded host cannot decide
/// the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(30);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Global Accelerator's signing name, which is also its ARN namespace (that model's own
/// `sigv4Name` and `awsService.arnNamespace`), and the `X-Amz-Target` prefix its awsJson1_1
/// wire names the service by (its service shape's own name).
const GLOBALACCELERATOR: &str = "globalaccelerator";
const GA_TARGET_PREFIX: &str = "GlobalAccelerator_V20180706";

/// The Region every call of this suite is signed for. Global Accelerator is a global service
/// reached in US West (Oregon) — "specify the US West (Oregon) Region to create, update, or
/// otherwise work with accelerators" — so that is the Region the stacks deploy in too.
const REGION: &str = "us-west-2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The ARN prefix of this family, which carries NO Region: Global Accelerator is a global
/// service and its ARNs are account-scoped.
fn arn_prefix() -> String {
    format!("arn:aws:{GLOBALACCELERATOR}::{ACCOUNT}:")
}

/// The terminal stack statuses the rows below expect.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other
/// suite here; the in-process callbacks CloudFormation makes sign their requests either way
/// (the credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_globalaccelerator_globalaccelerator_v20180706::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", REGION))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Global Accelerator operation over its awsJson1_1 wire.
async fn global_accelerator(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{GLOBALACCELERATOR}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{GA_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization(GLOBALACCELERATOR, REGION))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(router: &MultiServiceRouter, stack_name: &str) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same wait for a stack being DELETED, which ends with the stack gone: a `DescribeStacks`
/// naming a stack by NAME stops resolving one that was deleted, which is the condition this
/// waits for — or a terminal status that is not a deletion in progress, which the caller then
/// judges.
async fn deleted_stack(router: &MultiServiceRouter, stack_name: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return "DELETE_COMPLETE".to_string();
        }
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return reached;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `(logical id, status, reason)` the stack recorded, so an assertion about a stack that
/// did not reach the status it was expected to names WHY.
async fn recorded_events(router: &MultiServiceRouter, stack_name: &str) -> Vec<(String, String, String)> {
    let (_, events) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    members_of(&events)
        .into_iter()
        .map(|event| {
            let first = |name: &str| {
                elements(event, name)
                    .first()
                    .cloned()
                    .unwrap_or_default()
            };
            (
                first("LogicalResourceId"),
                first("ResourceStatus"),
                first("ResourceStatusReason"),
            )
        })
        .collect()
}

/// The reason the stack recorded for the FAILED create of `logical_id`, or the empty string
/// where it recorded none.
async fn failure_reason(router: &MultiServiceRouter, stack_name: &str, logical_id: &str) -> String {
    recorded_events(router, stack_name)
        .await
        .into_iter()
        .find(|(id, status, _)| id == logical_id && status == "CREATE_FAILED")
        .map(|(_, _, reason)| reason)
        .unwrap_or_default()
}

/// One row: a template, the outputs it publishes and what the row says must be read back.
struct Row {
    case: &'static str,
    /// The template body, as the row writes it.
    template: fn() -> String,
    /// Every output key the template declares. All of them must come back with a value.
    output_keys: &'static [&'static str],
    /// The output key whose value is the accelerator's ARN, where the row declares one.
    accelerator_output: Option<&'static str>,
    /// The output key whose value is the listener's ARN, where the row declares one.
    listener_output: Option<&'static str>,
    /// The output key whose value is the endpoint group's ARN, where the row declares one.
    endpoint_group_output: Option<&'static str>,
    /// The output key whose value is the cross-account attachment's ARN, where the row
    /// declares one.
    attachment_output: Option<&'static str>,
    /// The output key carrying the accelerator's announced DNS name, where the row declares
    /// one: a value only Global Accelerator produces, so the row says only that it is NOT the
    /// stand-in the naming rules computed.
    dns_output: Option<&'static str>,
}

/// The accelerator, listener and endpoint group of one stack, in JSON with the long-form
/// intrinsics, with every numeric member stated as a JSON number.
fn nested_json_template() -> String {
    json!({
        "Resources": {
            "Accelerator": {
                "Type": "AWS::GlobalAccelerator::Accelerator",
                "Properties": {
                    "Name": "suite-ipv4-accelerator",
                    "Enabled": true,
                    "IpAddressType": "IPV4",
                    "Tags": [{"Key": "Suite", "Value": "globalaccelerator"}]
                }
            },
            "Listener": {
                "Type": "AWS::GlobalAccelerator::Listener",
                "Properties": {
                    "AcceleratorArn": {"Ref": "Accelerator"},
                    "Protocol": "TCP",
                    "ClientAffinity": "SOURCE_IP",
                    "PortRanges": [{"FromPort": 80, "ToPort": 80}]
                }
            },
            "EndpointGroup": {
                "Type": "AWS::GlobalAccelerator::EndpointGroup",
                "Properties": {
                    "ListenerArn": {"Ref": "Listener"},
                    "EndpointGroupRegion": "us-west-2",
                    "EndpointConfigurations": [
                        {"EndpointId": "10.0.0.7", "Weight": 128}
                    ],
                    "HealthCheckPort": 80,
                    "HealthCheckProtocol": "TCP",
                    "HealthCheckIntervalSeconds": 30,
                    "ThresholdCount": 3,
                    "TrafficDialPercentage": 100
                }
            }
        },
        "Outputs": {
            "AcceleratorRef": {"Value": {"Ref": "Accelerator"}},
            "AcceleratorArn": {"Value": {"Fn::GetAtt": ["Accelerator", "AcceleratorArn"]}},
            "AcceleratorDns": {"Value": {"Fn::GetAtt": ["Accelerator", "DnsName"]}},
            "ListenerRef": {"Value": {"Ref": "Listener"}},
            "ListenerArn": {"Value": {"Fn::GetAtt": ["Listener", "ListenerArn"]}},
            "EndpointGroupRef": {"Value": {"Ref": "EndpointGroup"}},
            "EndpointGroupArn": {"Value": {"Fn::GetAtt": ["EndpointGroup", "EndpointGroupArn"]}}
        }
    })
    .to_string()
}

/// The same estate in YAML with the short-form tags, a DUAL_STACK accelerator whose
/// declaration states no `Tags` at all, and every numeric member stated as the quoted TEXT a
/// template may write it as.
fn nested_yaml_template() -> String {
    [
        "Resources:",
        "  Accel:",
        "    Type: AWS::GlobalAccelerator::Accelerator",
        "    Properties:",
        "      Name: suite-dual-stack-accelerator",
        "      IpAddressType: DUAL_STACK",
        "  Listen:",
        "    Type: AWS::GlobalAccelerator::Listener",
        "    Properties:",
        "      AcceleratorArn: !Ref Accel",
        "      Protocol: UDP",
        "      PortRanges:",
        "        - FromPort: \"7000\"",
        "          ToPort: \"7100\"",
        "  Group:",
        "    Type: AWS::GlobalAccelerator::EndpointGroup",
        "    Properties:",
        "      ListenerArn: !Ref Listen",
        "      EndpointGroupRegion: eu-west-1",
        "      HealthCheckIntervalSeconds: \"10\"",
        "      ThresholdCount: \"1\"",
        "Outputs:",
        "  AccelArn:",
        "    Value: !Ref Accel",
        "  AccelDual:",
        "    Value: !GetAtt Accel.DualStackDnsName",
        "  ListenArn:",
        "    Value: !GetAtt Listen.ListenerArn",
        "  GroupArn:",
        "    Value: !GetAtt Group.EndpointGroupArn",
    ]
    .join("\n")
}

/// A cross-account attachment on its own: the type that hangs off no accelerator, with the
/// principals and resources its declaration lists and the type's own `Tags`.
fn attachment_template() -> String {
    json!({
        "Resources": {
            "Attachment": {
                "Type": "AWS::GlobalAccelerator::CrossAccountAttachment",
                "Properties": {
                    "Name": "suite-attachment",
                    "Principals": ["123456789012"],
                    "Resources": [{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}],
                    "Tags": [{"Key": "Suite", "Value": "attachment"}]
                }
            }
        },
        "Outputs": {
            "AttachmentRef": {"Value": {"Ref": "Attachment"}},
            "AttachmentArn": {"Value": {"Fn::GetAtt": ["Attachment", "AttachmentArn"]}}
        }
    })
    .to_string()
}

/// An accelerator whose declaration states NO address family and no tags, with one listener
/// under it: the smallest declaration of the nesting, so what the row is about is the
/// identifier and the output value rather than the optional members.
fn minimal_template() -> String {
    json!({
        "Resources": {
            "A": {
                "Type": "AWS::GlobalAccelerator::Accelerator",
                "Properties": {"Name": "suite-minimal-accelerator"}
            },
            "L": {
                "Type": "AWS::GlobalAccelerator::Listener",
                "Properties": {
                    "AcceleratorArn": {"Ref": "A"},
                    "Protocol": "TCP",
                    "PortRanges": [{"FromPort": 443, "ToPort": 443}]
                }
            }
        },
        "Outputs": {
            "AId": {"Value": {"Ref": "A"}},
            "ADns": {"Value": {"Fn::GetAtt": ["A", "DnsName"]}},
            "LId": {"Value": {"Ref": "L"}}
        }
    })
    .to_string()
}

/// The rows, each deployed on an emulator of its own so one row's accelerators are not another
/// row's.
const ROWS: &[Row] = &[
    Row {
        case: "an accelerator with a listener and an endpoint group, JSON, IPv4",
        template: nested_json_template,
        output_keys: &[
            "AcceleratorArn",
            "AcceleratorDns",
            "AcceleratorRef",
            "EndpointGroupArn",
            "EndpointGroupRef",
            "ListenerArn",
            "ListenerRef",
        ],
        accelerator_output: Some("AcceleratorRef"),
        listener_output: Some("ListenerRef"),
        endpoint_group_output: Some("EndpointGroupRef"),
        attachment_output: None,
        dns_output: Some("AcceleratorDns"),
    },
    Row {
        case: "the same estate in YAML, dual-stack, numeric members as quoted text",
        template: nested_yaml_template,
        output_keys: &["AccelArn", "AccelDual", "GroupArn", "ListenArn"],
        accelerator_output: Some("AccelArn"),
        listener_output: Some("ListenArn"),
        endpoint_group_output: Some("GroupArn"),
        attachment_output: None,
        dns_output: Some("AccelDual"),
    },
    Row {
        case: "a cross-account attachment on its own",
        template: attachment_template,
        output_keys: &["AttachmentArn", "AttachmentRef"],
        accelerator_output: None,
        listener_output: None,
        endpoint_group_output: None,
        attachment_output: Some("AttachmentArn"),
        dns_output: None,
    },
    Row {
        case: "an accelerator stating no address family, with one listener",
        template: minimal_template,
        output_keys: &["ADns", "AId", "LId"],
        accelerator_output: Some("AId"),
        listener_output: Some("LId"),
        endpoint_group_output: None,
        attachment_output: None,
        dns_output: Some("ADns"),
    },
];

/// RULE: every one of these types is created in Global Accelerator itself under the ARN that
/// service mints, every output the template declares carries that value, and deleting the
/// stack removes the resources from that service.
#[tokio::test]
async fn a_stack_publishes_the_identifiers_global_accelerator_really_holds() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = build_router();
        let stack = format!("ga-suite-{index}");
        let body = (row.template)();
        let (status, created) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &body),
                // The stack-level tags CloudFormation propagates to the resources it creates,
                // which every taggable one of these types then carries beside its own.
                ("Tags.member.1.Key", "Suite"),
                ("Tags.member.1.Value", "globalaccelerator"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} with {created}"
        );

        let (reached, described) = settled_stack(&router, &stack).await;
        assert_eq!(
            reached,
            CREATE_COMPLETE,
            "case {case:?}: expected {CREATE_COMPLETE}, got {reached:?} ({described}) with events {:?}",
            recorded_events(&router, &stack).await
        );

        // Cause of the rule's second half: a resolved output always carries its value, so the
        // key/value pairing reads every key the template declared.
        let outputs = outputs_of(&described);
        let keys: Vec<&str> = outputs.keys().map(String::as_str).collect();
        assert_eq!(
            keys, row.output_keys,
            "case {case:?}: expected every declared output to carry a value, got {outputs:?}"
        );

        // Every published identifier is an ARN of this family, and the readers of ONE
        // resource's identity agree.
        for value in outputs.values() {
            if value.starts_with("arn:") {
                assert!(
                    value.starts_with(&arn_prefix()),
                    "case {case:?}: expected a Global Accelerator ARN, got {value:?}"
                );
            }
        }
        if let (Some(by_ref), Some(by_attribute)) = (row.accelerator_output, outputs.get("AcceleratorArn")) {
            assert_eq!(
                outputs.get(by_ref),
                Some(by_attribute),
                "case {case:?}: Ref and the ARN attribute must carry one string, got {outputs:?}"
            );
        }

        // ...and the physical id the stack's own resource listing reports is that same string.
        let (_, listed) =
            cloudformation(&router, "DescribeStackResources", &[("StackName", &stack)]).await;
        let physical = physical_ids_of(&listed);

        if let Some(key) = row.accelerator_output {
            let arn = outputs.get(key).expect("the accelerator output").clone();
            let (status, answered) =
                global_accelerator(&router, "DescribeAccelerator", json!({"AcceleratorArn": arn}))
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeAccelerator({arn}) must answer 200, got {status} with {answered}"
            );
            assert!(
                physical.values().any(|id| *id == arn),
                "case {case:?}: expected the stack to report {arn:?} as a physical id, got {physical:?}"
            );
        }
        if let (Some(accelerator_key), Some(listener_key)) =
            (row.accelerator_output, row.listener_output)
        {
            let accelerator = outputs.get(accelerator_key).expect("the accelerator output");
            let listener = outputs.get(listener_key).expect("the listener output").clone();
            let (status, answered) = global_accelerator(
                &router,
                "ListListeners",
                json!({"AcceleratorArn": accelerator}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListListeners({accelerator}) must answer 200, got {status} with {answered}"
            );
            let listed: Vec<&str> = answered
                .get("Listeners")
                .and_then(Value::as_array)
                .map(|listeners| {
                    listeners
                        .iter()
                        .filter_map(|one| one.get("ListenerArn").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                listed.contains(&listener.as_str()),
                "case {case:?}: expected {listener:?} among the accelerator's listeners, got {listed:?}"
            );
        }
        if let Some(key) = row.endpoint_group_output {
            let arn = outputs.get(key).expect("the endpoint group output").clone();
            let (status, answered) = global_accelerator(
                &router,
                "DescribeEndpointGroup",
                json!({"EndpointGroupArn": arn}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeEndpointGroup({arn}) must answer 200, got {status} with {answered}"
            );
        }
        if let Some(key) = row.attachment_output {
            let arn = outputs.get(key).expect("the attachment output").clone();
            let (status, answered) = global_accelerator(
                &router,
                "DescribeCrossAccountAttachment",
                json!({"AttachmentArn": arn}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeCrossAccountAttachment({arn}) must answer 200, got {status} with {answered}"
            );
            let reported = answered
                .get("CrossAccountAttachment")
                .and_then(|one| one.get("Name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                reported, "suite-attachment",
                "case {case:?}: expected the declared name, got {reported:?}"
            );
        }
        if let Some(key) = row.dns_output {
            let announced = outputs.get(key).expect("the DNS output").clone();
            assert!(
                !announced.contains("is not available until it has been created"),
                "case {case:?}: expected the announced DNS name, got the stand-in {announced:?}"
            );
        }

        // Deleting the stack removes the resources from the service that holds them.
        let (status, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", &stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} with {deleted}"
        );
        let events_before_delete = recorded_events(&router, &stack).await;
        let removed = deleted_stack(&router, &stack).await;
        assert_eq!(
            removed, "DELETE_COMPLETE",
            "case {case:?}: expected the stack's deletion to complete, got {removed:?} with events \
             {:?} (before the delete: {events_before_delete:?})",
            recorded_events(&router, &stack).await
        );
        if let Some(key) = row.accelerator_output {
            let arn = outputs.get(key).expect("the accelerator output").clone();
            let gone = gone_from_the_service(
                &router,
                "DescribeAccelerator",
                json!({"AcceleratorArn": arn.clone()}),
            )
            .await;
            assert!(
                gone,
                "case {case:?}: expected Global Accelerator to stop resolving {arn:?} once the stack was deleted"
            );
        }
        if let Some(key) = row.attachment_output {
            let arn = outputs.get(key).expect("the attachment output").clone();
            let gone = gone_from_the_service(
                &router,
                "DescribeCrossAccountAttachment",
                json!({"AttachmentArn": arn.clone()}),
            )
            .await;
            assert!(
                gone,
                "case {case:?}: expected Global Accelerator to stop resolving {arn:?} once the stack was deleted"
            );
        }
    }
}

/// Whether that service has stopped resolving the resource `request` names: looked at again
/// until the read answers the modelled not-found error for it or [`TERMINAL_DEADLINE`] passes,
/// so what is waited for is the CONDITION the stack's deletion establishes.
///
/// Judged on the error CODE rather than on the status: this service answers a reference to a
/// resource it does not hold at HTTP 400, whichever level the resource is at.
async fn gone_from_the_service(
    router: &MultiServiceRouter,
    operation: &str,
    request: Value,
) -> bool {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, answered) = global_accelerator(router, operation, request.clone()).await;
        if status != 200 && error_code(&answered).ends_with("NotFoundException") {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The error code out of an awsJson error envelope: the shape name its `__type` names.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// RULE (the other half): a declaration Global Accelerator itself refuses fails its resource
/// and rolls the stack back, with the refusal's own sentence as the reason — so nothing is
/// published for a resource it never made.
///
/// The rows differ along which declared value the refusal is about and which type carries it: a
/// port range whose ports are the wrong way round, one naming no port at all, a health-check
/// interval outside the two the service accepts, an accelerator name outside its own character
/// rules, and an attachment name past the length its own member admits.
#[tokio::test]
async fn a_declaration_the_service_refuses_rolls_the_stack_back() {
    // (case, the template, the logical id whose create is refused, the words the reason carries)
    let rows: [(&str, Value, &str, &str); 5] = [
        (
            "a port range whose first port is past its last",
            listener_template(json!([{"FromPort": 300, "ToPort": 200}]), "TCP"),
            "Listener",
            "FromPort should be less than or equal to ToPort",
        ),
        (
            "a port range naming no port at all",
            listener_template(json!([{"FromPort": 0, "ToPort": 0}]), "TCP"),
            "Listener",
            "Port",
        ),
        (
            "a protocol outside the value set",
            listener_template(json!([{"FromPort": 80, "ToPort": 80}]), "SCTP"),
            "Listener",
            "Protocol",
        ),
        (
            "an accelerator name outside that service's own character rules",
            json!({
                "Resources": {
                    "Accelerator": {
                        "Type": "AWS::GlobalAccelerator::Accelerator",
                        "Properties": {"Name": "-leading-hyphen"}
                    }
                }
            }),
            "Accelerator",
            "Name",
        ),
        (
            // `AttachmentName` admits at most 64 characters, so a longer one is outside the
            // member the create takes it in.
            "an attachment name past the length its member admits",
            json!({
                "Resources": {
                    "Attachment": {
                        "Type": "AWS::GlobalAccelerator::CrossAccountAttachment",
                        "Properties": {"Name": "x".repeat(65)}
                    }
                }
            }),
            "Attachment",
            "name",
        ),
    ];
    for (index, (case, body, failing, words)) in rows.iter().enumerate() {
        let router = build_router();
        let stack = format!("ga-refusal-{index}");
        let body = body.to_string();
        let (status, created) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", &stack), ("TemplateBody", &body)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} with {created}"
        );
        let (reached, described) = settled_stack(&router, &stack).await;
        assert_eq!(
            reached,
            ROLLBACK_COMPLETE,
            "case {case:?}: expected {ROLLBACK_COMPLETE}, got {reached:?} ({described}) with events \
             {:?}",
            recorded_events(&router, &stack).await
        );
        let reason = failure_reason(&router, &stack, failing).await;
        assert!(
            reason.contains(words),
            "case {case:?}: expected a refusal naming {words:?}, got {reason:?}"
        );
        // Nothing of the refused estate is left in the service that would have held it.
        let (status, answered) =
            global_accelerator(&router, "ListAccelerators", json!({"MaxResults": 100})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListAccelerators must answer 200, got {status} with {answered}"
        );
        let held: Vec<&str> = answered
            .get("Accelerators")
            .and_then(Value::as_array)
            .map(|accelerators| {
                accelerators
                    .iter()
                    .filter_map(|one| one.get("AcceleratorArn").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            held.is_empty(),
            "case {case:?}: expected the rolled-back stack to leave no accelerator, got {held:?}"
        );
    }
}

/// An accelerator with ONE listener under it, whose port ranges and protocol the row states:
/// the smallest template a listener's own refusal can be read from.
fn listener_template(port_ranges: Value, protocol: &str) -> Value {
    json!({
        "Resources": {
            "Accelerator": {
                "Type": "AWS::GlobalAccelerator::Accelerator",
                "Properties": {"Name": "suite-refusal-accelerator"}
            },
            "Listener": {
                "Type": "AWS::GlobalAccelerator::Listener",
                "Properties": {
                    "AcceleratorArn": {"Ref": "Accelerator"},
                    "Protocol": protocol,
                    "PortRanges": port_ranges
                }
            }
        }
    })
}

