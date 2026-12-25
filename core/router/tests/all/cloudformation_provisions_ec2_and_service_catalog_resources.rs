// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::EC2::InstanceConnectEndpoint` and the three
//! further `AWS::ServiceCatalog::*` types deploys: each resource is created in the service that
//! OWNS it, the stack publishes the identity that service minted, and deleting the stack takes
//! every one of them away.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! what the stack publishes is what that service answered, and `Template format error:
//! Unrecognized resource types` is reserved for a type that genuinely is not a registered
//! resource type.** Three crates have to agree for that to hold (CloudFormation submits the
//! template and makes the calls, Amazon EC2 and AWS Service Catalog serve them), so the suite
//! lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which service owns the declared type,
//! whether that service MINTS the resource's identity (the endpoint's `eice-…` id and the tag
//! option's `Id`) or the declaration is what identifies it (both associations), and whether the
//! create leaves the resource in a transient state the clock owes a move out of (the endpoint's
//! `create-in-progress`, against the others, which are complete when their call answers).
//!
//! Nothing here waits a fixed time: every wait polls the condition it is waiting for until it
//! holds or a generous deadline passes ([`settled_stack`], [`poll_until`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stacks belong to.
const REGION: &str = "us-east-1";

/// How long a clock-owed transition is waited for before the wait is a failure: generously
/// more than the spans a stack and these services owe, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// AWS Service Catalog's `X-Amz-Target` prefix, from its model (service shape
/// `AWS242ServiceCatalogService`, protocol `awsJson1_1`).
const SERVICE_CATALOG_TARGET_PREFIX: &str = "AWS242ServiceCatalogService";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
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
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon EC2 action over its ec2Query wire.
async fn ec2(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS Service Catalog operation over its awsJson1_1 wire.
async fn service_catalog(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("servicecatalog.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{SERVICE_CATALOG_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization("servicecatalog"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment STOPS in.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, and answer that body.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    poll_until(case, "the stack to rest in a terminal status", || async {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return (false, format!("HTTP {status} from DescribeStacks: {body}"));
        }
        let settled = opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it));
        (settled, body)
    })
    .await
}

/// Create a stack and wait for it to settle, answering the `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — each declared type is one a \
         template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the types to be recognised, got {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// The output `key` the settled stack publishes.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// The template that declares an EC2 Instance Connect Endpoint in a VPC of its own, publishing
/// the id Amazon EC2 minted for it and the subnet it was placed in.
fn endpoint_template(preserve_client_ip: bool) -> String {
    json!({
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": {"CidrBlock": "10.20.0.0/16"}
            },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "Vpc"},
                    "CidrBlock": "10.20.1.0/24"
                }
            },
            "Endpoint": {
                "Type": "AWS::EC2::InstanceConnectEndpoint",
                "Properties": {
                    "SubnetId": {"Ref": "Subnet"},
                    "PreserveClientIp": preserve_client_ip,
                    "Tags": [{"Key": "estate", "Value": "connect"}]
                }
            }
        },
        "Outputs": {
            "EndpointId": {"Value": {"Ref": "Endpoint"}},
            "EndpointState": {"Value": {"Fn::GetAtt": ["Endpoint", "State"]}},
            "EndpointDnsName": {"Value": {"Fn::GetAtt": ["Endpoint", "DnsName"]}},
            "SubnetId": {"Value": {"Ref": "Subnet"}}
        }
    })
    .to_string()
}

