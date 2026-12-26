// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::S3::AccessPoint` a stack declares publishes, end to end over the awsQuery and
//! REST wires.
//!
//! RULE: an access point is Amazon S3 Control's resource, so the values this type publishes are
//! the ones that service decided and answered — the ALIAS it minted (`<name>-<assigned>-s3alias`,
//! never a value a template states, since the declaration cannot choose it), the ARN its create
//! answered (whose resource path is `accesspoint/<name>`) and the NETWORK ORIGIN it sets from the
//! presence of a `VpcConfiguration` (`Internet` where there is none, `VPC` where there is one,
//! whatever a declaration states for it). A stack `Outputs` entry built from one of those
//! attributes therefore carries that value, and the access point really is there: the alias
//! addresses the bucket it fronts, and the stack's deletion takes it away.
//!
//! The rows differ along what the rule generalises over: whether the declaration carries a
//! `VpcConfiguration` (which is what S3 reads the origin off), and whether it also states an
//! `Alias` and a `NetworkOrigin` of its own — the members S3 decides and a declaration cannot.
//!
//! The three services this needs are mounted on ONE engine by this suite's own router, exactly
//! as `core/router/src/lib.rs` mounts them: CloudFormation, Amazon S3 for the bucket the point
//! fronts, and Amazon S3 Control, which OWNS the access point.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The logical ids the template below declares its bucket and its access point under.
const BUCKET_ID: &str = "Store";
const POINT_ID: &str = "Door";

/// The account every resource of this emulator belongs to, which an access point ARN names.
const ACCOUNT_ID: &str = "000000000000";

/// The tail Amazon S3 gives every access point alias it mints.
const ALIAS_TAIL: &str = "-s3alias";

/// How long a wait for a stack to reach a terminal status, or for a deleted access point to stop
/// answering, may run before this suite calls it a failure. Generous by design: what is asserted
/// is WHICH state the emulator rests in, never how fast the host got there.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the three services this suite exercises.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_s3control_awss3controlservicev20180820::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request and what each handler reads its Region from. The signature is never checked:
/// this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One CloudFormation call over the awsQuery wire, with the members an SDK form-encodes.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in members {
        form.append_pair(key, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://cloudformation.{REGION}.amazonaws.com/"))
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed CloudFormation request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// One member of such a call.
fn member(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One Amazon S3 request, as a client's own SDK sends it.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The inner text of the first `<tag>` element of an XML answer.
fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// The inner text of every non-nested `<tag>…</tag>` block.
fn xml_blocks(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        if !after.starts_with('>') && !after.starts_with(char::is_whitespace) {
            rest = &rest[start + 1..];
            continue;
        }
        let Some(open_end) = after.find('>') else { break };
        let inner = &after[open_end + 1..];
        let Some(end) = inner.find(&close) else { break };
        found.push(inner[..end].to_string());
        rest = &inner[end + close.len()..];
    }
    found
}

/// The template one row deploys: a bucket and an access point onto it, with every value the
/// access point publishes read back as a stack output.
fn template(bucket: &str, point: &str, declared: &Value) -> String {
    let mut properties = json!({"Bucket": {"Ref": BUCKET_ID}, "Name": point});
    let stated = declared
        .as_object()
        .expect("a row states its extra properties as an object");
    for (property, value) in stated {
        properties[property] = value.clone();
    }
    json!({
        "Resources": {
            BUCKET_ID: {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": bucket}},
            POINT_ID: {"Type": "AWS::S3::AccessPoint", "Properties": properties},
        },
        "Outputs": {
            "Alias": {"Value": {"Fn::GetAtt": [POINT_ID, "Alias"]}},
            "Arn": {"Value": {"Fn::GetAtt": [POINT_ID, "Arn"]}},
            "Origin": {"Value": {"Fn::GetAtt": [POINT_ID, "NetworkOrigin"]}},
        },
    })
    .to_string()
}

/// Every `OutputKey` the stack reports, with the `OutputValue` beside it — absent where the
/// entry carries none, which is what a value that resolved to nothing reads as.
fn outputs(described: &str) -> Vec<(String, Option<String>)> {
    xml_blocks(described, "Outputs")
        .iter()
        .flat_map(|block| xml_blocks(block, "member"))
        .map(|entry| {
            (
                xml_text(&entry, "OutputKey").unwrap_or_default(),
                xml_text(&entry, "OutputValue"),
            )
        })
        .collect()
}

/// The stack as `DescribeStacks` reports it once it rests in a terminal status, looked for
/// until it does or [`TERMINAL_DEADLINE`] passes: a stack's create settles at an instant this
/// service records, so the condition is polled rather than slept for.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = tokio::time::Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, body) = cloudformation(router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks answered {code} with {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the stack never left {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `ResourceStatusReason` the stack recorded, which is what a failed assertion names.
async fn recorded_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, body) = cloudformation(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| xml_text(event, "ResourceStatusReason"))
        .collect()
}

