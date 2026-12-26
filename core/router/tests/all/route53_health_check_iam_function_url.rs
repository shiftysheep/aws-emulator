// SPDX-License-Identifier: CC0-1.0

//! What Route 53's health checkers report about an HTTPS health check whose endpoint is an AWS
//! Lambda function URL that admits only SIGNED callers — end to end over the assembled router,
//! with request authentication on.
//!
//! RULE: **a health checker's probe is an anonymous HTTP request to the endpoint the
//! configuration names, so what it observes is what that endpoint serves a caller holding no
//! credential: a function URL whose `AuthType` is `AWS_IAM` answers such a request `403
//! Forbidden`, and every checker of the health check reports that answer as its
//! `StatusReport$Status` — the status, its reason phrase and the address the checker resolved
//! the endpoint to — which `GetHealthCheckStatus` and `GetHealthCheckLastFailureReason` both
//! report, one observation per health-checking Region, each under that checker's own published
//! address.**
//!
//! Two services have to agree for that to hold (Lambda serves the probed endpoint and refuses
//! the unsigned caller, Route 53 probes it and publishes what its checkers saw), and the refusal
//! only happens on a router that VERIFIES signatures, so the suite lives here: a crate-local
//! suite can only ever see one side of it. The Route 53 crate's own `endpoint_probe` tables pin
//! the description a rejected answer is reported as over every status and endpoint form; what
//! only this suite reaches is a real endpoint of this emulator rejecting a real probe.
//!
//! The companion half of the same scenario is the CALCULATED parent: a health check that
//! aggregates this one has no endpoint and no checkers of its own, so both observation readers
//! refuse it — before and after its child's checkers have reported.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode, unescape};

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-east-1";

/// The function the URL below is published for, and the execution role it declares.
const FUNCTION: &str = "iam-guarded-url";
const ROLE: &str = "lambda-exec";

/// The `AuthType` the published URL carries: "set to `AWS_IAM` if you want to restrict access to
/// authenticated users only" (`CreateFunctionUrlConfig$AuthType`), which is what makes the
/// checkers' unsigned probe a request the endpoint does not admit.
const IAM_AUTH_TYPE: &str = "AWS_IAM";

/// The probe cadence and threshold the health check is created with, as the scenario sets them.
const REQUEST_INTERVAL: i64 = 30;
const FAILURE_THRESHOLD: i64 = 1;

/// The status an `AWS_IAM` function URL answers a caller it does not admit, and the reason
/// phrase the status line names it by.
const FORBIDDEN_STATUS: u16 = 403;
const FORBIDDEN_REASON: &str = "Forbidden";

/// How many health-checking Regions have to report before the scenario is satisfied: the
/// recorded behaviour names at least three distinct ones.
const REPORTING_REGIONS: usize = 3;

/// How long the suite waits for the checkers to publish what they observed, and how often it
/// looks meanwhile. Generous on purpose: what is waited for is the emulator's own accelerated
/// probe schedule, and the deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The credential every call below signs with: the pair this process publishes once request
/// authentication is on.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(
        &self,
        request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        crate::sigv4_request_signing::signed_request(
            request,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        )
    }
}

/// One signed Lambda `restJson1` call: its status and its parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    signer: &Signer,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let host = format!("lambda.{REGION}.amazonaws.com");
    let payload = body.map(|value| value.to_string().into_bytes()).unwrap_or_default();
    let built = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, "lambda").into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One signed Route 53 `restXml` call: its status and its body as text.
async fn route53(
    router: &MultiServiceRouter,
    signer: &Signer,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let host = "route53.amazonaws.com";
    let built = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/xml")
        .body(body.as_bytes().to_vec())
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, "route53").into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One signed form-encoded (query-protocol) call, as its status and its XML body.
async fn query(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let built = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, signing_name).into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// The execution role the function declares, created in IAM so Lambda can resolve it: a role
/// Lambda itself may assume, which is what `CreateFunction` holds its `Role` against.
async fn created_role(router: &MultiServiceRouter, signer: &Signer) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = query(
        router,
        signer,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", ROLE),
            ("AssumeRolePolicyDocument", trust.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: creating the execution role must answer 200, got {status} with {created}"
    );
    element(&created, "Arn")
}