/// Whether Amazon EC2 still holds the endpoint `id` in a state it SERVES — one it has not
/// finished taking down — and what it reports for it.
///
/// A take-down leaves the record behind in the terminal `delete-complete` state of
/// `Ec2InstanceConnectEndpointState` rather than removing it, which is what that state is for,
/// so an endpoint reported there is one the delete is through for.
async fn reported_endpoint(router: &MultiServiceRouter, id: &str) -> (bool, String) {
    let (status, body) = ec2(
        router,
        "DescribeInstanceConnectEndpoints",
        &[("InstanceConnectEndpointId.1", id)],
    )
    .await;
    let held = status == 200
        && body.contains(id)
        && !body.contains("<state>delete-complete</state>");
    (held, body)
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_endpoint_amazon_ec2_minted() {
    // The rows differ along the one scalar the declaration states about the endpoint, which the
    // owning service reports back.
    let rows: &[(&str, &str, bool)] = &[
        (
            "the client's own address preserved",
            "eice-estate-preserved",
            true,
        ),
        (
            "the network interface's address used",
            "eice-estate-interface",
            false,
        ),
    ];
    for (case, stack_name, preserve_client_ip) in rows {
        let router = build_router();
        let body =
            create_and_settle(&router, case, stack_name, &endpoint_template(*preserve_client_ip))
                .await;
        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the endpoint to deploy, got {body} with events {events}"
        );

        // `Ref` is the `eice-…` id Amazon EC2 minted, which no naming rule could compute.
        let id = published(case, &body, "EndpointId");
        assert!(
            id.starts_with("eice-"),
            "case {case:?}: expected the published id to be the minted `eice-…` id, got {id:?}"
        );
        // ...and the identifier the stack published is one the OWNING service resolves.
        let (held, reported) = reported_endpoint(&router, &id).await;
        assert!(
            held,
            "case {case:?}: expected Amazon EC2 to hold the endpoint the stack published \
             ({id:?}), got {reported}"
        );
        assert!(
            reported.contains(&format!(
                "<preserveClientIp>{preserve_client_ip}</preserveClientIp>"
            )),
            "case {case:?}: expected the declared PreserveClientIp to reach the endpoint, got \
             {reported}"
        );
        assert!(
            reported.contains(&format!(
                "<subnetId>{}</subnetId>",
                published(case, &body, "SubnetId")
            )),
            "case {case:?}: expected the endpoint to sit in the declared subnet, got {reported}"
        );
        // The state the stack publishes is the one that service reports now that the endpoint
        // is up, not the `create-in-progress` its create answered with.
        assert_eq!(
            published(case, &body, "EndpointState"),
            "create-complete",
            "case {case:?}: expected the published State to be the settled one, got {body}"
        );
        assert!(
            published(case, &body, "EndpointDnsName").contains(&id),
            "case {case:?}: expected the published DnsName to name the endpoint, got {body}"
        );

        // ...and the stack's own deletion takes the endpoint away.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let router_ref = &router;
        let id_for_poll = id.clone();
        poll_until(case, "Amazon EC2 to let the endpoint go", || {
            let id = id_for_poll.clone();
            async move {
                let (held, reported) = reported_endpoint(router_ref, &id).await;
                (!held, reported)
            }
        })
        .await;
    }
}

/// The template that declares a Service Catalog portfolio, a tag option, the binding of the one
/// to the other, and a principal's access to the portfolio.
fn service_catalog_template(active: bool, principal_arn: &str) -> String {
    json!({
        "Resources": {
            "Portfolio": {
                "Type": "AWS::ServiceCatalog::Portfolio",
                "Properties": {
                    "DisplayName": "estate-portfolio",
                    "ProviderName": "platform"
                }
            },
            "Option": {
                "Type": "AWS::ServiceCatalog::TagOption",
                "Properties": {
                    "Key": "costcenter",
                    "Value": "4711",
                    "Active": active
                }
            },
            "OptionAssociation": {
                "Type": "AWS::ServiceCatalog::TagOptionAssociation",
                "Properties": {
                    "ResourceId": {"Ref": "Portfolio"},
                    "TagOptionId": {"Ref": "Option"}
                }
            },
            "PrincipalAssociation": {
                "Type": "AWS::ServiceCatalog::PortfolioPrincipalAssociation",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "PrincipalARN": principal_arn,
                    "PrincipalType": "IAM"
                }
            }
        },
        "Outputs": {
            "PortfolioId": {"Value": {"Ref": "Portfolio"}},
            "TagOptionId": {"Value": {"Ref": "Option"}}
        }
    })
    .to_string()
}