#[tokio::test]
async fn an_access_point_publishes_the_values_amazon_s3_decided_for_it() {
    let router = build_router();
    let rows = [
        (
            "no VpcConfiguration, and an alias and an origin the declaration states anyway",
            "access-point-open",
            "access-point-open-store",
            "access-point-open-door",
            json!({"Alias": "declaredbytemplate-s3alias", "NetworkOrigin": "VPC"}),
            "Internet",
        ),
        (
            "a VpcConfiguration, which is what confines the point to that VPC",
            "access-point-confined",
            "access-point-confined-store",
            "access-point-confined-door",
            json!({"VpcConfiguration": {"VpcId": "vpc-00000000000000042"}}),
            "VPC",
        ),
    ];
    for (case, stack, bucket, point, declared, origin) in rows {
        let (code, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                member("StackName", stack),
                member("TemplateBody", &template(bucket, point, &declared)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack answered {code} with {body}"
        );
        let described = settled(&router, case, stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {:?}",
            recorded_reasons(&router, stack).await
        );

        // Every output carries a value: the attributes they read are the ones the create read
        // back from Amazon S3 Control.
        let published = outputs(&described);
        let missing: Vec<&(String, Option<String>)> = published
            .iter()
            .filter(|(_, value)| value.is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "case {case:?}: every output of an access point carries its value, got {published:?}"
        );
        let value = |key: &str| {
            published
                .iter()
                .find(|(named, _)| named == key)
                .and_then(|(_, value)| value.clone())
                .unwrap_or_default()
        };

        // The ALIAS is the one S3 minted: it ends in that service's own tail and is neither the
        // declared alias, the bucket's name nor the access point's.
        let alias = value("Alias");
        let stated_alias = declared
            .get("Alias")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            alias.ends_with(ALIAS_TAIL)
                && alias != stated_alias
                && alias != bucket
                && alias != point,
            "case {case:?}: expected an alias Amazon S3 minted, got {alias:?}"
        );

        // The ARN is the one its create answered, whose resource path is one word.
        assert_eq!(
            value("Arn"),
            format!("arn:aws:s3:{REGION}:{ACCOUNT_ID}:accesspoint/{point}"),
            "case {case:?}: expected the ARN Amazon S3 Control answered with, got {published:?}"
        );

        // The NETWORK ORIGIN is the one S3 set from the VPC configuration the create carried,
        // whatever the declaration said.
        assert_eq!(
            value("Origin"),
            origin,
            "case {case:?}: expected the origin Amazon S3 set, got {published:?}"
        );

        // ...and the access point really is there, serving the bucket exactly as the origin S3
        // set says it does: an internet-facing point takes a write addressed by its alias, and
        // one confined to a VPC refuses a request that did not come from that VPC.
        let (code, written) = s3(
            &router,
            "PUT",
            &format!("/{alias}/through-the-door.txt"),
            b"through the access point",
        )
        .await;
        match origin {
            "Internet" => {
                assert!(
                    (200..300).contains(&code),
                    "case {case:?}: the minted alias must address the bucket, got {code} {written}"
                );
                let read =
                    s3(&router, "GET", &format!("/{bucket}/through-the-door.txt"), b"").await;
                assert_eq!(
                    (read.0, read.1.as_str()),
                    (200, "through the access point"),
                    "case {case:?}: the write through the alias must land in the bucket it fronts"
                );
            }
            _ => assert_eq!(
                code, 403,
                "case {case:?}: a point confined to a VPC serves no request from outside it, got \
                 {code} {written}"
            ),
        }

        // The stack's deletion takes the access point away, so its alias addresses nothing.
        let (code, deleted) =
            cloudformation(&router, "DeleteStack", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack answered {code} with {deleted}"
        );
        let gone = poll_until_the_alias_is_gone(&router, &alias).await;
        assert!(
            gone,
            "case {case:?}: once the stack is deleted the alias {alias:?} addresses nothing"
        );
    }
}

/// Whether the alias stops addressing an access point once the stack holding it is deleted,
/// looked for until it holds or [`TERMINAL_DEADLINE`] passes — the deletion is carried out at an
/// instant this service records, so the condition is polled rather than slept for.
///
/// What "addresses nothing" is: the alias resolves to no access point at all, which is the
/// `NoSuchBucket` of a name S3 holds nothing under — not the authorization refusal a point that
/// IS there answers a request from outside its VPC.
async fn poll_until_the_alias_is_gone(router: &MultiServiceRouter, alias: &str) -> bool {
    let deadline = tokio::time::Instant::now() + TERMINAL_DEADLINE;
    while tokio::time::Instant::now() < deadline {
        let (_, body) = s3(router, "GET", &format!("/{alias}/through-the-door.txt"), b"").await;
        if xml_text(&body, "Code").as_deref() == Some("NoSuchBucket") {
            return true;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    false
}