/// Create the function the URL is published for, and publish that URL with
/// [`IAM_AUTH_TYPE`]; answer the `FunctionUrl` the control plane reports for it.
async fn published_function_url(router: &MultiServiceRouter, signer: &Signer) -> String {
    let role = created_role(router, signer).await;
    let (status, created) = lambda(
        router,
        signer,
        "POST",
        "/2015-03-31/functions",
        Some(&json!({
            "FunctionName": FUNCTION,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            // What the package holds is immaterial: an unadmitted caller is refused before
            // anything runs.
            "Code": {"ZipFile": "UEsDBAoAAAAAAAAAAAA="},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: creating the function must answer 201, got {status} with {created}"
    );
    let (status, url) = lambda(
        router,
        signer,
        "POST",
        &format!("/2021-10-31/functions/{FUNCTION}/url"),
        Some(&json!({ "AuthType": IAM_AUTH_TYPE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: publishing the function URL must answer 201, got {status} with {url}"
    );
    let announced = url
        .get("FunctionUrl")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: the created URL must carry a FunctionUrl, got {url}"))
        .to_string();
    announced
}

/// Where a client that holds nothing but `url` dials it: the host, the port and the path the
/// announced value names — the three members a health check's configuration carries, read off
/// the published endpoint exactly as a client following it does.
fn addressed(url: &str) -> (String, i64, String) {
    let rest = url
        .split_once("://")
        .map(|(_scheme, rest)| rest)
        .unwrap_or(url);
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|digit| digit.is_ascii_digit()) => (
            host.to_string(),
            port.parse::<i64>().expect("a numeric port"),
        ),
        // A published value carrying no port is reached on the port its scheme is served on,
        // which is what a health check of an HTTPS endpoint names.
        _ => (authority.to_string(), 443),
    };
    (host, port, path)
}

/// Create the HTTPS health check of `host`/`port`/`path` and answer its id.
async fn created_health_check(
    router: &MultiServiceRouter,
    signer: &Signer,
    reference: &str,
    config: &str,
) -> String {
    let (status, created) = route53(
        router,
        signer,
        "POST",
        "/2013-04-01/healthcheck",
        &format!(
            "<CreateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <CallerReference>{reference}</CallerReference>\
             <HealthCheckConfig>{config}</HealthCheckConfig>\
             </CreateHealthCheckRequest>"
        ),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: creating the health check {reference} must answer 201, got {status} with {created}"
    );
    element(&created, "Id")
}

/// What `GetHealthCheckLastFailureReason` reports for `id`: its status, and the
/// `(Region, IPAddress, Status)` of every observation it carries.
async fn last_failure_reason(
    router: &MultiServiceRouter,
    signer: &Signer,
    id: &str,
) -> (u16, String, Vec<(String, String, String)>) {
    let (status, body) = route53(
        router,
        signer,
        "GET",
        &format!("/2013-04-01/healthcheck/{id}/lastfailurereason"),
        "",
    )
    .await;
    let observations: Vec<(String, String, String)> = elements(&body, "Region")
        .into_iter()
        .zip(elements(&body, "IPAddress"))
        .zip(elements(&body, "Status"))
        .map(|((region, address), status)| (region, address, status))
        .collect();
    (status, body, observations)
}

/// RULE (above): the checkers of a health check pointed at an `AWS_IAM` function URL report the
/// 403 that endpoint answers their unsigned probe with, naming the address they reached it at —
/// while the CALCULATED parent that aggregates the check is refused both readers of per-checker
/// observations, because it has no checkers of its own.
#[test]
fn the_checkers_of_an_iam_function_url_report_the_forbidden_answer_they_were_served() {
    std::thread::Builder::new()
        .name("route53-health-check-iam-function-url".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

async fn drive() {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Request authentication ON, as the emulator serves traffic: every call below carries this
    // process's own signature, and the checkers' probe carries none — which is what the
    // endpoint's `AuthType` decides on.
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    let url = published_function_url(&router, &signer).await;
    let (host, port, path) = addressed(&url);
    let child = created_health_check(
        &router,
        &signer,
        "iam-function-url-child",
        &format!(
            "<Type>HTTPS</Type><FullyQualifiedDomainName>{host}</FullyQualifiedDomainName>\
             <Port>{port}</Port><ResourcePath>{path}</ResourcePath><EnableSNI>true</EnableSNI>\
             <RequestInterval>{REQUEST_INTERVAL}</RequestInterval>\
             <FailureThreshold>{FAILURE_THRESHOLD}</FailureThreshold>"
        ),
    )
    .await;

    // The oracle the checkers are compared against: what that endpoint really serves a caller
    // holding no credential, fetched here exactly as a checker's probe fetches it.
    let unsigned = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}:{port}{path}"))
        .header("host", &host)
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let served = router.dispatch(unsigned).await;
    assert_eq!(
        served.status().as_u16(),
        FORBIDDEN_STATUS,
        "setup: the published URL must refuse an unsigned caller, got {} with body {}",
        served.status(),
        String::from_utf8_lossy(served.body())
    );

    // What every checker reports for that endpoint: the status it was served, its reason phrase
    // and the address the checker resolved the endpoint to.
    let expected = format!(
        "Failure: HTTP Status Code {FORBIDDEN_STATUS}, {FORBIDDEN_REASON}. Resolved IP: "
    );
    let deadline = Instant::now() + DEADLINE;
    let observations = loop {
        let (status, body, observations) = last_failure_reason(&router, &signer, &child).await;
        assert_eq!(
            status, 200,
            "the last failure reason of an endpoint check must be served, got {status} with {body}"
        );
        let reporting = observations.len() >= REPORTING_REGIONS
            && observations
                .iter()
                .all(|(_region, _address, status)| status.starts_with(&expected));
        if reporting || Instant::now() >= deadline {
            assert!(
                reporting,
                "expected every checker to report {expected:?}, got {observations:?}; body {body}"
            );
            break observations;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    };

    // Each observation is one checker's: its own Region, its own published address, and never
    // the endpoint's own.
    let regions: std::collections::BTreeSet<&String> =
        observations.iter().map(|(region, _, _)| region).collect();
    let addresses: std::collections::BTreeSet<&String> =
        observations.iter().map(|(_, address, _)| address).collect();
    assert!(
        regions.len() == observations.len() && addresses.len() == observations.len(),
        "every observation names a checker of its own, got {observations:?}"
    );
    assert!(
        !addresses.contains(&host),
        "a checker's address is never the endpoint's own, got {observations:?}"
    );

    // The CALCULATED parent aggregating that check has no endpoint and no checkers, so the same
    // reader refuses it — with the sentence the service words that refusal in — while its child
    // is being reported on.
    let parent = created_health_check(
        &router,
        &signer,
        "iam-function-url-parent",
        &format!(
            "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
             <ChildHealthChecks><ChildHealthCheck>{child}</ChildHealthCheck></ChildHealthChecks>"
        ),
    )
    .await;
    let (status, body, observations) = last_failure_reason(&router, &signer, &parent).await;
    assert_eq!(
        status, 400,
        "a calculated health check has no checker observations to report, got {status} with {body}"
    );
    assert_eq!(
        (
            unescape(&element(&body, "Code")).as_str(),
            unescape(&element(&body, "Message")).as_str()
        ),
        (
            "InvalidInput",
            "Invalid parameter : To get the status of a calculated health check, use either the \
             Route 53 console or the CloudWatch console. The GetHealthCheckStatus action can't \
             return the health of calculated health checks."
        ),
        "expected the calculated-health-check refusal, got {body} with {observations:?}"
    );
}
