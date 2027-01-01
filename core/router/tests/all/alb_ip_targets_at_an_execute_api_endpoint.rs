// SPDX-License-Identifier: CC0-1.0

//! An APPLICATION LOAD BALANCER whose `ip` target group holds the addresses of an `execute-api`
//! INTERFACE VPC ENDPOINT: what a client that sends a request to that load balancer is answered.
//!
//! RULE: an interface VPC endpoint IS its endpoint network interfaces — "(Interface endpoint) The
//! DNS entries for the endpoint" (`VpcEndpoint$DnsEntries`) resolve to exactly their private
//! addresses — so a connection a load balancer forwards to an `ip` registration naming one of
//! those addresses ARRIVES AT THE ENDPOINT, and is answered by the service the endpoint reaches
//! (`VpcEndpoint$ServiceName`) exactly as a request addressed to the endpoint's own name is. For
//! an `execute-api` endpoint that means API Gateway itself answers: a request that names a
//! deployed private REST API — the api id travelling in the `x-apigw-api-id` header, which is how
//! a request on a host that names the ENDPOINT rather than an api names one — is served by that
//! api's integration, and a request that names NO private api at all is REFUSED by the endpoint,
//! `403` with `{"message":"Forbidden"}` and the `ForbiddenException` class. Neither outcome is a
//! request left unanswered.
//!
//! This suite lives here rather than in one service's crate because the path spans three services
//! on one engine: the endpoint and its interfaces are EC2's, the load balancer, its target group
//! and the forward are Elastic Load Balancing's, and the api, its stage and its refusal are API
//! Gateway's — and the rule is only observable end to end, as the status a client of the load
//! balancer's own address is answered with.
//!
//! Every row drives the SAME request shape and varies only what it says about the api, which is
//! what the rule generalises over: the api id the request names (a deployed private api's, none at
//! all, one no api of the account has), the path it asks for (the stage's resource, the root), and
//! which of the endpoint's two interfaces the forward reaches — the load balancer's own rotation
//! takes a different one each time, so the served row is driven once per registration.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on a sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::elbv2_network_resolution::{ec2, ec2_ok, elbv2, BOOT_STACK_SIZE, REGION};
use crate::query_wire::{block_of, element, elements, members_of, target_health_of};

/// How long a readiness poll here is given before it is called a non-convergence.
///
/// Every transition in this chain is owed one of its service's own transition spans, so several
/// seconds is an ample margin on a loaded machine while still failing fast if a resource never
/// moves at all. Nothing here sleeps FOR a transition: each poll looks again.
const POLL_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a poll waits between reads — this only bounds how often the store is asked.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The one value the private api's `MOCK` integration answers with, so a refusal that carried it
/// would be caught.
const NONCE: &str = "a41f7c";

/// The stage the private api is deployed to, and the resource it serves.
const STAGE: &str = "s";
const RESOURCE_PATH: &str = "whoami";

/// An api id no api of this account has: 10 lowercase alphanumerics, as API Gateway mints one.
const UNKNOWN_API: &str = "zzzz999999";

/// One HTTP answer off the load balancer's own address: the status, the fields it carried and its
/// body.
#[derive(Debug)]
struct Answered {
    status: u16,
    /// The `x-amzn-ErrorType` field, which is the class API Gateway states a refusal in; empty
    /// where the answer carried none.
    error_type: String,
    body: String,
}

/// One API Gateway control-plane call, driven over the service's own restJson1 endpoint.
fn apigw(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    method: &str,
    path: &str,
    body: Option<&str>,
    expected: u16,
    case: &str,
) -> String {
    let host = format!("apigateway.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/apigateway\
                 /aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body.unwrap_or_default().to_string()))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, expected,
        "case {case:?}: expected HTTP {expected} from {method} {path}, got {status} with {text}"
    );
    text
}

/// One member of a JSON body, or a panic naming the case.
fn json_member(case: &str, body: &str, member: &str) -> String {
    let parsed: Value = serde_json::from_str(body)
        .unwrap_or_else(|error| panic!("case {case:?}: {error} reading {body}"));
    parsed
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member:?} in {body}"))
        .to_string()
}

