// SPDX-License-Identifier: CC0-1.0

//! The TAG SET an `AWS::S3::AccessPoint` a stack declares carries, and what a CHANGED
//! declaration of one does to the access point Amazon S3 Control holds.
//!
//! # The rule under test
//!
//! **An access point is Amazon S3 Control's resource, so the tags a declaration states are the
//! set that service holds ON the point — the set `ListTagsForResource` reports over the point's
//! own ARN — and a deployment that re-states only those tags is applied to that SAME point in
//! place, while one that re-states anything `CreateAccessPoint` fixed (the bucket the point
//! fronts, the account that bucket lives under, the VPC configuration that confines it or the
//! Block Public Access settings it was created with) asks for a point the one that exists
//! cannot become and REPLACES it.**
//!
//! `smithy_query(query="operation", operation="CreateAccessPoint")` of the `s3control` model
//! carries both halves: that create takes `Bucket`, `BucketAccountId`, `VpcConfiguration`,
//! `PublicAccessBlockConfiguration` and `Tags` (a `TagList`, at most 50 entries) and that model
//! publishes no update of an access point at all, while `TagResource`, `UntagResource` and
//! `ListTagsForResource` address a resource by its ARN (`/v20180820/tags/{ResourceArn+}`) — so
//! the tag set of a point that already exists is the one thing a deployment can change on it.
//! A property whose change replaces the resource is "Update requires: `Replacement`" in the
//! resource and property types reference, which is what this suite's second table reads.
//!
//! The rows differ along what the rule generalises over: the SHAPE of the declared tag set (no
//! tag property at all, one tag, several tags, a tag whose value is empty), whether the
//! declaration names the point itself or lets CloudFormation generate the name, and WHICH
//! property a later deployment re-states (the tags alone, the bucket, the account that bucket
//! lives under beside a changed tag set, and a VPC configuration added to a point that had
//! none).
//!
//! Every Amazon S3 Control read here is made twice: at the bare endpoint authority and at the
//! `<12-digit account id>.`-prefixed one an SDK resolves from that model's
//! `@endpoint(hostPrefix: "{AccountId}.")`, and both must answer the same bytes.
//!
//! The three services this needs are mounted on ONE engine by this suite's own router, exactly
//! as `core/router/src/lib.rs` mounts them: CloudFormation, Amazon S3 for the buckets the
//! points front, and Amazon S3 Control, which OWNS the access point and its tags.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The logical ids every template below declares: two buckets, so a row can re-point the access
/// point from one to the other, and the point itself.
const LEFT_ID: &str = "Left";
const RIGHT_ID: &str = "Right";
const POINT_ID: &str = "Gate";

/// The account this emulator serves: the one `x-amz-account-id` carries, the one the modelled
/// host prefix names, and the one every ARN below belongs to.
const ACCOUNT: &str = "000000000000";

/// How long a wait for a stack to reach a terminal status may run before this suite calls it a
/// failure. Generous by design: what is asserted is WHICH state the emulator rests in, never
/// how fast the host got there.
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

/// The bare endpoint authority an Amazon S3 Control client resolves, and the one it resolves
/// once that model's `@endpoint(hostPrefix: "{AccountId}.")` is applied — the address an AWS SDK
/// really dials for every account-scoped operation.
fn bare_authority() -> String {
    format!("s3-control.{REGION}.amazonaws.com")
}
fn account_prefixed_authority() -> String {
    format!("{ACCOUNT}.{}", bare_authority())
}

