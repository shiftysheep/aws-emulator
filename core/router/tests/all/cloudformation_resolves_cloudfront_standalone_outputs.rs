// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the STANDALONE Amazon CloudFront resources — the ones
//! a distribution attaches by identifier rather than the distribution itself — reports every
//! `Output` it declares over them with a VALUE.
//!
//! The rule under test: **a stack that reached `CREATE_COMPLETE` resolved every `Output` it
//! declares, so each entry `DescribeStacks` reports carries an `OutputValue` beside its
//! `OutputKey` — which means every `Ref` and `Fn::GetAtt` the template writes over a declared
//! resource resolved against the resource the owning service really created.**
//!
//! Two crates have to agree for that to hold (CloudFormation declares and resolves the
//! outputs; CloudFront mints the identities and states the values only it can state — the
//! instant a policy was last modified, the status of a key value store, the stage of a
//! connection function), so the suite lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: which resource type is declared,
//! which intrinsic reads it (`Ref`, `Fn::GetAtt`), and what kind of value the attribute
//! carries (an identifier the service mints, an ARN built around one, an instant, a status, a
//! stage). Every identifier is also read back through CloudFront's own API, so an output
//! carrying a value is an output carrying a value that resolves to the resource the template
//! configured.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`).
use super::query_wire::{blocks_of, element, elements, form_encode, opt_element, outputs_of};

/// How long the stack is given to reach its terminal status. GENEROUS: what is waited for is
/// the CONDITION (the status the stack reports), polled until it holds, so the only thing this
/// bound decides is when a stack that never settles is reported as a failure.
///
/// It is therefore sized ABOVE the ceiling the emulator's own CloudFormation holds one stack
/// operation open at: 90 s while the service owning a resource has not reported it ready or
/// gone (`MAX_HELD_WAIT`), and one such window per LEVEL of the dependency graph a template
/// declares. A budget under that ceiling ends the wait before the deployment's own verdict is
/// due, so a host too busy to be polled for a minute is reported here as a stack that never
/// settled. Nothing waits for this span: the wait below returns as soon as the status it polls
/// for is terminal, so a generous bound costs an idle host nothing.
const SETTLES_WITHIN: Duration = Duration::from_secs(300);

/// How often the stack's status is read while waiting for it to settle.
const POLL_EVERY: Duration = Duration::from_millis(50);