/// One anonymous GET sent to the load balancer's own published address, carrying `headers`.
///
/// Anonymous on purpose: a client reaching a private api through a load balancer in front of the
/// endpoint carries no AWS credential, and the method under test authorizes nobody
/// (`authorizationType` `NONE`), which is the case a private api's resource policy is the only
/// grant for.
fn through_the_load_balancer(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    dns_name: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Answered {
    let mut builder = http::Request::builder()
        .method("GET")
        .uri(format!("http://{dns_name}{path}"))
        .header("host", dns_name);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    Answered {
        status: response.status().as_u16(),
        error_type: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// Poll `read` until `settled` holds of what it answers, and answer that.
///
/// Nothing is nudged between reads, and the wait is taken ON `runtime` because the in-process work
/// the services own — a load balancer's own health-check clock among it — runs only while that
/// runtime is being driven.
fn poll_until<R>(
    case: &str,
    runtime: &tokio::runtime::Runtime,
    mut read: impl FnMut() -> R,
    settled: impl Fn(&R) -> bool,
) -> R
where
    R: std::fmt::Debug,
{
    let deadline = Instant::now() + POLL_TIMEOUT;
    loop {
        let answer = read();
        if settled(&answer) {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the clock owed this move and it never came; last read {answer:?}"
        );
        crate::sized_thread::driving(runtime, async {
            ::tokio::time::sleep(POLL_INTERVAL).await;
        });
    }
}

/// The resource policy that admits `execute-api:Invoke` only from `endpoint`, which is the
/// document a private api pinned to its own interface endpoint carries.
fn pinned_policy(endpoint: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":\"*\",\"Action\":\"execute-api:Invoke\",\
         \"Resource\":\"execute-api:/*\",\"Condition\":{{\"StringEquals\":\
         {{\"aws:SourceVpce\":\"{endpoint}\"}}}}}}]}}"
    )
}

#[test]
fn an_alb_with_endpoint_ip_targets_serves_or_refuses_a_private_rest_api() {
    crate::sized_thread::on_a_sized_thread(
        "alb-ip-targets-at-an-execute-api-endpoint",
        BOOT_STACK_SIZE,
        || {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");

            // -----------------------------------------------------------------
            // The network the endpoint and the load balancer share.
            // -----------------------------------------------------------------
            let vpc = element(
                &ec2_ok(&router, &runtime, "CreateVpc", &[("CidrBlock", "10.71.0.0/16")]),
                "vpcId",
            );
            let subnets: Vec<String> =
                [("10.71.1.0/24", "us-west-2a"), ("10.71.2.0/24", "us-west-2b")]
                    .iter()
                    .map(|(cidr, zone)| {
                        element(
                            &ec2_ok(
                                &router,
                                &runtime,
                                "CreateSubnet",
                                &[
                                    ("VpcId", vpc.as_str()),
                                    ("CidrBlock", cidr),
                                    ("AvailabilityZone", zone),
                                ],
                            ),
                            "subnetId",
                        )
                    })
                    .collect();
            let group = element(
                &ec2_ok(
                    &router,
                    &runtime,
                    "CreateSecurityGroup",
                    &[
                        ("GroupName", "alb-execute-api-endpoint"),
                        ("GroupDescription", "the endpoint and the load balancer"),
                        ("VpcId", vpc.as_str()),
                    ],
                ),
                "groupId",
            );
            // The endpoint answers HTTPS, so the group admits that port from the VPC's own range —
            // which is where the load balancer's own node interfaces sit.
            let ingress = ec2(
                &router,
                &runtime,
                "AuthorizeSecurityGroupIngress",
                &[
                    ("GroupId", group.as_str()),
                    ("IpPermissions.1.IpProtocol", "tcp"),
                    ("IpPermissions.1.FromPort", "443"),
                    ("IpPermissions.1.ToPort", "443"),
                    ("IpPermissions.1.IpRanges.1.CidrIp", "10.71.0.0/16"),
                ],
            );
            assert_eq!(
                ingress.status, 200,
                "case \"443 from the VPC's own range\": expected 200, got {ingress:?}"
            );

            // -----------------------------------------------------------------
            // The interface endpoint, and the addresses its interfaces hold.
            // -----------------------------------------------------------------
            let created = ec2_ok(
                &router,
                &runtime,
                "CreateVpcEndpoint",
                &[
                    ("VpcId", vpc.as_str()),
                    ("ServiceName", &format!("com.amazonaws.{REGION}.execute-api")),
                    ("VpcEndpointType", "Interface"),
                    ("SubnetId.1", subnets[0].as_str()),
                    ("SubnetId.2", subnets[1].as_str()),
                    ("SecurityGroupId.1", group.as_str()),
                    ("PrivateDnsEnabled", "false"),
                ],
            );
            let endpoint = element(&created, "vpcEndpointId");
            let describe_endpoint = || {
                let body = ec2_ok(
                    &router,
                    &runtime,
                    "DescribeVpcEndpoints",
                    &[("VpcEndpointId.1", endpoint.as_str())],
                );
                (element(&body, "state"), body)
            };
            let (state, described) = poll_until(
                "the endpoint reaches available with nobody calling in between",
                &runtime,
                describe_endpoint,
                |(state, _)| state == "available",
            );
            assert_eq!(
                state, "available",
                "case \"the endpoint's terminal state\": got {described}"
            );
            let interfaces: Vec<String> = block_of(&described, "networkInterfaceIdSet")
                .map(|set| elements(set, "item"))
                .unwrap_or_default();
            assert_eq!(
                interfaces.len(),
                subnets.len(),
                "case \"one endpoint network interface per subnet\": got {described}"
            );
            let addresses: Vec<String> = interfaces
                .iter()
                .map(|network_interface| {
                    let reported = ec2_ok(
                        &router,
                        &runtime,
                        "DescribeNetworkInterfaces",
                        &[("NetworkInterfaceId.1", network_interface.as_str())],
                    );
                    element(&reported, "privateIpAddress")
                })
                .collect();

            // -----------------------------------------------------------------
            // The internal Application Load Balancer in front of those addresses.
            // -----------------------------------------------------------------
            let balanced = elbv2(
                &router,
                &runtime,
                "CreateLoadBalancer",
                &[
                    ("Name", "alb-execute-api"),
                    ("Scheme", "internal"),
                    ("Type", "application"),
                    ("Subnets.member.1", subnets[0].as_str()),
                    ("Subnets.member.2", subnets[1].as_str()),
                    ("SecurityGroups.member.1", group.as_str()),
                ],
            );
            assert_eq!(
                balanced.status, 200,
                "case \"an internal application load balancer\": expected 200, got {balanced:?}"
            );
            let load_balancer_arn = element(&balanced.text, "LoadBalancerArn");
            let dns_name = element(&balanced.text, "DNSName");

            let target_group = elbv2(
                &router,
                &runtime,
                "CreateTargetGroup",
                &[
                    ("Name", "alb-execute-api-targets"),
                    ("TargetType", "ip"),
                    ("Protocol", "HTTPS"),
                    ("Port", "443"),
                    ("VpcId", vpc.as_str()),
                ],
            );
            assert_eq!(
                target_group.status, 200,
                "case \"an ip target group in the endpoint's VPC\": expected 200, got \
                 {target_group:?}"
            );
            let target_group_arn = element(&target_group.text, "TargetGroupArn");
            let registered = elbv2(
                &router,
                &runtime,
                "RegisterTargets",
                &[
                    ("TargetGroupArn", target_group_arn.as_str()),
                    ("Targets.member.1.Id", addresses[0].as_str()),
                    ("Targets.member.1.Port", "443"),
                    ("Targets.member.2.Id", addresses[1].as_str()),
                    ("Targets.member.2.Port", "443"),
                ],
            );
            assert_eq!(
                registered.status, 200,
                "case \"the endpoint's own addresses as ip targets\": expected 200, got \
                 {registered:?}"
            );
            let listener = elbv2(
                &router,
                &runtime,
                "CreateListener",
                &[
                    ("LoadBalancerArn", load_balancer_arn.as_str()),
                    ("Protocol", "HTTP"),
                    ("Port", "80"),
                    ("DefaultActions.member.1.Type", "forward"),
                    (
                        "DefaultActions.member.1.TargetGroupArn",
                        target_group_arn.as_str(),
                    ),
                ],
            );
            assert_eq!(
                listener.status, 200,
                "case \"an HTTP listener forwarding to those targets\": expected 200, got \
                 {listener:?}"
            );
            let describe_health = || {
                let health = elbv2(
                    &router,
                    &runtime,
                    "DescribeTargetHealth",
                    &[("TargetGroupArn", target_group_arn.as_str())],
                );
                assert_eq!(
                    health.status, 200,
                    "case \"the targets' health\": expected 200, got {health:?}"
                );
                members_of(&health.text)
                    .into_iter()
                    .flat_map(|description| elements(target_health_of(description), "State"))
                    .collect::<Vec<String>>()
            };
            let states = poll_until(
                "both endpoint targets become healthy with nobody calling in between",
                &runtime,
                describe_health,
                |states| {
                    states.len() == 2 && states.iter().all(|state| state == "healthy")
                },
            );
            assert_eq!(
                states,
                vec!["healthy".to_string(), "healthy".to_string()],
                "case \"the targets' terminal health\": got {states:?}"
            );

            // -----------------------------------------------------------------
            // The PRIVATE api behind the endpoint.
            // -----------------------------------------------------------------
            let api_body = apigw(
                &router,
                &runtime,
                "POST",
                "/restapis",
                Some(
                    &serde_json::json!({
                        "name": "alb-execute-api-private",
                        "endpointConfiguration": { "types": ["PRIVATE"] },
                    })
                    .to_string(),
                ),
                201,
                "the private api",
            );
            let api = json_member("the private api", &api_body, "id");
            let root = json_member("the private api", &api_body, "rootResourceId");
            let resource = apigw(
                &router,
                &runtime,
                "POST",
                &format!("/restapis/{api}/resources/{root}"),
                Some(&serde_json::json!({ "pathPart": RESOURCE_PATH }).to_string()),
                201,
                "the api's whoami resource",
            );
            let resource_id = json_member("the api's whoami resource", &resource, "id");
            let method_path = format!("/restapis/{api}/resources/{resource_id}/methods/GET");
            apigw(
                &router,
                &runtime,
                "PUT",
                &method_path,
                Some(&serde_json::json!({ "authorizationType": "NONE" }).to_string()),
                201,
                "the method",
            );
            apigw(
                &router,
                &runtime,
                "PUT",
                &format!("{method_path}/integration"),
                Some(
                    &serde_json::json!({
                        "type": "MOCK",
                        "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
                    })
                    .to_string(),
                ),
                201,
                "the MOCK integration",
            );
            apigw(
                &router,
                &runtime,
                "PUT",
                &format!("{method_path}/responses/200"),
                Some("{}"),
                201,
                "the method response",
            );
            let served_body = format!("{{\"m\":\"{NONCE}\"}}");
            apigw(
                &router,
                &runtime,
                "PUT",
                &format!("{method_path}/integration/responses/200"),
                Some(
                    &serde_json::json!({
                        "responseTemplates": { "application/json": served_body },
                    })
                    .to_string(),
                ),
                201,
                "the integration response",
            );
            apigw(
                &router,
                &runtime,
                "PATCH",
                &format!("/restapis/{api}"),
                Some(
                    &serde_json::json!({
                        "patchOperations": [{
                            "op": "replace",
                            "path": "/policy",
                            "value": pinned_policy(&endpoint),
                        }],
                    })
                    .to_string(),
                ),
                200,
                "the policy pinned to the endpoint the targets belong to",
            );
            apigw(
                &router,
                &runtime,
                "POST",
                &format!("/restapis/{api}/deployments"),
                Some(&serde_json::json!({ "stageName": STAGE }).to_string()),
                201,
                "the deployment",
            );

            // -----------------------------------------------------------------
            // What a client of the load balancer's own address is answered.
            // -----------------------------------------------------------------
            let invoke_path = format!("/{STAGE}/{RESOURCE_PATH}");
            // (case, the path asked for, the api id the request names, the status expected)
            let rows: &[(&str, &str, Option<&str>, u16)] = &[
                (
                    "a request naming the deployed private api by header",
                    invoke_path.as_str(),
                    Some(api.as_str()),
                    200,
                ),
                (
                    "the same request again, which the rotation sends to the other interface",
                    invoke_path.as_str(),
                    Some(api.as_str()),
                    200,
                ),
                (
                    "a third request, back at the first interface",
                    invoke_path.as_str(),
                    Some(api.as_str()),
                    200,
                ),
                (
                    "a request naming no private api at all",
                    invoke_path.as_str(),
                    None,
                    403,
                ),
                ("a request for the root naming no api", "/", None, 403),
                (
                    "a request naming an api id no api of the account has",
                    invoke_path.as_str(),
                    Some(UNKNOWN_API),
                    403,
                ),
            ];
            for (case, path, named, expected) in rows {
                let headers: Vec<(&str, &str)> = named
                    .map(|api_id| vec![("x-apigw-api-id", api_id)])
                    .unwrap_or_default();
                // The SAME request addressed to the endpoint's own DNS name, which is where the
                // load balancer's own leg is addressed: the two answers must agree, because the
                // forward's whole effect is that the request arrives at that endpoint.
                let directly = through_the_load_balancer(
                    &router,
                    &runtime,
                    &format!("{endpoint}.execute-api.{REGION}.vpce.amazonaws.com"),
                    path,
                    &headers,
                );
                assert_eq!(
                    directly.status, *expected,
                    "case {case:?}: expected HTTP {expected} at the endpoint's own name, got \
                     {directly:?}"
                );
                let answered =
                    through_the_load_balancer(&router, &runtime, &dns_name, path, &headers);
                assert_eq!(
                    answered.status, *expected,
                    "case {case:?}: expected HTTP {expected} through the load balancer, got \
                     {answered:?}"
                );
                if *expected == 200 {
                    assert_eq!(
                        answered.body, served_body,
                        "case {case:?}: expected the api's integration body, got {answered:?}"
                    );
                } else {
                    assert_eq!(
                        answered.body, r#"{"message":"Forbidden"}"#,
                        "case {case:?}: expected the endpoint's own refusal, got {answered:?}"
                    );
                    assert_eq!(
                        answered.error_type, "ForbiddenException",
                        "case {case:?}: expected the refusal's own class, got {answered:?}"
                    );
                    assert!(
                        !answered.body.contains(NONCE),
                        "case {case:?}: a refusal must carry none of the api's body, got \
                         {answered:?}"
                    );
                }
            }
        },
    );
}
