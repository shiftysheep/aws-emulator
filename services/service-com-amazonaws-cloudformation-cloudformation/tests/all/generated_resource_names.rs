// SPDX-License-Identifier: CC0-1.0

//! The names CloudFormation and a resource PROVIDER generate for a resource a template does not
//! name, end to end over the awsQuery wire with AWS Systems Manager mounted beside
//! CloudFormation.
//!
//! RULE under test: **a resource whose declaration states no name is created under the name
//! whoever names it generates — the type's own PROVIDER where the provider is what names one
//! (`AWS::SSM::Parameter`: `CFN-<logical id>-<unique>`, carrying no stack name at all), and
//! CloudFormation itself where it is (`AWS::SSM::Document`: `<stack name>-<logical id>-<unique>`)
//! — and that generated name is the identifier the owning service really holds the resource
//! under, is stable across reads, is different for every resource, and is released when the
//! stack is deleted. A declaration that STATES a name keeps exactly that name.**
//!
//! Why it matters: the physical id a stack reports is the only handle a client has on the
//! resource it deployed. A generated name that is not what the owning service holds, or that
//! changes between two reads, leaves every later call on the resource addressing nothing.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the stack name (which a
//! provider-generated name does not inherit, while CloudFormation's own form opens with it), the
//! length of the logical id, how many unnamed resources of one type a template declares, and
//! which side names the type — with the parameter the template names itself as the control.
//!
//! AWS Systems Manager is mounted beside CloudFormation by this crate's own harness, on the one
//! engine its suites share; this suite keeps a router of its own, assembled exactly as
//! `core/router/src/lib.rs` assembles those two, because its rows read the generated names back
//! through that service's own wire and nothing else. It lives in this crate's target rather than
//! in the router's because that target links every service crate of the workspace and every
//! router suite and is at the limit the x86-64 release can link: a suite this crate's own target
//! can carry adds nothing to it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The XML readers this crate writes ONCE (`tests/all/harness.rs`), under the names this suite
// reads the awsQuery answers with.
use crate::harness::{xml_blocks, xml_text, xml_text as opt_element};
use crate::stack_lifecycle::form_encode;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// How long a stack operation is given to leave `*_IN_PROGRESS` before the suite fails rather
/// than hangs. The waits below are on the CONDITION — each looks again until the stack has
/// settled — so this is only the point at which nothing settled it at all. Generous, so a loaded
/// host cannot decide the outcome; nothing here asserts how long anything took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long between two looks at a stack that has not settled yet.
const SETTLE_INTERVAL: Duration = Duration::from_millis(25);

/// The prefix the `AWS::SSM::Parameter` provider's generated names open with. Source: the
/// cloudformation crate's `state::template::naming_rules`.
const PROVIDER_PREFIX: &str = "CFN-";

/// How many characters the unique segment of a generated name carries. Source: that same
/// module's `GENERATED_NAME_DIGEST_CHARS`.
const UNIQUE_SEGMENT_CHARS: usize = 12;

/// The value every parameter below is declared with, so a parameter the stack really created is
/// distinguishable from one that was there before.
const DECLARED_VALUE: &str = "from-the-template";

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
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request and what each handler reads its Region from. The signature is never checked: this
/// router runs with request authentication off.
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
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One CloudFormation call that must be accepted.
async fn cloudformation_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = cloudformation(router, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}"
    );
    body
}

/// Call one AWS Systems Manager operation over its awsJson1_1 wire.
async fn ssm(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ssm.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header("authorization", authorization("ssm"))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The value Systems Manager holds under `name`, or `None` where it holds no such parameter.
async fn parameter_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if status != 200 {
        return None;
    }
    body.pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Whether Systems Manager holds a document called `name`.
async fn document_is_held(router: &MultiServiceRouter, name: &str) -> bool {
    ssm(router, "DescribeDocument", &json!({"Name": name}))
        .await
        .0
        == 200
}

/// The stack's status once it has left `*_IN_PROGRESS`, waited for by LOOKING AGAIN rather than
/// by sleeping a fixed time. A stack that is gone answers `None`.
async fn settled_status(router: &MultiServiceRouter, case: &str, stack: &str) -> Option<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        if code != 200 {
            return None;
        }
        let status = opt_element(&body, "StackStatus").unwrap_or_default();
        if !status.ends_with("_IN_PROGRESS") {
            return Some(status);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never left {status:?}"
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }
}