/// The Region the stack deploys in. CloudFront is a global service, and the Region is what the
/// credential scope of each call names.
const REGION: &str = "us-east-1";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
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
    router.register_service(
        service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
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
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one CloudFront read over its restXml wire.
async fn cloudfront(router: &MultiServiceRouter, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", format!("cloudfront.{REGION}.amazonaws.com"))
        .header("authorization", authorization("cloudfront"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Read the stack's status until it is one `DescribeStacks` reports as terminal, or until
/// [`SETTLES_WITHIN`] has passed.
async fn settled_stack(router: &MultiServiceRouter, stack_name: &str) -> String {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "expected HTTP 200 from DescribeStacks, got {status} with body {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "the stack was still {reported:?} when the wait ran out"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Every event of the stack that carries a REASON, as `(logical id, status, reason)` — what a
/// client reads to learn why a deployment did not reach `CREATE_COMPLETE`, and what this suite
/// reports when it did not.
async fn failed_resources(
    router: &MultiServiceRouter,
    stack_name: &str,
) -> Vec<(String, String, String)> {
    let (_, events) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    blocks_of(&events, "member")
        .into_iter()
        .filter_map(|event| {
            let status = opt_element(event, "ResourceStatus")?;
            let reason = opt_element(event, "ResourceStatusReason").unwrap_or_default();
            if reason.is_empty() {
                return None;
            }
            Some((
                opt_element(event, "LogicalResourceId").unwrap_or_default(),
                status,
                reason,
            ))
        })
        .collect()
}

/// How one declared output reads its resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// `{"Ref": "<logical id>"}`.
    Ref,
    /// `{"Fn::GetAtt": ["<logical id>", "<attribute>"]}`.
    Att(&'static str),
}

/// One row: a resource type, the declaration that configures it, and the return values the
/// type publishes that the row reads as outputs.
struct Row {
    case: &'static str,
    /// The logical id the resource is declared under, which is also the prefix of its output
    /// keys.
    logical_id: &'static str,
    resource_type: &'static str,
    /// The declared properties, as the template writes them.
    properties: fn() -> serde_json::Value,
    /// Each output the row declares: whether it reads the resource by `Ref` or by one of the
    /// attributes the type publishes.
    reads: &'static [Read],
    /// The CloudFront read the value `Ref` returned addresses, where that value addresses one:
    /// the row's attributes are then checked against what that read reports, so each output is
    /// the resource's own value rather than merely present. `None` where the row's identity
    /// addresses no read whose answer spells the attributes the type publishes.
    resolves: Option<fn(&str) -> String>,
}

/// The output key one read of one row is declared under.
fn output_key(row: &Row, read: Read) -> String {
    match read {
        Read::Ref => format!("{}Ref", row.logical_id),
        Read::Att(attribute) => format!("{}Att{}", row.logical_id, attribute.replace('.', "")),
    }
}

/// Whether a value the owning service answered is a UTC instant — the form every attribute
/// these types publish as a timestamp (`CreatedTime`, `LastModifiedTime`) carries — read with
/// the same modelled `date-time` parse the services themselves serialize through.
fn is_instant(value: &str) -> bool {
    value.ends_with('Z')
        && ::aws_smithy_types::DateTime::from_str(
            value,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
}

/// The whole-second field of an instant and its fractional digits, which is where two
/// renderings of one instant may differ.
fn seconds_and_fraction(instant: &str) -> (&str, &str) {
    let utc = instant.strip_suffix('Z').unwrap_or(instant);
    utc.split_once('.').unwrap_or((utc, ""))
}

/// RULE for an INSTANT a stack publishes: CloudFormation publishes a return value of an
/// instant as UTC ISO-8601 at MILLISECOND precision — exactly three zero-padded fractional
/// digits and a `Z` — naming the very instant the owning service answered, whatever precision
/// that service rendered its own answer at. (A client comparing the output against that
/// service's read renders the read at millisecond precision, so an output a digit short names
/// the same instant in a form that comparison does not accept.)
fn assert_published_instant(case: &str, key: &str, answered: &str, published: &str) {
    let (answered_seconds, answered_fraction) = seconds_and_fraction(answered);
    let (published_seconds, published_fraction) = seconds_and_fraction(published);
    assert_eq!(
        published_seconds, answered_seconds,
        "case {case:?}: expected the output {key:?} to name the instant {answered}, got \
         {published}"
    );
    // The milliseconds of the answered instant: its first three fractional digits, zero-padded
    // where it carries fewer and with anything finer dropped — one rendering, not a range.
    let milliseconds: String = answered_fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(3)
        .collect();
    assert_eq!(
        published_fraction, milliseconds,
        "case {case:?}: expected the output {key:?} to be {answered} at millisecond precision \
         ({answered_seconds}.{milliseconds}Z), got {published}"
    );
}

/// The JSON the row's output reads its resource with.
fn output_value(row: &Row, read: Read) -> serde_json::Value {
    match read {
        Read::Ref => serde_json::json!({"Ref": row.logical_id}),
        Read::Att(attribute) => {
            serde_json::json!({"Fn::GetAtt": [row.logical_id, attribute]})
        }
    }
}

fn origin_access_control_properties() -> serde_json::Value {
    serde_json::json!({"OriginAccessControlConfig": {
        "Name": "standalone-oac",
        "Description": "the control the stack declares",
        "OriginAccessControlOriginType": "s3",
        "SigningBehavior": "always",
        "SigningProtocol": "sigv4"
    }})
}

fn cache_policy_properties() -> serde_json::Value {
    serde_json::json!({"CachePolicyConfig": {
        "Name": "standalone-cache-policy",
        "Comment": "the policy the stack declares",
        "MinTTL": 1,
        "DefaultTTL": 50,
        "MaxTTL": 100,
        "ParametersInCacheKeyAndForwardedToOrigin": {
            "EnableAcceptEncodingGzip": true,
            "HeadersConfig": {"HeaderBehavior": "none"},
            "CookiesConfig": {"CookieBehavior": "none"},
            "QueryStringsConfig": {"QueryStringBehavior": "none"}
        }
    }})
}

fn origin_access_identity_properties() -> serde_json::Value {
    serde_json::json!({"CloudFrontOriginAccessIdentityConfig": {
        "Comment": "the identity the stack declares"
    }})
}

fn origin_request_policy_properties() -> serde_json::Value {
    serde_json::json!({"OriginRequestPolicyConfig": {
        "Name": "standalone-origin-request-policy",
        "Comment": "the policy the stack declares",
        "HeadersConfig": {"HeaderBehavior": "none"},
        "CookiesConfig": {"CookieBehavior": "none"},
        "QueryStringsConfig": {"QueryStringBehavior": "none"}
    }})
}

fn response_headers_policy_properties() -> serde_json::Value {
    serde_json::json!({"ResponseHeadersPolicyConfig": {
        "Name": "standalone-response-headers-policy",
        "Comment": "the policy the stack declares",
        "CorsConfig": {
            "AccessControlAllowCredentials": false,
            "AccessControlAllowHeaders": {"Items": ["Accept"]},
            "AccessControlAllowMethods": {"Items": ["GET"]},
            "AccessControlAllowOrigins": {"Items": ["https://example.test"]},
            "OriginOverride": true
        }
    }})
}

fn key_value_store_properties() -> serde_json::Value {
    serde_json::json!({
        "Name": "standalone-key-value-store",
        "Comment": "the store the stack declares"
    })
}

fn connection_function_properties() -> serde_json::Value {
    serde_json::json!({
        "Name": "standalone-connection-function",
        "ConnectionFunctionConfig": {
            "Comment": "the function the stack declares",
            "Runtime": "cloudfront-js-2.0"
        },
        "ConnectionFunctionCode": "function handler(event) { return event.request; }"
    })
}

fn origin_access_control_path(id: &str) -> String {
    format!("/2020-05-31/origin-access-control/{id}")
}

fn cache_policy_path(id: &str) -> String {
    format!("/2020-05-31/cache-policy/{id}")
}

fn origin_access_identity_path(id: &str) -> String {
    format!("/2020-05-31/origin-access-identity/cloudfront/{id}")
}

fn origin_request_policy_path(id: &str) -> String {
    format!("/2020-05-31/origin-request-policy/{id}")
}

fn response_headers_policy_path(id: &str) -> String {
    format!("/2020-05-31/response-headers-policy/{id}")
}

/// `DescribeConnectionFunction` is the read a connection function's own id addresses, and it
/// reports the function's ARN, id, stage and status under those very names.
fn connection_function_describe_path(id: &str) -> String {
    format!("/2020-05-31/connection-function/{id}/describe")
}

/// The table: one row per standalone CloudFront resource type, with every return value its
/// CloudFormation type publishes read as an output.
///
/// Source for the attributes of each row: that type's "Return values" section in AWS's
/// CloudFormation resource reference, which is the same list
/// `published_attribute_names` carries in the CloudFormation crate.
const ROWS: &[Row] = &[
    Row {
        case: "an origin access control, read by Ref and by its Id",
        logical_id: "Oac",
        resource_type: "AWS::CloudFront::OriginAccessControl",
        properties: origin_access_control_properties,
        reads: &[Read::Ref, Read::Att("Id")],
        resolves: Some(origin_access_control_path),
    },
    Row {
        case: "a cache policy, read by Ref, by its Id and by the instant it was last modified",
        logical_id: "CachePolicy",
        resource_type: "AWS::CloudFront::CachePolicy",
        properties: cache_policy_properties,
        reads: &[Read::Ref, Read::Att("Id"), Read::Att("LastModifiedTime")],
        resolves: Some(cache_policy_path),
    },
    Row {
        case: "an origin access identity, read by Ref, by its Id and by its S3 canonical user id",
        logical_id: "Oai",
        resource_type: "AWS::CloudFront::CloudFrontOriginAccessIdentity",
        properties: origin_access_identity_properties,
        reads: &[Read::Ref, Read::Att("Id"), Read::Att("S3CanonicalUserId")],
        resolves: Some(origin_access_identity_path),
    },
    Row {
        case: "an origin request policy, read by Ref, by its Id and by its LastModifiedTime",
        logical_id: "OriginRequestPolicy",
        resource_type: "AWS::CloudFront::OriginRequestPolicy",
        properties: origin_request_policy_properties,
        reads: &[Read::Ref, Read::Att("Id"), Read::Att("LastModifiedTime")],
        resolves: Some(origin_request_policy_path),
    },
    Row {
        case: "a response headers policy, read by Ref, by its Id and by its LastModifiedTime",
        logical_id: "ResponseHeadersPolicy",
        resource_type: "AWS::CloudFront::ResponseHeadersPolicy",
        properties: response_headers_policy_properties,
        reads: &[Read::Ref, Read::Att("Id"), Read::Att("LastModifiedTime")],
        resolves: Some(response_headers_policy_path),
    },
    Row {
        case: "a key value store, read by Ref and by its Arn, Id and Status",
        logical_id: "Kvs",
        resource_type: "AWS::CloudFront::KeyValueStore",
        properties: key_value_store_properties,
        reads: &[
            Read::Ref,
            Read::Att("Arn"),
            Read::Att("Id"),
            Read::Att("Status"),
        ],
        // A key value store's `Ref` is the NAME every control-plane call on a store binds, and
        // its ARN and id are attributes beside it, spelled `ARN` on the wire — so this row's
        // reads are checked against CloudFront's own listing and describe below rather than
        // through the per-attribute comparison above.
        resolves: None,
    },
    Row {
        case: "a connection function, read by Ref and by its Arn, Id, Stage and Status",
        logical_id: "ConnFn",
        resource_type: "AWS::CloudFront::ConnectionFunction",
        properties: connection_function_properties,
        reads: &[
            Read::Ref,
            Read::Att("ConnectionFunctionArn"),
            Read::Att("Id"),
            Read::Att("Stage"),
            Read::Att("Status"),
        ],
        // A connection function's `Ref` is the `cf_`-prefixed id CloudFront minted for it,
        // which is what its own describe takes — and that read reports every value the type
        // publishes under the attribute's own name.
        resolves: Some(connection_function_describe_path),
    },
];

/// The whole template: every row's resource, and every row's outputs.
fn template() -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for row in ROWS {
        resources.insert(
            row.logical_id.to_string(),
            serde_json::json!({
                "Type": row.resource_type,
                "Properties": (row.properties)(),
            }),
        );
        for read in row.reads {
            outputs.insert(
                output_key(row, *read),
                serde_json::json!({"Value": output_value(row, *read)}),
            );
        }
    }
    serde_json::json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// RULE: a stack that reached `CREATE_COMPLETE` reports every declared output with a value.
#[tokio::test]
async fn every_declared_output_over_a_standalone_cloudfront_resource_carries_a_value() {
    let router = build_router();
    let stack_name = "cloudfront-standalone-resources";
    let (status, created) = cloudformation(
        &router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", &template())],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {created}"
    );
    let described = settled_stack(&router, stack_name).await;
    let reported = opt_element(&described, "StackStatus").unwrap_or_default();
    if reported != "CREATE_COMPLETE" {
        let failures = failed_resources(&router, stack_name).await;
        panic!(
            "expected the stack to reach CREATE_COMPLETE, got {reported:?}; failed resources: \
             {failures:#?}"
        );
    }

    let outputs = outputs_of(&described);
    for row in ROWS {
        let case = row.case;
        for read in row.reads {
            let key = output_key(row, *read);
            let value = outputs.get(&key);
            assert!(
                value.is_some_and(|value| !value.is_empty()),
                "case {case:?}: expected the output {key:?} to carry a value, got \
                 {outputs:?} in {described}"
            );
        }
        // The `Ref` and the attribute that IS the resource's identity report ONE value, and
        // CloudFront's own read resolves it to the resource the template configured.
        let identity = outputs
            .get(&output_key(row, Read::Ref))
            .expect("the Ref output carries a value")
            .clone();
        if let Some(path) = row.resolves {
            let (status, read) = cloudfront(&router, &path(&identity)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected CloudFront to resolve the id {identity:?} the stack \
                 published, got {status} with body {read}"
            );
            // ...and every attribute the stack published for the resource is the value
            // CloudFront's own read reports for it: the id, the ARN and the status digit for
            // digit, and an INSTANT as that very instant at millisecond precision, which is
            // the form CloudFormation publishes one in ([`assert_published_instant`]). The
            // member the read answers carries the attribute's own name for each of these
            // types.
            for attribute in row.reads.iter().filter_map(|read| match read {
                Read::Ref => None,
                Read::Att(attribute) => Some(*attribute),
            }) {
                let key = output_key(row, Read::Att(attribute));
                let answered = elements(&read, attribute);
                let answered = answered.first().map(String::as_str);
                let published = outputs.get(&key).map(String::as_str);
                match (answered, published) {
                    (Some(answered), Some(published)) if is_instant(answered) => {
                        assert_published_instant(case, &key, answered, published);
                    }
                    _ => assert_eq!(
                        answered,
                        published,
                        "case {case:?}: expected the output {key:?} to be the {attribute} \
                         CloudFront reports, got {outputs:?} against {read}"
                    ),
                }
            }
        }
    }

    // The key value store, whose own read spells its ARN `ARN` where the type publishes it as
    // `Arn`: CloudFront's listing and describe report the store the stack created, under the
    // very identifiers its outputs carry.
    let (status, stores) = cloudfront(&router, "/2020-05-31/key-value-store").await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListKeyValueStores, got {status} with body {stores}"
    );
    // The store's `Ref` is the NAME it is held under: the identity the stack publishes is the
    // one every control-plane call on a store binds.
    assert_eq!(
        outputs.get("KvsRef").map(String::as_str),
        Some("standalone-key-value-store"),
        "expected the store's Ref to be the name the declaration states, got {outputs:?}"
    );
    assert!(
        elements(&stores, "ARN").contains(outputs.get("KvsAttArn").expect("the Kvs ARN output")),
        "expected the key value store listing to report the ARN the stack published, got {stores}"
    );
    // ...and the status the stack published for the store is the one CloudFront reports for it,
    // which is the TERMINAL status: a resource a stack reports created has come out of the
    // status its create answered, so a client that reads the output never sees the transient
    // one. Read from the listing's own entry, under the name the stack declared.
    assert_eq!(
        elements(&stores, "Status").first().map(String::as_str),
        outputs.get("KvsAttStatus").map(String::as_str),
        "expected the output KvsAttStatus to be the status CloudFront reports, got {outputs:?} \
         against {stores}"
    );
    assert_eq!(
        outputs.get("KvsAttStatus").map(String::as_str),
        Some("READY"),
        "expected the store the stack reported created to be provisioned, got {outputs:?}"
    );
    // The store CloudFront's own DESCRIBE answers under the declared name is the one the stack
    // published: every value the type publishes is the value that service reports for it.
    let (status, store) = cloudfront(
        &router,
        "/2020-05-31/key-value-store/standalone-key-value-store",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeKeyValueStore, got {status} with body {store}"
    );
    for (member, key) in [("Id", "KvsAttId"), ("ARN", "KvsAttArn"), ("Status", "KvsAttStatus")] {
        assert_eq!(
            elements(&store, member).first().map(String::as_str),
            outputs.get(key).map(String::as_str),
            "expected the output {key:?} to be the {member} CloudFront reports, got {outputs:?} \
             against {store}"
        );
    }
    // The connection function's `Ref` is the id its own describe takes, and that read reports
    // the function the template declared.
    let function_id = outputs.get("ConnFnRef").expect("the ConnFn Ref output");
    assert_eq!(
        Some(function_id),
        outputs.get("ConnFnAttId"),
        "expected the function's Ref to be the id CloudFront minted, got {outputs:?}"
    );
    let (status, function) =
        cloudfront(&router, &connection_function_describe_path(function_id)).await;
    assert_eq!(
        status, 200,
        "expected CloudFront to resolve the connection function id {function_id:?} the stack \
         published, got {status} with body {function}"
    );
    assert_eq!(
        element(&function, "Name"),
        "standalone-connection-function",
        "expected the declared function name, got {function}"
    );
    // The function's own report of its stage and status is what the stack published for them.
    for attribute in ["Stage", "Status"] {
        let key = format!("ConnFnAtt{attribute}");
        assert_eq!(
            elements(&function, attribute).first(),
            outputs.get(&key),
            "expected the output {key:?} to be the {attribute} CloudFront reports, got \
             {outputs:?} against {function}"
        );
    }
}