/// One Amazon S3 Control request at `authority`, with the account in the header that model binds
/// every operation's `AccountId` to.
async fn s3control(
    router: &MultiServiceRouter,
    authority: &str,
    method: &str,
    path: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{authority}{path}"))
        .header("host", authority)
        .header("x-amz-account-id", ACCOUNT)
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::new())
        .expect("a well-formed S3 Control request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// One Amazon S3 Control read made at BOTH addresses a client of this emulator resolves — the
/// bare authority and the account-prefixed one — asserted to answer identically, and answered as
/// the bare address answered it.
async fn read_at_every_address(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
) -> (u16, String) {
    let bare = s3control(router, &bare_authority(), method, path).await;
    let prefixed = s3control(router, &account_prefixed_authority(), method, path).await;
    assert_eq!(
        (prefixed.0, without_per_request_ids(&prefixed.1)),
        (bare.0, without_per_request_ids(&bare.1)),
        "case {case:?}: {method} {path} at {} must answer what the bare authority answered",
        account_prefixed_authority()
    );
    bare
}

/// One answer with the values Amazon S3 Control mints PER REQUEST taken out of it — the request
/// id and the host id every answer of this service carries — so two answers to the same read are
/// compared on what they report about the resource rather than on which request reported it.
fn without_per_request_ids(body: &str) -> String {
    let mut stripped = body.to_string();
    for element in ["RequestId", "HostId"] {
        while let Some(reported) = xml_text(&stripped, element) {
            stripped = stripped.replace(
                &format!("<{element}>{reported}</{element}>"),
                &format!("<{element}/>"),
            );
        }
    }
    stripped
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

/// The template one row deploys: two buckets and an access point whose properties the row
/// states, with everything the point publishes read back as a stack output.
fn template(left: &str, right: &str, point_properties: &Value) -> String {
    json!({
        "Resources": {
            LEFT_ID: {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": left}},
            RIGHT_ID: {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": right}},
            POINT_ID: {"Type": "AWS::S3::AccessPoint", "Properties": point_properties.clone()},
        },
        "Outputs": {
            "PointName": {"Value": {"Ref": POINT_ID}},
            "PointArn": {"Value": {"Fn::GetAtt": [POINT_ID, "Arn"]}},
            "PointAlias": {"Value": {"Fn::GetAtt": [POINT_ID, "Alias"]}},
            "PointOrigin": {"Value": {"Fn::GetAtt": [POINT_ID, "NetworkOrigin"]}},
        },
    })
    .to_string()
}

/// Every `OutputKey` the stack reports with its `OutputValue` beside it.
fn outputs(described: &str) -> BTreeMap<String, String> {
    xml_blocks(described, "Outputs")
        .iter()
        .flat_map(|block| xml_blocks(block, "member"))
        .filter_map(|entry| {
            Some((
                xml_text(&entry, "OutputKey")?,
                xml_text(&entry, "OutputValue")?,
            ))
        })
        .collect()
}

/// The stack as `DescribeStacks` reports it once it rests in a terminal status, looked for until
/// it does or [`TERMINAL_DEADLINE`] passes: a stack's operation settles at an instant this
/// service records, so the condition is polled rather than slept for.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = tokio::time::Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, body) =
            cloudformation(router, "DescribeStacks", &[member("StackName", stack)]).await;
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
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| xml_text(event, "ResourceStatusReason"))
        .collect()
}

/// Deploy `template` as `stack` through `action` and answer the outputs the settled stack
/// publishes, asserting it reached `expected`.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    template: &str,
    expected: &str,
) -> BTreeMap<String, String> {
    let (code, body) = cloudformation(
        router,
        action,
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: {action} answered {code} with {body}"
    );
    let described = settled(router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(expected),
        "case {case:?}: expected {expected}, got {:?}",
        recorded_reasons(router, stack).await
    );
    outputs(&described)
}

/// The tag set Amazon S3 Control reports for the resource `arn` names, sorted: a tag set is a
/// set, so the order the answer lists it in says nothing.
async fn listed_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String)> {
    let (code, body) =
        read_at_every_address(router, case, "GET", &format!("/v20180820/tags/{arn}")).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListTagsForResource for {arn} answered {code} with {body}"
    );
    let mut tags: Vec<(String, String)> = xml_blocks(&body, "Tag")
        .iter()
        .filter_map(|tag| {
            Some((
                xml_text(tag, "Key")?,
                xml_text(tag, "Value").unwrap_or_default(),
            ))
        })
        .collect();
    tags.sort();
    tags
}

/// The access point `name` as `GetAccessPoint` reports it, with the status beside the body.
async fn access_point(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (u16, String) {
    read_at_every_address(
        router,
        case,
        "GET",
        &format!("/v20180820/accesspoint/{name}"),
    )
    .await
}

/// One declared tag set as the `Tags` property a template states, and as the pairs the owning
/// service must end up holding.
fn declared_tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// Those same pairs, sorted, as [`listed_tags`] answers them.
fn expected_tags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    tags.sort();
    tags
}

/// One create row: what the declaration states for the point's name (nothing, so CloudFormation
/// generates it) and the tag set it declares.
struct CreateRow {
    case: &'static str,
    declared_name: Option<&'static str>,
    tags: &'static [(&'static str, &'static str)],
}