/// A `DescribeStackResources` answer as the logical-id -> physical-id map a client reads it as:
/// each `<member>` carries one of each, paired from that member through this crate's own
/// readers so a half-reported entry contributes nothing.
fn physical_ids_of(xml: &str) -> BTreeMap<String, String> {
    xml_blocks(xml, "member")
        .iter()
        .filter_map(|member| {
            Some((
                xml_text(member, "LogicalResourceId")?,
                xml_text(member, "PhysicalResourceId")?,
            ))
        })
        .collect()
}

/// The logical-id -> physical-id map `DescribeStackResources` reports for `stack`.
async fn physical_ids(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> BTreeMap<String, String> {
    let body = cloudformation_ok(
        router,
        case,
        "DescribeStackResources",
        &[("StackName", stack)],
    )
    .await;
    physical_ids_of(&body)
}

/// Whether `segment` is a unique segment of a PROVIDER-generated name: exactly
/// [`UNIQUE_SEGMENT_CHARS`] mixed-case alphanumeric characters.
fn is_unique_segment(segment: &str) -> bool {
    segment.chars().count() == UNIQUE_SEGMENT_CHARS
        && segment
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

/// One row: the stack whose template leaves its resources unnamed, and the logical ids it
/// declares them under.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The logical ids of the two `AWS::SSM::Parameter` resources the template does not name.
    unnamed_parameters: [&'static str; 2],
    /// The logical id of the `AWS::SSM::Document` it does not name either — a type whose name
    /// CloudFormation itself decides, which is the contrast inside the same owning service.
    unnamed_document: &'static str,
    /// The logical id of the parameter the template DOES name, and the name it states.
    named_parameter: (&'static str, &'static str),
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a short stack name",
            stack: "gen-names",
            unnamed_parameters: ["AutoParameter", "Second"],
            unnamed_document: "AutoDocument",
            named_parameter: ("StatedParameter", "/generated/stated"),
        },
        Row {
            case: "a long stack name, which a provider-generated name does not inherit",
            stack: "sim2real-behav-stk-9537933210c9-generated-names",
            unnamed_parameters: ["AutoParameter", "AnotherParameterWithALongLogicalId"],
            unnamed_document: "Runbook",
            named_parameter: ("StatedParameter", "/generated/stated-long"),
        },
    ]
}

