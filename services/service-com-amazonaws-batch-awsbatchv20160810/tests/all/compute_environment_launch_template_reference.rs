// SPDX-License-Identifier: CC0-1.0

//! The LAUNCH TEMPLATE a compute environment's compute resources reference, resolved where it
//! LIVES — end to end over two services mounted on one engine.
//!
//! # The rule under test
//!
//! > `ComputeResource$launchTemplate` is "the launch template to use for your compute
//! > resources", named by `launchTemplateId` or `launchTemplateName`
//! > (`smithy_query(query="shape", shape="LaunchTemplateSpecification")`) — an Amazon EC2
//! > resource. So the create RESOLVES the reference against that service before it stores
//! > anything: a reference it cannot resolve is refused with the modelled `ClientException`
//! > (HTTP 400) whose message RELAYS what Amazon EC2 answered — that service's own sentence,
//! > then the clause naming the relayed call (the service, its status, its error code and that
//! > answer's own request id) — inside Batch's own frontend envelope, and no compute
//! > environment is created. A reference that service DOES hold is accepted and read back.
//!
//! Nothing here asserts a sentence of Amazon EC2's own invention: the expected text is read
//! from the crate that OWNS launch templates, so the relay is what is pinned rather than a
//! copy of that service's wording.
//!
//! The rows vary where the reference sits (the compute resources' own `launchTemplate` and the
//! template an override names) and which key names it (the name, and the id the create of a
//! template minted).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2_state;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The instance type the launch template this suite creates declares — a template's data, so
/// the template exists without naming an AMI this account has to hold.
const TEMPLATE_INSTANCE_TYPE: &str = "t3.micro";

/// The only client error Batch's model declares on this operation.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The name the SDK layer that relays a call reports Amazon EC2 under, as a client reads it in
/// the relayed message.
const EC2_SERVICE: &str = "AmazonEC2";

/// The code Amazon EC2 refuses a launch template NAME it holds nothing for under.
const NAME_NOT_FOUND: &str = "InvalidLaunchTemplateName.NotFoundException";

/// One emulator: Batch and Amazon EC2 on one shared engine, so the launch template a compute
/// environment references is resolved against the service that really holds it.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 credential scope naming `service`, which is what routes the request. The key id and
/// signature are not credentials: this harness runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One AWS Batch call: `POST /v1/<operation>` with a JSON body; answers the status and body.
async fn batch(router: &MultiServiceRouter, uri: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let decoded = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(payload.as_ref()).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(payload.as_ref()).into_owned())
        })
    };
    (status, decoded)
}

/// One Amazon EC2 call: an `ec2Query` service, so a form body naming the action, answered as
/// XML. Each value is percent-encoded with the maintained encoder.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(
            &::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ec2"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {action}: expected HTTP 200 from Amazon EC2, got {status} with {text}"
    );
    text
}

/// The text of the first `<name>` element of an XML answer.
fn element(xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let from = xml
        .find(&open)
        .unwrap_or_else(|| panic!("expected a {name} in {xml}"));
    let rest = &xml[from + open.len()..];
    let to = rest
        .find(&close)
        .unwrap_or_else(|| panic!("expected a closing {name} in {xml}"));
    rest[..to].to_string()
}

/// The message a Batch refusal carries.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The code a Batch refusal carries.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A create of `name` over compute resources referencing `launch_template`.
async fn create(router: &MultiServiceRouter, name: &str, launch_template: Value) -> (u16, Value) {
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": name,
            "type": "MANAGED",
            "state": "ENABLED",
            "serviceRole": "arn:aws:iam::000000000000:role/aws-service-role/batch.amazonaws.com/AWSServiceRoleForBatch",
            "computeResources": {
                "type": "EC2",
                "maxvCpus": 16,
                "subnets": ["subnet-launch-template"],
                "securityGroupIds": ["sg-launch-template"],
                "instanceTypes": ["m5"],
                "launchTemplate": launch_template,
            },
        }),
    )
    .await
}