/// RULE, first half: the tags a declaration states are the set Amazon S3 Control holds on the
/// access point the stack created — read back through that service's own `ListTagsForResource`
/// over the ARN the create answered — whether or not the declaration names the point itself.
#[tokio::test]
async fn the_tags_a_declaration_states_are_the_set_s3_control_holds_on_the_point() {
    const ROWS: &[CreateRow] = &[
        CreateRow {
            case: "a declaration that states no tag property at all",
            declared_name: Some("tags-none"),
            tags: &[],
        },
        CreateRow {
            case: "one tag",
            declared_name: Some("tags-one"),
            tags: &[("stage", "beta")],
        },
        CreateRow {
            case: "three tags, one of them empty-valued, on a named point",
            declared_name: Some("tags-three"),
            tags: &[("stage", "beta"), ("owner", "platform"), ("note", "")],
        },
        CreateRow {
            case: "tags on a point the declaration does not name, so CloudFormation names it",
            declared_name: None,
            tags: &[("stage", "production"), ("cost-centre", "4711")],
        },
        CreateRow {
            case: "a tag whose value carries characters the text rule admits",
            declared_name: Some("tags-text"),
            tags: &[("owner/team", "platform team: a+b=c")],
        },
    ];
    for (index, row) in ROWS.iter().enumerate() {
        let CreateRow {
            case,
            declared_name,
            tags,
        } = row;
        let router = build_router();
        let stack = format!("ap-tags-{index}");
        let (left, right) = (
            format!("ap-tags-left-{index}"),
            format!("ap-tags-right-{index}"),
        );
        let mut properties = json!({"Bucket": {"Ref": LEFT_ID}});
        if let Some(name) = declared_name {
            properties["Name"] = json!(name);
        }
        if !tags.is_empty() {
            properties["Tags"] = declared_tags(tags);
        }
        let published = deployed(
            &router,
            case,
            "CreateStack",
            &stack,
            &template(&left, &right, &properties),
            status::CREATE_COMPLETE,
        )
        .await;

        let name = published
            .get("PointName")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Ref output, got {published:?}"));
        if let Some(stated) = declared_name {
            assert_eq!(
                name, stated,
                "case {case:?}: the point carries the name the declaration stated"
            );
        }
        let arn = published
            .get("PointArn")
            .unwrap_or_else(|| panic!("case {case:?}: expected an Arn output, got {published:?}"));

        // The point really is there, under that name, fronting the bucket the declaration named.
        let (code, reported) = access_point(&router, case, name).await;
        assert_eq!(
            (code, xml_text(&reported, "Bucket").as_deref()),
            (200, Some(left.as_str())),
            "case {case:?}: GetAccessPoint({name}) must report the bucket it fronts, got \
             {code} {reported}"
        );

        // ...and the tag set that service holds on it is exactly the declared one.
        let held = listed_tags(&router, case, arn).await;
        assert_eq!(
            held,
            expected_tags(tags),
            "case {case:?}: expected the declared tag set on {arn}, got {held:?}"
        );
    }
}

/// What a row's second deployment re-states, and what that does to the access point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The point keeps its identity: the same name, ARN and alias, with the new tag set on it.
    InPlace,
    /// The declaration asks for a point the one that exists cannot become, so CloudFormation
    /// creates a new one and takes the old one down.
    Replacement,
}

/// One update row: the properties the second deployment states for the point, the tag set that
/// leaves it carrying, and what the change does to the point.
struct UpdateRow {
    case: &'static str,
    restated: Value,
    tags: &'static [(&'static str, &'static str)],
    outcome: Outcome,
}

/// The tags every row's FIRST deployment gives the point, which the second one is read against.
const BASE_TAGS: &[(&str, &str)] = &[("stage", "beta"), ("owner", "platform")];