#[tokio::test]
async fn a_deployed_stack_applies_the_tag_options_and_grants_service_catalog_recorded() {
    // The rows differ along whether the declaration asks for an ACTIVE option — which is a
    // second call of that service, its create making every option active — and along the
    // principal the portfolio's access is granted to.
    let rows: &[(&str, &str, bool, &str)] = &[
        (
            "an active option and a role principal",
            "servicecatalog-estate-active",
            true,
            "arn:aws:iam::000000000000:role/Deployers",
        ),
        (
            "an inactive option and a user principal",
            "servicecatalog-estate-inactive",
            false,
            "arn:aws:iam::000000000000:user/auditor",
        ),
    ];
    for (case, stack_name, active, principal_arn) in rows {
        let router = build_router();
        let template = service_catalog_template(*active, principal_arn);
        let body = create_and_settle(&router, case, stack_name, &template).await;
        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the estate to deploy, got {body} with events {events}"
        );

        let portfolio_id = published(case, &body, "PortfolioId");
        let tag_option_id = published(case, &body, "TagOptionId");

        // The tag option the stack published is one Service Catalog really holds, carrying the
        // key, the value and the active flag the declaration asked for.
        let (status, reported) = service_catalog(
            &router,
            "DescribeTagOption",
            &json!({"Id": tag_option_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Service Catalog to hold the tag option the stack published \
             ({tag_option_id:?}), got {status} with {reported}"
        );
        let detail = reported
            .get("TagOptionDetail")
            .unwrap_or_else(|| panic!("case {case:?}: no TagOptionDetail in {reported}"));
        assert_eq!(
            (
                detail.get("Key").and_then(Value::as_str),
                detail.get("Value").and_then(Value::as_str),
                detail.get("Active").and_then(Value::as_bool),
            ),
            (Some("costcenter"), Some("4711"), Some(*active)),
            "case {case:?}: expected the declared key, value and active flag, got {detail}"
        );

        // The binding the stack recorded is one that service reports for the option.
        let (status, resources) = service_catalog(
            &router,
            "ListResourcesForTagOption",
            &json!({"TagOptionId": tag_option_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListResourcesForTagOption, got {status} with \
             {resources}"
        );
        let bound = resources
            .get("ResourceDetails")
            .and_then(Value::as_array)
            .is_some_and(|details| {
                details
                    .iter()
                    .any(|detail| detail.get("Id").and_then(Value::as_str) == Some(&portfolio_id))
            });
        assert!(
            bound,
            "case {case:?}: expected the portfolio {portfolio_id:?} among the option's \
             resources, got {resources}"
        );

        // ...and so is the access the portfolio grants the principal.
        let (status, principals) = service_catalog(
            &router,
            "ListPrincipalsForPortfolio",
            &json!({"PortfolioId": portfolio_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListPrincipalsForPortfolio, got {status} with \
             {principals}"
        );
        let granted = principals
            .get("Principals")
            .and_then(Value::as_array)
            .is_some_and(|listed| {
                listed.iter().any(|principal| {
                    principal.get("PrincipalARN").and_then(Value::as_str) == Some(*principal_arn)
                })
            });
        assert!(
            granted,
            "case {case:?}: expected the principal {principal_arn:?} among the portfolio's \
             principals, got {principals}"
        );

        // The stack's own deletion takes the option and both bindings away.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let router_ref = &router;
        let option_for_poll = tag_option_id.clone();
        poll_until(case, "Service Catalog to let the tag option go", || {
            let id = option_for_poll.clone();
            async move {
                let (status, reported) =
                    service_catalog(router_ref, "DescribeTagOption", &json!({"Id": id})).await;
                (status != 200, format!("HTTP {status} with {reported}"))
            }
        })
        .await;
        let portfolio_for_poll = portfolio_id.clone();
        poll_until(case, "Service Catalog to let the grant go", || {
            let id = portfolio_for_poll.clone();
            async move {
                let (status, principals) = service_catalog(
                    router_ref,
                    "ListPrincipalsForPortfolio",
                    &json!({"PortfolioId": id}),
                )
                .await;
                let gone = status != 200
                    || principals
                        .get("Principals")
                        .and_then(Value::as_array)
                        .is_none_or(Vec::is_empty);
                (gone, format!("HTTP {status} with {principals}"))
            }
        })
        .await;
    }
}