/// How many compute environments `DescribeComputeEnvironments` reports for `name`.
async fn described(router: &MultiServiceRouter, name: &str) -> Vec<Value> {
    let (status, body) = batch(
        router,
        "/v1/describecomputeenvironments",
        json!({"computeEnvironments": [name]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case describe {name}: expected HTTP 200, got {status} with {body}"
    );
    body["computeEnvironments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: a launch template reference Amazon EC2 holds nothing for is refused with that
/// service's own refusal relayed inside Batch's envelope, and nothing is created; a reference
/// it DOES hold — by name or by the id its create minted — is accepted and read back.
#[tokio::test]
async fn a_launch_template_reference_is_resolved_against_amazon_ec2() {
    let router = router();

    // The one template this account holds, created through Amazon EC2's own API so the id is
    // one that service minted.
    let created = ec2(
        &router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", "lt-held"),
            ("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
        ],
    )
    .await;
    let held_id = element(&created, "launchTemplateId");

    // (case, the environment's launchTemplate, the name the refusal relays)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a launchTemplateName no template answers to",
            json!({"launchTemplateName": "lt-absent"}),
            Some("lt-absent"),
        ),
        (
            "another absent name, stated beside a version",
            json!({"launchTemplateName": "lt-also-absent", "version": "$Default"}),
            Some("lt-also-absent"),
        ),
        (
            "an override naming an absent template beside a held one",
            json!({
                "launchTemplateName": "lt-held",
                "overrides": [{
                    "launchTemplateName": "lt-absent-override",
                    "targetInstanceTypes": ["m5.large"],
                }],
            }),
            Some("lt-absent-override"),
        ),
        // The accept side: the template this account really holds, by either key.
        (
            "the held template, by name",
            json!({"launchTemplateName": "lt-held"}),
            None,
        ),
        (
            "the held template, by the id Amazon EC2 minted",
            json!({"launchTemplateId": held_id.clone()}),
            None,
        ),
    ];

    for (index, (case, launch_template, absent)) in rows.into_iter().enumerate() {
        let name = format!("ce-launch-template-{index}");
        let (status, body) = create(&router, &name, launch_template.clone()).await;
        let Some(absent) = absent else {
            assert_eq!(
                status, 200,
                "case {case}: expected the create to be accepted, got {status} with {body}"
            );
            let records = described(&router, &name).await;
            assert_eq!(
                records.len(),
                1,
                "case {case}: expected the created environment, got {records:?}"
            );
            assert_eq!(
                records[0]["computeResources"]["launchTemplate"]["launchTemplateName"],
                launch_template["launchTemplateName"],
                "case {case}: expected the reference read back, got {}",
                records[0]
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
        );
        let message = error_message(&body);
        // Batch's own envelope is around the whole relayed answer: the sentence Amazon EC2
        // worded, then the clause naming the call it came from.
        let detail = message
            .strip_prefix("Error executing request, Exception : ")
            .unwrap_or_else(|| panic!("case {case}: expected Batch's envelope, got {message:?}"));
        let (relayed, _batch_request_id) = detail
            .rsplit_once(", RequestId: ")
            .unwrap_or_else(|| panic!("case {case}: expected the call's own id, got {message:?}"));
        assert!(
            relayed.starts_with(&ec2_state::specified_launch_template_name_not_found_message(
                absent
            )),
            "case {case}: expected the sentence the service that owns launch templates words \
             for that name ({:?}), got {relayed:?}",
            ec2_state::specified_launch_template_name_not_found_message(absent)
        );
        let clause = relayed
            .strip_prefix(&ec2_state::specified_launch_template_name_not_found_message(
                absent
            ))
            .unwrap_or_default()
            .trim_start();
        let head = format!("(Service: {EC2_SERVICE}; Status Code: 400; Error Code: {NAME_NOT_FOUND}; Request ID: ");
        assert!(
            clause.starts_with(&head) && clause.ends_with("; Proxy: null)"),
            "case {case}: expected the clause naming the relayed call ({head:?}), got {clause:?}"
        );

        assert!(
            described(&router, &name).await.is_empty(),
            "case {case}: a refused create must store no compute environment"
        );
    }
}

/// RULE (the same resolution, read from the other side): the reference is judged where the
/// template lives, so a template DELETED in Amazon EC2 is no longer one a create can reference
/// — the refusal follows that service's state rather than anything Batch cached.
#[tokio::test]
async fn a_deleted_launch_template_is_no_longer_referenceable() {
    let router = router();
    ec2(
        &router,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", "lt-transient"),
            ("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
        ],
    )
    .await;

    let (status, body) = create(
        &router,
        "ce-launch-template-held",
        json!({"launchTemplateName": "lt-transient"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the held template: expected the create to be accepted, got {status} with {body}"
    );

    ec2(
        &router,
        "DeleteLaunchTemplate",
        &[("LaunchTemplateName", "lt-transient")],
    )
    .await;

    let (status, body) = create(
        &router,
        "ce-launch-template-gone",
        json!({"launchTemplateName": "lt-transient"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case the deleted template: expected HTTP 400, got {status} with {body}"
    );
    assert!(
        error_message(&body).contains(
            &ec2_state::specified_launch_template_name_not_found_message("lt-transient")
        ),
        "case the deleted template: expected the owning service's sentence relayed, got {body}"
    );
    assert!(
        described(&router, "ce-launch-template-gone").await.is_empty(),
        "case the deleted template: a refused create must store no compute environment"
    );
    // And the one created while the template was held is untouched by the refusal beside it.
    assert_eq!(
        described(&router, "ce-launch-template-held").await.len(),
        1,
        "case the deleted template: the environment created earlier still stands"
    );
}