/// RULE, second half: a deployment that re-states only the TAGS is applied to the point that
/// exists, which keeps its name, its ARN and its alias; one that re-states anything
/// `CreateAccessPoint` fixed REPLACES the point, and the point that replaces it carries the
/// declaration the deployment stated — the bucket it fronts, the network origin its VPC
/// configuration decides and the tags beside them — while the point it replaced is gone.
#[tokio::test]
async fn a_tag_change_is_applied_in_place_and_a_create_only_change_replaces_the_point() {
    // Every row leaves the point UNNAMED, which is how a template that lets CloudFormation name
    // the point is written: a replacement is then created under a name of its own rather than
    // under one the point it replaces still holds.
    let rows = [
        UpdateRow {
            case: "the tag set alone: one key re-valued, one dropped and one added",
            restated: json!({
                "Bucket": {"Ref": LEFT_ID},
                "Tags": declared_tags(&[("stage", "production"), ("note", "rolled")]),
            }),
            tags: &[("stage", "production"), ("note", "rolled")],
            outcome: Outcome::InPlace,
        },
        UpdateRow {
            case: "the bucket the point fronts",
            restated: json!({"Bucket": {"Ref": RIGHT_ID}, "Tags": declared_tags(BASE_TAGS)}),
            tags: BASE_TAGS,
            outcome: Outcome::Replacement,
        },
        UpdateRow {
            case: "the account the bucket lives under, beside a changed tag set",
            restated: json!({
                "Bucket": {"Ref": LEFT_ID},
                "BucketAccountId": ACCOUNT,
                "Tags": declared_tags(&[("stage", "production")]),
            }),
            tags: &[("stage", "production")],
            outcome: Outcome::Replacement,
        },
        UpdateRow {
            case: "a VPC configuration added to a point created without one",
            restated: json!({
                "Bucket": {"Ref": LEFT_ID},
                "VpcConfiguration": {"VpcId": "vpc-00000000000000042"},
                "Tags": declared_tags(BASE_TAGS),
            }),
            tags: BASE_TAGS,
            outcome: Outcome::Replacement,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let UpdateRow {
            case,
            restated,
            tags,
            outcome,
        } = row;
        let router = build_router();
        let stack = format!("ap-update-{index}");
        let (left, right) = (
            format!("ap-update-left-{index}"),
            format!("ap-update-right-{index}"),
        );
        let created = deployed(
            &router,
            case,
            "CreateStack",
            &stack,
            &template(
                &left,
                &right,
                &json!({"Bucket": {"Ref": LEFT_ID}, "Tags": declared_tags(BASE_TAGS)}),
            ),
            status::CREATE_COMPLETE,
        )
        .await;
        let read = |key: &str| {
            created
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: expected an output {key:?}"))
        };
        let (first_name, first_arn, first_alias) =
            (read("PointName"), read("PointArn"), read("PointAlias"));
        assert_eq!(
            listed_tags(&router, case, &first_arn).await,
            expected_tags(BASE_TAGS),
            "case {case:?}: the point starts with the tags its create carried"
        );

        let updated = deployed(
            &router,
            case,
            "UpdateStack",
            &stack,
            &template(&left, &right, restated),
            status::UPDATE_COMPLETE,
        )
        .await;
        let name = updated
            .get("PointName")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Ref output after the update"));
        let arn = updated
            .get("PointArn")
            .unwrap_or_else(|| panic!("case {case:?}: expected an Arn output after the update"));

        match outcome {
            Outcome::InPlace => {
                assert_eq!(
                    (name.as_str(), arn.as_str(), updated.get("PointAlias")),
                    (
                        first_name.as_str(),
                        first_arn.as_str(),
                        Some(&first_alias)
                    ),
                    "case {case:?}: a tag change leaves the point's own identity alone"
                );
            }
            Outcome::Replacement => {
                assert_ne!(
                    name, &first_name,
                    "case {case:?}: a change to a property the create fixed replaces the point, \
                     so the one in force carries a name of its own"
                );
                // The point it replaced is gone: that service holds nothing under the old name.
                let (code, gone) = access_point(&router, case, &first_name).await;
                assert_eq!(
                    (code, xml_text(&gone, "Code").as_deref()),
                    (404, Some("NoSuchAccessPoint")),
                    "case {case:?}: the replaced point is taken down, got {code} {gone}"
                );
            }
        }

        // Whichever point is in force carries the declaration the deployment stated.
        let (code, reported) = access_point(&router, case, name).await;
        let expected_bucket = match restated.get("Bucket").and_then(|bucket| {
            bucket
                .get("Ref")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        }) {
            Some(logical) if logical == RIGHT_ID => right.clone(),
            _ => left.clone(),
        };
        let expected_origin = match restated.get("VpcConfiguration") {
            Some(_) => "VPC",
            None => "Internet",
        };
        assert_eq!(
            (
                code,
                xml_text(&reported, "Bucket").as_deref(),
                xml_text(&reported, "NetworkOrigin").as_deref(),
            ),
            (200, Some(expected_bucket.as_str()), Some(expected_origin)),
            "case {case:?}: GetAccessPoint({name}) must report what the deployment asked for, \
             got {code} {reported}"
        );
        let held = listed_tags(&router, case, arn).await;
        assert_eq!(
            held,
            expected_tags(tags),
            "case {case:?}: expected the tag set the deployment states, got {held:?}"
        );
    }
}