/// The template a row deploys: two unnamed parameters, one unnamed document, and one parameter
/// the template names itself.
///
/// `Type` and `Value` are the properties `AWS::SSM::Parameter` requires, and `Content` the one
/// `AWS::SSM::Document` requires (source: the CloudFormation resource reference for each type).
fn template(row: &Row) -> String {
    let parameter = |name: Option<&str>| {
        let mut properties = serde_json::Map::new();
        if let Some(name) = name {
            properties.insert("Name".to_string(), json!(name));
        }
        properties.insert("Type".to_string(), json!("String"));
        properties.insert("Value".to_string(), json!(DECLARED_VALUE));
        json!({"Type": "AWS::SSM::Parameter", "Properties": Value::Object(properties)})
    };
    let mut resources = serde_json::Map::new();
    for logical_id in row.unnamed_parameters {
        resources.insert(logical_id.to_string(), parameter(None));
    }
    resources.insert(
        row.named_parameter.0.to_string(),
        parameter(Some(row.named_parameter.1)),
    );
    resources.insert(
        row.unnamed_document.to_string(),
        json!({
            "Type": "AWS::SSM::Document",
            "Properties": {
                "Content": {
                    "schemaVersion": "2.2",
                    "description": "a generated-name probe",
                    "mainSteps": []
                }
            }
        }),
    );
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// RULE: an unnamed `AWS::SSM::Parameter` is created under its provider's `CFN-<logical
/// id>-<12 mixed-case alphanumeric>` form — no stack name in it — while an unnamed
/// `AWS::SSM::Document` takes CloudFormation's own `<stack name>-<logical id>-<unique>` form;
/// each generated name is what Systems Manager really holds the resource under, is stable across
/// reads, is unique per resource, and is released when the stack is deleted. A declaration that
/// states a name keeps it.
#[tokio::test]
async fn an_unnamed_resource_takes_the_generated_name_of_whoever_names_it() {
    for row in rows() {
        let case = row.case;
        let router = build_router();
        let body = template(&row);
        cloudformation_ok(
            &router,
            case,
            "CreateStack",
            &[("StackName", row.stack), ("TemplateBody", &body)],
        )
        .await;
        let status = settled_status(&router, case, row.stack).await;
        assert_eq!(
            status.as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to deploy, got {status:?}"
        );

        let reported = physical_ids(&router, case, row.stack).await;
        // Read again: a generated name is derived rather than drawn fresh, so what the stack
        // reports for a resource does not change between two reads.
        let again = physical_ids(&router, case, row.stack).await;
        assert_eq!(
            reported, again,
            "case {case:?}: expected the reported identifiers to be stable across reads"
        );

        // The parameters the template does not name: the provider's own form.
        let mut generated: Vec<String> = Vec::new();
        for logical_id in row.unnamed_parameters {
            let name = reported.get(logical_id).cloned().unwrap_or_default();
            let expected_stem = format!("{PROVIDER_PREFIX}{logical_id}-");
            let segment = name.strip_prefix(&expected_stem).unwrap_or_default();
            assert!(
                is_unique_segment(segment),
                "case {case:?}: expected {logical_id}'s generated name to be \
                 {expected_stem}<{UNIQUE_SEGMENT_CHARS} mixed-case alphanumeric characters>, got \
                 {name:?}"
            );
            assert!(
                !name.contains(row.stack),
                "case {case:?}: expected {logical_id}'s generated name to carry no stack name, \
                 got {name:?}"
            );
            // ...and Systems Manager really holds the parameter under exactly that name.
            let held = parameter_value(&router, &name).await;
            assert_eq!(
                held.as_deref(),
                Some(DECLARED_VALUE),
                "case {case:?}: expected Parameter Store to resolve {name:?}, got {held:?}"
            );
            generated.push(name);
        }
        assert_ne!(
            generated[0], generated[1],
            "case {case:?}: expected the two unnamed parameters to take different names, got \
             {generated:?}"
        );

        // The document the template does not name: CloudFormation's own form, which opens with
        // the stack name.
        let document = reported
            .get(row.unnamed_document)
            .cloned()
            .unwrap_or_default();
        let document_stem = format!("{}-{}-", row.stack, row.unnamed_document);
        assert!(
            document.starts_with(&document_stem),
            "case {case:?}: expected the document's generated name to open with \
             {document_stem:?}, got {document:?}"
        );
        assert!(
            document_is_held(&router, &document).await,
            "case {case:?}: expected Systems Manager to hold the document as {document:?}"
        );

        // The parameter the template NAMES keeps exactly the name it states.
        let (stated_logical_id, stated_name) = row.named_parameter;
        assert_eq!(
            reported.get(stated_logical_id).map(String::as_str),
            Some(stated_name),
            "case {case:?}: expected the stated name to be the physical id, got {reported:?}"
        );

        // Deleting the stack releases every name it held, generated ones included.
        cloudformation_ok(&router, case, "DeleteStack", &[("StackName", row.stack)]).await;
        let status = settled_status(&router, case, row.stack).await;
        assert!(
            status.is_none() || status.as_deref() == Some("DELETE_COMPLETE"),
            "case {case:?}: expected the stack to be deleted, got {status:?}"
        );
        for name in &generated {
            let held = parameter_value(&router, name).await;
            assert_eq!(
                held, None,
                "case {case:?}: expected {name:?} to be released by the deletion, got {held:?}"
            );
        }
    }
}
