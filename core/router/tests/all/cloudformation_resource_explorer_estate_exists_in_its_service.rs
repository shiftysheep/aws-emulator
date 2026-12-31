// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares Amazon Web Services Resource Explorer resources really
//! creates them in Resource Explorer: the Region's index is one `GetIndex` reports, the view is
//! one `GetView` reads back, and the Region's default view is the one `GetDefaultView` answers.
//!
//! The rule under test: **a resource type a template declares and CloudFormation deploys is
//! created in the service that OWNS it, so that service's own read of the resource reports it —
//! never a stack that reports success while the owning service denies the resource exists.** For
//! this family the owning calls are `CreateIndex` (with `UpdateIndexType` for a declaration
//! asking for an `AGGREGATOR`), `CreateView` and `AssociateDefaultView`, each answering the
//! identity the declaring type's `Ref` publishes.
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the identifiers and makes the calls; Resource Explorer serves them and holds the resources),
//! so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the Region deployed in, the index type
//! the declaration asks for (`LOCAL`, `AGGREGATOR`, and a declaration stating none), which of
//! the three types the template declares, whether a view carries filters and included
//! properties, which readers the template publishes each identifier through (`Ref`, the type's
//! own `Fn::GetAtt` attribute, `Fn::Sub`), whether the declaration carries the type's own
//! `Tags`, and the template spelling (JSON with long-form intrinsics, YAML with the short-form
//! tags).
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]).
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element, outputs_of, physical_ids_of};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses —
/// and the deadline is only a safety net so a wait that will never be satisfied still ends. It
/// is far above every clock-owed span involved, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Resource Explorer's signing name, which is also its ARN namespace and endpoint prefix (that
/// model's own `sigv4Name` and `awsService.arnNamespace`).
const RESOURCE_EXPLORER: &str = "resource-explorer-2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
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
        service_com_amazonaws_resourceexplorer2_resourceexplorer::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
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
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// [`cloudformation`] for a call whose only member is the stack it addresses.
async fn on_stack(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    stack_name: &str,
) -> (u16, String) {
    cloudformation(
        router,
        region,
        action,
        &[("StackName".to_string(), stack_name.to_string())],
    )
    .await
}

/// Call one Resource Explorer operation over its restJson1 wire, signed for `region`.
async fn rex(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = match body {
        Some(document) => serde_json::to_vec(document).expect("the request body serializes"),
        None => Vec::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "host",
            format!("{RESOURCE_EXPLORER}.{region}.amazonaws.com"),
        )
        .header("content-type", "application/json")
        .header("authorization", authorization(RESOURCE_EXPLORER, region))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// What Resource Explorer reports for the Region's index (`POST /GetIndex`, which takes no
/// input: the index it reports is the one of the Region the request is signed for).
async fn get_index(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    rex(router, region, "POST", "/GetIndex", None).await
}

/// What Resource Explorer reports for one view (`POST /GetView`).
async fn get_view(router: &MultiServiceRouter, region: &str, view_arn: &str) -> (u16, Value) {
    rex(
        router,
        region,
        "POST",
        "/GetView",
        Some(&json!({ "ViewArn": view_arn })),
    )
    .await
}

/// The view the Region's default points at, out of `GetDefaultView`.
async fn default_view(router: &MultiServiceRouter, region: &str) -> Option<String> {
    let (status, answered) = rex(router, region, "POST", "/GetDefaultView", None).await;
    assert_eq!(
        status, 200,
        "GetDefaultView in {region} must answer 200, got {status} with {answered}"
    );
    answered
        .get("ViewArn")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The tags Resource Explorer holds on the resource at `arn`, out of its tag plane
/// (`GET /tags/{resourceArn}`), as the key-to-value map a client reads.
///
/// The ARN is one path SEGMENT, so its own `:` and `/` are escaped ([`form_encode`], the
/// encoder that leaves only RFC 3986's unreserved characters literal) rather than left to
/// address another path.
async fn resource_tags(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = rex(
        router,
        region,
        "GET",
        &format!("/tags/{}", form_encode(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({arn}) must answer 200, got {status} with {answered}"
    );
    tag_map(&answered)
}

/// The `Tags` member of an answer, as the key-to-value map a client reads.
fn tag_map(answered: &Value) -> BTreeMap<String, String> {
    answered
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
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

/// The reasons CloudFormation recorded for the resources of `stack_name`, so a stack that
/// failed names WHICH declaration the owning service refused rather than only its status.
async fn failure_reasons(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let (_, events) = on_stack(router, region, "DescribeStackEvents", stack_name).await;
    elements(&events, "ResourceStatusReason").join(" | ")
}

/// Resource Explorer's answer for the Region's index once it reports no index at all, looked at
/// again until it does or [`TERMINAL_DEADLINE`] passes.
///
/// `DeleteIndex` answers the index `DELETING` and that service drops the Region's content on its
/// own clock, so the index a stack deleted is still readable for as long as that takes: what this
/// waits for is the CONDITION — an account with no index in the Region — rather than a span of
/// the host's clock.
async fn index_once_gone(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, answered) = get_index(router, region).await;
        if status != 200 || Instant::now() >= deadline {
            return (status, answered);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same wait for a stack being DELETED, which ends with the stack gone.
async fn deleted_stack(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        if status != 200 {
            return described;
        }
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `arn` has the form Resource Explorer mints an INDEX ARN in, for `region`:
/// `…:resource-explorer-2:<region>:<account>:index/<id>`.
fn is_index_arn(arn: &str, region: &str) -> bool {
    arn.strip_prefix(&format!(
        "arn:aws:{RESOURCE_EXPLORER}:{region}:{ACCOUNT}:index/"
    ))
    .is_some_and(|id| !id.is_empty())
}

/// Whether `arn` has the form Resource Explorer mints a VIEW ARN in: the same prefix, the
/// `view/` path, the view's own NAME and then the identifier that service assigned.
fn is_view_arn(arn: &str, region: &str, view_name: &str) -> bool {
    arn.strip_prefix(&format!(
        "arn:aws:{RESOURCE_EXPLORER}:{region}:{ACCOUNT}:view/{view_name}/"
    ))
    .is_some_and(|id| !id.is_empty())
}

/// One row: a template declaring Resource Explorer resources, and what the row says must be read
/// back out of that service.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region every ARN carries.
    region: &'static str,
    /// The index's logical id in the template.
    index_logical_id: &'static str,
    /// The template body.
    template: fn() -> String,
    /// The `IndexType` Resource Explorer must report for the index.
    index_type: &'static str,
    /// The outputs whose value must be the index's ARN.
    index_outputs: &'static [&'static str],
    /// The view the template declares, where it declares one: its logical id, its declared
    /// `ViewName`, the outputs carrying its ARN, and the filter string it must come back with.
    view: Option<DeclaredView>,
    /// Whether the template declares the Region's default-view association over that view.
    associates_default_view: bool,
    /// The tags the index's declaration asks for, which Resource Explorer must then hold on it
    /// beside the ones CloudFormation records about every resource it provisions.
    declared_index_tags: &'static [(&'static str, &'static str)],
    /// The STACK-level `Tags` the `CreateStack` call carries, which CloudFormation propagates to
    /// the resources of a stack.
    stack_tags: &'static [(&'static str, &'static str)],
}

/// The view one row declares.
struct DeclaredView {
    logical_id: &'static str,
    view_name: &'static str,
    outputs: &'static [&'static str],
    filter_string: Option<&'static str>,
    included_properties: &'static [&'static str],
}

/// One re-deployment of a stack that already holds a Resource Explorer estate: what the new
/// declaration states, and what the owning service must then report for the resources the stack
/// already has.
struct Redeployment {
    case: &'static str,
    /// The index's own `Tags` the new declaration states.
    index_tags: Value,
    /// The view's `Filters` document the new declaration states.
    filter: Value,
    /// The tags the index must then carry, beside the ones CloudFormation records itself.
    expected_tags: &'static [(&'static str, &'static str)],
    /// The tag keys this deployment no longer declares, which must be off the live index.
    absent_tags: &'static [&'static str],
    /// The filter string the view must then report.
    expected_filter: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: an index alone, with `Ref` and `Fn::GetAtt Arn` published side by
        // side — the values a client reads the identifier from — and a declaration stating no
        // type at all.
        Row {
            case: "the index alone, no declared type",
            region: "us-west-2",
            index_logical_id: "Index",
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Resources": {
                        "Index": { "Type": "AWS::ResourceExplorer2::Index" },
                    },
                    "Outputs": {
                        "IndexRef": { "Value": { "Ref": "Index" } },
                        "IndexArn": { "Value": { "Fn::GetAtt": ["Index", "Arn"] } },
                    },
                })
                .to_string()
            },
            index_type: "LOCAL",
            index_outputs: &["IndexRef", "IndexArn"],
            view: None,
            associates_default_view: false,
            declared_index_tags: &[],
            stack_tags: &[],
        },
        // A LOCAL index with its own tags, a view with filters and included properties, and the
        // Region's default pointed at that view — the three types together, in another Region,
        // with the identifiers read through `Fn::Sub` as well.
        Row {
            case: "a local index, a filtered view and the Region's default",
            region: "eu-central-1",
            index_logical_id: "LocalIndex",
            template: || {
                json!({
                    "Resources": {
                        "LocalIndex": {
                            "Type": "AWS::ResourceExplorer2::Index",
                            "Properties": {
                                "Type": "LOCAL",
                                "Tags": { "owner": "platform", "tier": "search" },
                            },
                        },
                        "TeamView": {
                            "Type": "AWS::ResourceExplorer2::View",
                            "DependsOn": "LocalIndex",
                            "Properties": {
                                "ViewName": "team-view",
                                "Filters": { "FilterString": "service:sqs" },
                                "IncludedProperties": [{ "Name": "tags" }],
                            },
                        },
                        "Default": {
                            "Type": "AWS::ResourceExplorer2::DefaultViewAssociation",
                            "Properties": { "ViewArn": { "Ref": "TeamView" } },
                        },
                    },
                    "Outputs": {
                        "IndexRef": { "Value": { "Ref": "LocalIndex" } },
                        "IndexArn": { "Value": { "Fn::GetAtt": ["LocalIndex", "Arn"] } },
                        "IndexSubstituted": { "Value": { "Fn::Sub": "${LocalIndex}" } },
                        "ViewRef": { "Value": { "Ref": "TeamView" } },
                        "ViewArn": { "Value": { "Fn::GetAtt": ["TeamView", "ViewArn"] } },
                        "Principal": {
                            "Value": { "Fn::GetAtt": ["Default", "AssociatedAwsPrincipal"] },
                        },
                    },
                })
                .to_string()
            },
            index_type: "LOCAL",
            index_outputs: &["IndexRef", "IndexArn", "IndexSubstituted"],
            view: Some(DeclaredView {
                logical_id: "TeamView",
                view_name: "team-view",
                outputs: &["ViewRef", "ViewArn"],
                filter_string: Some("service:sqs"),
                included_properties: &["tags"],
            }),
            associates_default_view: true,
            declared_index_tags: &[("owner", "platform"), ("tier", "search")],
            stack_tags: &[("stack-level", "propagated")],
        },
        // The YAML spelling with short-form intrinsics, an AGGREGATOR index — the one type
        // `CreateIndex` cannot make on its own, so the provider promotes it — and a view with no
        // filter at all.
        Row {
            case: "the YAML spelling, an aggregator index and an unfiltered view",
            region: "ap-northeast-1",
            index_logical_id: "Aggregator",
            template: || {
                "\
Resources:
  Aggregator:
    Type: AWS::ResourceExplorer2::Index
    Properties:
      Type: AGGREGATOR
      Tags:
        team: soc
  AllResources:
    Type: AWS::ResourceExplorer2::View
    DependsOn: Aggregator
    Properties:
      ViewName: soc-view
Outputs:
  IndexArn:
    Value: !GetAtt Aggregator.Arn
  IndexRef:
    Value: !Ref Aggregator
  ViewRef:
    Value: !Ref AllResources
"
                .to_string()
            },
            index_type: "AGGREGATOR",
            index_outputs: &["IndexArn", "IndexRef"],
            view: Some(DeclaredView {
                logical_id: "AllResources",
                view_name: "soc-view",
                outputs: &["ViewRef"],
                filter_string: None,
                included_properties: &[],
            }),
            associates_default_view: false,
            declared_index_tags: &[("team", "soc")],
            stack_tags: &[("cost-centre", "soc-ops"), ("env", "test")],
        },
        // The view declared FIRST and with no `DependsOn` at all, so the deployment reaches it
        // before the index, and with an explicit `Scope`: the Region holds one index whichever
        // order the two are created in, and the index the stack publishes is that one.
        Row {
            case: "the view declared first, with an explicit scope and no DependsOn",
            region: "sa-east-1",
            index_logical_id: "Index",
            template: || {
                json!({
                    "Resources": {
                        "ScopedView": {
                            "Type": "AWS::ResourceExplorer2::View",
                            "Properties": {
                                "ViewName": "scoped-view",
                                "Scope": format!("arn:aws:iam::{ACCOUNT}:root"),
                                "Filters": { "FilterString": "region:sa-east-1" },
                            },
                        },
                        "Index": {
                            "Type": "AWS::ResourceExplorer2::Index",
                            "Properties": { "Type": "LOCAL" },
                        },
                    },
                    "Outputs": {
                        "IndexRef": { "Value": { "Ref": "Index" } },
                        "ViewRef": { "Value": { "Ref": "ScopedView" } },
                    },
                })
                .to_string()
            },
            index_type: "LOCAL",
            index_outputs: &["IndexRef"],
            view: Some(DeclaredView {
                logical_id: "ScopedView",
                view_name: "scoped-view",
                outputs: &["ViewRef"],
                filter_string: Some("region:sa-east-1"),
                included_properties: &[],
            }),
            associates_default_view: false,
            declared_index_tags: &[],
            stack_tags: &[],
        },
    ]
}

/// Every Resource Explorer resource a stack declares exists in Resource Explorer itself: the
/// Region's index is one `GetIndex` reports — with the ARN the stack published, the type the
/// declaration asked for and the `ACTIVE` state a usable index is in — the view is one `GetView`
/// reads back with the filters it was declared with, and the Region's default points at it.
#[tokio::test]
async fn a_stack_declared_resource_explorer_estate_exists_in_resource_explorer() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = build_router();
        let case = row.case;
        let region = row.region;
        let stack_name = format!("rex-estate-{index}");

        let mut members = vec![
            ("StackName".to_string(), stack_name.clone()),
            ("TemplateBody".to_string(), (row.template)()),
        ];
        for (position, (key, value)) in row.stack_tags.iter().enumerate() {
            let slot = position + 1;
            members.push((format!("Tags.member.{slot}.Key"), (*key).to_string()));
            members.push((format!("Tags.member.{slot}.Value"), (*value).to_string()));
        }
        let (status, body) = cloudformation(&router, region, "CreateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert_eq!(
            stack_status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {stack_status} \
             because {}",
            failure_reasons(&router, region, &stack_name).await
        );

        let (status, listed) = on_stack(&router, region, "ListStackResources", &stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListStackResources, got {status} with body \
             {listed}"
        );
        let physical_ids = physical_ids_of(&listed);
        let index_arn = physical_ids
            .get(row.index_logical_id)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no physical id for {} in {listed}",
                    row.index_logical_id
                )
            });
        assert!(
            is_index_arn(&index_arn, region),
            "case {case:?}: expected the index's physical id to be the ARN Resource Explorer \
             mints in {region}, got {index_arn:?}"
        );

        // THE DEFECT: the index the stack provisioned is one the data plane reports.
        let (status, reported) = get_index(&router, region).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetIndex to answer 200 for the index the stack created, got \
             {status} with {reported}"
        );
        assert_eq!(
            reported.get("Arn").and_then(Value::as_str),
            Some(index_arn.as_str()),
            "case {case:?}: expected GetIndex to report the ARN the stack published, got \
             {reported}"
        );
        assert_eq!(
            reported.get("Type").and_then(Value::as_str),
            Some(row.index_type),
            "case {case:?}: expected the index type the declaration asked for, got {reported}"
        );
        assert_eq!(
            reported.get("State").and_then(Value::as_str),
            Some("ACTIVE"),
            "case {case:?}: expected a settled index, got {reported}"
        );

        // Every output the template publishes over the index carries that same string.
        let outputs = outputs_of(&described);
        for key in row.index_outputs {
            assert_eq!(
                outputs.get(*key).map(String::as_str),
                Some(index_arn.as_str()),
                "case {case:?}: expected output {key:?} to be the index ARN {index_arn}, got \
                 {outputs:?}"
            );
        }
        assert_eq!(
            outputs.get("IndexState").map(String::as_str),
            None,
            "case {case:?}: this row publishes no IndexState output, got {outputs:?}"
        );

        // The tags the declaration asked for reached that service, beside the stack's own and
        // the three records CloudFormation keeps about every resource it provisions.
        let held = resource_tags(&router, region, &index_arn).await;
        for (key, value) in row.declared_index_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key}={value} on {index_arn}, got \
                 {held:?}"
            );
        }
        for (key, value) in row.stack_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the stack's own tag {key}={value} to be propagated to \
                 {index_arn}, got {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:stack-name").map(String::as_str),
            Some(stack_name.as_str()),
            "case {case:?}: expected CloudFormation's own record of the stack on {index_arn}, \
             got {held:?}"
        );
        assert_eq!(
            held.get("aws:cloudformation:logical-id").map(String::as_str),
            Some(row.index_logical_id),
            "case {case:?}: expected CloudFormation's own record of the logical id on \
             {index_arn}, got {held:?}"
        );

        // And so does the view, read back through that service's own `GetView` under the ARN
        // the stack published for it.
        if let Some(view) = row.view.as_ref() {
            let view_arn = physical_ids
                .get(view.logical_id)
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no physical id for {} in {listed}",
                        view.logical_id
                    )
                });
            assert!(
                is_view_arn(&view_arn, region, view.view_name),
                "case {case:?}: expected the view's physical id to be the ARN Resource Explorer \
                 mints around the declared name {}, got {view_arn:?}",
                view.view_name
            );
            for key in view.outputs {
                assert_eq!(
                    outputs.get(*key).map(String::as_str),
                    Some(view_arn.as_str()),
                    "case {case:?}: expected output {key:?} to be the view ARN {view_arn}, got \
                     {outputs:?}"
                );
            }
            let (status, answered) = get_view(&router, region, &view_arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetView to answer 200 for the view the stack created, \
                 got {status} with {answered}"
            );
            let reported_view = answered.get("View").cloned().unwrap_or(Value::Null);
            assert_eq!(
                reported_view.get("ViewName").and_then(Value::as_str),
                Some(view.view_name),
                "case {case:?}: expected the declared view name, got {reported_view}"
            );
            assert_eq!(
                reported_view
                    .get("Filters")
                    .and_then(|filters| filters.get("FilterString"))
                    .and_then(Value::as_str),
                view.filter_string,
                "case {case:?}: expected the declared filter string, got {reported_view}"
            );
            let included: Vec<String> = reported_view
                .get("IncludedProperties")
                .and_then(Value::as_array)
                .map(|properties| {
                    properties
                        .iter()
                        .filter_map(|property| property.get("Name").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                included, view.included_properties,
                "case {case:?}: expected the declared included properties {:?}, got {included:?}",
                view.included_properties
            );

            if row.associates_default_view {
                assert_eq!(
                    default_view(&router, region).await.as_deref(),
                    Some(view_arn.as_str()),
                    "case {case:?}: expected the Region's default view to be the one the stack \
                     associated"
                );
                assert_eq!(
                    outputs.get("Principal").map(String::as_str),
                    Some(ACCOUNT),
                    "case {case:?}: expected the association to publish the principal the view \
                     is the default for, got {outputs:?}"
                );
            }
        }
    }
}

/// Deleting the stack takes the estate away in Resource Explorer itself: the index the stack
/// published an ARN for is no longer one `GetIndex` reports, and the Region's default view is
/// cleared with the association that set it.
#[tokio::test]
async fn deleting_the_stack_removes_the_resource_explorer_estate_it_created() {
    let router = build_router();
    let case = "an estate deleted with its stack";
    let region = "us-east-1";
    let stack_name = "rex-estate-deleted";
    let template = json!({
        "Resources": {
            "Index": {
                "Type": "AWS::ResourceExplorer2::Index",
                "Properties": { "Type": "LOCAL" },
            },
            "View": {
                "Type": "AWS::ResourceExplorer2::View",
                "DependsOn": "Index",
                "Properties": { "ViewName": "dropped-view" },
            },
            "Default": {
                "Type": "AWS::ResourceExplorer2::DefaultViewAssociation",
                "Properties": { "ViewArn": { "Ref": "View" } },
            },
        },
        "Outputs": {
            "IndexRef": { "Value": { "Ref": "Index" } },
            "ViewRef": { "Value": { "Ref": "View" } },
        },
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {stack_status} because \
         {}",
        failure_reasons(&router, region, stack_name).await
    );
    let outputs = outputs_of(&described);
    let index_arn = outputs
        .get("IndexRef")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no IndexRef output in {described}"));
    let view_arn = outputs
        .get("ViewRef")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no ViewRef output in {described}"));
    assert_eq!(
        default_view(&router, region).await.as_deref(),
        Some(view_arn.as_str()),
        "case {case:?}: expected the Region's default view to be the one the stack associated"
    );

    let (status, deleted) = on_stack(&router, region, "DeleteStack", stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let described = deleted_stack(&router, region, stack_name).await;
    let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert!(
        stack_status.is_empty() || stack_status == "DELETE_COMPLETE",
        "case {case:?}: expected the stack to be deleted, got {stack_status:?} with {described}"
    );

    // The Region holds no index any more, so the data plane answers the refusal it answers for
    // an account with none in the Region — once Resource Explorer has finished dropping the
    // Region's content, which its own `DeleteIndex` leaves running.
    let (status, refused) = index_once_gone(&router, region).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected GetIndex to answer 404 once the stack is deleted, got {status} \
         with {refused}"
    );
    assert_eq!(
        refused.get("__type").and_then(Value::as_str),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected the modelled not-found code, got {refused}"
    );
    assert_eq!(
        refused.get("message").and_then(Value::as_str),
        Some("No index found for the account."),
        "case {case:?}: expected the fixed sentence that reports an account with no index, got \
         {refused}"
    );
    assert!(
        index_arn.contains("index/"),
        "case {case:?}: expected the published identifier to be an index ARN, got {index_arn:?}"
    );

    // The Region's default view went with the association that set it.
    assert_eq!(
        default_view(&router, region).await, None,
        "case {case:?}: expected the Region to hold no default view once the stack is deleted"
    );
}

/// A declaration Resource Explorer refuses fails the RESOURCE and rolls the stack back, rather
/// than reporting a view configured differently from what the template asked for: a view's
/// `Filters.FilterString` "supports only filter prefixes with optional operators. It doesn't
/// support free-form text".
#[tokio::test]
async fn a_free_text_view_filter_fails_the_resource_the_way_the_owning_service_refuses_it() {
    let router = build_router();
    let case = "a free-text filter string";
    let region = "us-east-2";
    let stack_name = "rex-free-text-filter";
    let template = json!({
        "Resources": {
            "Index": { "Type": "AWS::ResourceExplorer2::Index" },
            "View": {
                "Type": "AWS::ResourceExplorer2::View",
                "DependsOn": "Index",
                "Properties": {
                    "ViewName": "free-text",
                    "Filters": { "FilterString": "production" },
                },
            },
        },
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — both types are ones a template may \
         declare — got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert!(
        stack_status.starts_with("ROLLBACK") || stack_status == "CREATE_FAILED",
        "case {case:?}: expected the stack to fail and roll back rather than report a view \
         configured differently from the declaration, got {stack_status:?} with {described}"
    );

    // Nothing of the estate is left behind: the rollback took the index the stack had created
    // back out of Resource Explorer.
    let (status, refused) = index_once_gone(&router, region).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no index to be left behind by the rolled-back stack, got \
         {status} with {refused}"
    );
}

/// A later deployment that changes what a Resource Explorer resource is declared with is applied
/// to the resource the stack ALREADY has, through the owning service's own calls: the index keeps
/// the ARN the stack published while its tags are reconciled, and the view keeps its `ViewArn`
/// while `UpdateView` writes the filters the new declaration states.
///
/// The rows differ along what the rule generalises over: the resource whose declaration changed,
/// which of its properties the change touches, whether a key is added, re-valued or dropped, and
/// whether a filter string is written, rewritten or taken away.
#[tokio::test]
async fn a_changed_declaration_is_applied_to_the_resources_the_stack_already_has() {
    let router = build_router();
    let region = "eu-west-1";
    let stack_name = "rex-estate-updated";
    let template = |index_tags: Value, filter: Value| {
        json!({
            "Resources": {
                "Index": {
                    "Type": "AWS::ResourceExplorer2::Index",
                    "Properties": { "Type": "LOCAL", "Tags": index_tags },
                },
                "View": {
                    "Type": "AWS::ResourceExplorer2::View",
                    "DependsOn": "Index",
                    "Properties": {
                        "ViewName": "updated-view",
                        "Filters": filter,
                    },
                },
            },
            "Outputs": {
                "IndexRef": { "Value": { "Ref": "Index" } },
                "ViewRef": { "Value": { "Ref": "View" } },
            },
        })
        .to_string()
    };

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            (
                "TemplateBody".to_string(),
                template(
                    json!({ "owner": "platform", "dropped": "yes" }),
                    json!({ "FilterString": "service:sqs" }),
                ),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "expected the stack to reach CREATE_COMPLETE, got {stack_status} because {}",
        failure_reasons(&router, region, stack_name).await
    );
    let outputs = outputs_of(&described);
    let index_arn = outputs
        .get("IndexRef")
        .cloned()
        .unwrap_or_else(|| panic!("no IndexRef output in {described}"));
    let view_arn = outputs
        .get("ViewRef")
        .cloned()
        .unwrap_or_else(|| panic!("no ViewRef output in {described}"));

    // The rows: each is one `UpdateStack` of the same stack, and what the owning service must
    // then report for the two resources it already holds.
    let rows: &[Redeployment] = &[
        Redeployment {
            case: "a tag added, one re-valued and one dropped, and the filter rewritten",
            index_tags: json!({ "owner": "search", "tier": "audit" }),
            filter: json!({ "FilterString": "service:sns" }),
            expected_tags: &[("owner", "search"), ("tier", "audit")],
            absent_tags: &["dropped"],
            expected_filter: Some("service:sns"),
        },
        Redeployment {
            case: "the declaration's own tags cleared and the filter emptied",
            index_tags: json!({}),
            filter: json!({ "FilterString": "" }),
            expected_tags: &[],
            absent_tags: &["owner", "tier", "dropped"],
            expected_filter: Some(""),
        },
    ];

    for Redeployment {
        case,
        index_tags,
        filter,
        expected_tags,
        absent_tags,
        expected_filter,
    } in rows
    {
        let (status, body) = cloudformation(
            &router,
            region,
            "UpdateStack",
            &[
                ("StackName".to_string(), stack_name.to_string()),
                (
                    "TemplateBody".to_string(),
                    template(index_tags.clone(), filter.clone()),
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
        );
        let (stack_status, _) = settled_stack(&router, region, stack_name).await;
        assert_eq!(
            stack_status, "UPDATE_COMPLETE",
            "case {case:?}: expected the stack to reach UPDATE_COMPLETE, got {stack_status} \
             because {}",
            failure_reasons(&router, region, stack_name).await
        );

        // The index the stack already had is the one the data plane still reports, under the
        // very ARN the create published: a changed declaration is applied where it stands rather
        // than replacing the Region's one index.
        let (status, reported) = get_index(&router, region).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetIndex to still report the index the stack created, got \
             {status} with {reported}"
        );
        assert_eq!(
            reported.get("Arn").and_then(Value::as_str),
            Some(index_arn.as_str()),
            "case {case:?}: expected the index to keep the ARN the stack published, got \
             {reported}"
        );
        let held = tag_map(&reported);
        for (key, value) in *expected_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key}={value} on the index, got {held:?}"
            );
        }
        for key in *absent_tags {
            assert_eq!(
                held.get(*key), None,
                "case {case:?}: expected the tag {key} this deployment no longer declares to be \
                 off the index, got {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:stack-name").map(String::as_str),
            Some(stack_name),
            "case {case:?}: expected CloudFormation's own record of the stack to stay on the \
             index, got {held:?}"
        );

        // And the view keeps its own ARN while the filter the new declaration states is written.
        let (status, answered) = get_view(&router, region, &view_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetView to still report the view the stack created, got \
             {status} with {answered}"
        );
        assert_eq!(
            answered
                .get("View")
                .and_then(|view| view.get("Filters"))
                .and_then(|filters| filters.get("FilterString"))
                .and_then(Value::as_str),
            *expected_filter,
            "case {case:?}: expected the filter string the new declaration states, got {answered}"
        );
    }
}

/// The whole life of a Region's index declared on its own: it is read back through `GetIndex`
/// under the ARN the stack published, a later deployment that only re-tags the stack applies the
/// new set to that same index, and deleting the stack turns Resource Explorer back off in the
/// Region.
///
/// The re-tagging deployment carries NO template at all (`UsePreviousTemplate`), which is how a
/// client changes only the tags CloudFormation propagates: the resource's own declaration is
/// unchanged, so what reaches the owning service is the tag reconciliation alone.
#[tokio::test]
async fn an_index_declared_on_its_own_is_read_back_retagged_and_deleted_with_its_stack() {
    let router = build_router();
    let case = "a local index on its own";
    let region = "us-west-2";
    let stack_name = "rex-local-index-lifecycle";
    let template = json!({
        "Resources": {
            "Index": {
                "Type": "AWS::ResourceExplorer2::Index",
                "Properties": { "Type": "LOCAL", "Tags": { "owner": "platform" } },
            },
        },
        "Outputs": {
            "IndexRef": { "Value": { "Ref": "Index" } },
            "IndexState": { "Value": { "Fn::GetAtt": ["Index", "IndexState"] } },
        },
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), template),
            ("Tags.member.1.Key".to_string(), "env".to_string()),
            ("Tags.member.1.Value".to_string(), "test".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {stack_status} because {}",
        failure_reasons(&router, region, stack_name).await
    );
    let outputs = outputs_of(&described);
    let index_arn = outputs
        .get("IndexRef")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no IndexRef output in {described}"));
    // The state the type publishes is the one that service reports for a settled index, never a
    // stand-in the naming rules computed.
    assert_eq!(
        outputs.get("IndexState").map(String::as_str),
        Some("ACTIVE"),
        "case {case:?}: expected the published IndexState to be the one that service reports, \
         got {outputs:?}"
    );

    let (status, reported) = get_index(&router, region).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetIndex to report the index the stack created, got {status} \
         with {reported}"
    );
    assert_eq!(
        reported.get("Arn").and_then(Value::as_str),
        Some(index_arn.as_str()),
        "case {case:?}: expected the ARN the stack published, got {reported}"
    );
    assert_eq!(
        tag_map(&reported).get("env").map(String::as_str),
        Some("test"),
        "case {case:?}: expected the stack's own tag on the index, got {reported}"
    );

    // A deployment that changes only the stack's own tags: the resource's declaration is
    // unchanged, so the index keeps its ARN and the new set reaches it through the tag plane.
    let (status, body) = cloudformation(
        &router,
        region,
        "UpdateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("UsePreviousTemplate".to_string(), "true".to_string()),
            ("Tags.member.1.Key".to_string(), "env".to_string()),
            ("Tags.member.1.Value".to_string(), "staging".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    let (stack_status, _) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "UPDATE_COMPLETE",
        "case {case:?}: expected the stack to reach UPDATE_COMPLETE, got {stack_status} because \
         {}",
        failure_reasons(&router, region, stack_name).await
    );
    let (status, reported) = get_index(&router, region).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetIndex to still report the index after the re-tagging \
         deployment, got {status} with {reported}"
    );
    assert_eq!(
        reported.get("Arn").and_then(Value::as_str),
        Some(index_arn.as_str()),
        "case {case:?}: expected the index to keep the ARN the stack published, got {reported}"
    );
    let held = tag_map(&reported);
    assert_eq!(
        held.get("env").map(String::as_str),
        Some("staging"),
        "case {case:?}: expected the re-valued stack tag on the index, got {held:?}"
    );
    assert_eq!(
        held.get("owner").map(String::as_str),
        Some("platform"),
        "case {case:?}: expected the declaration's own tag to stay on the index, got {held:?}"
    );

    // A deployment that changes the DECLARATION's own tags: the resource's `Tags` are the one
    // property of it neither `CreateIndex` nor `UpdateIndexType` can change on an index that
    // exists, so the change reaches that service through the tag plane and the index keeps the
    // ARN the stack published — this is the "in place" of an index re-tagged by a later
    // deployment.
    let retagged = json!({
        "Resources": {
            "Index": {
                "Type": "AWS::ResourceExplorer2::Index",
                "Properties": { "Type": "LOCAL", "Tags": { "owner": "search" } },
            },
        },
        "Outputs": {
            "IndexRef": { "Value": { "Ref": "Index" } },
            "IndexState": { "Value": { "Fn::GetAtt": ["Index", "IndexState"] } },
        },
    })
    .to_string();
    let (status, body) = cloudformation(
        &router,
        region,
        "UpdateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), retagged),
            ("Tags.member.1.Key".to_string(), "env".to_string()),
            ("Tags.member.1.Value".to_string(), "staging".to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the re-tagging UpdateStack, got {status} with body \
         {body}"
    );
    let (stack_status, _) = settled_stack(&router, region, stack_name).await;
    assert_eq!(
        stack_status, "UPDATE_COMPLETE",
        "case {case:?}: expected the re-tagging deployment to reach UPDATE_COMPLETE, got \
         {stack_status} because {}",
        failure_reasons(&router, region, stack_name).await
    );
    let (status, reported) = get_index(&router, region).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetIndex to still report the index after its declaration was \
         re-tagged, got {status} with {reported}"
    );
    assert_eq!(
        reported.get("Arn").and_then(Value::as_str),
        Some(index_arn.as_str()),
        "case {case:?}: expected the index to be re-tagged IN PLACE rather than replaced, got \
         {reported}"
    );
    let held = tag_map(&reported);
    assert_eq!(
        held.get("owner").map(String::as_str),
        Some("search"),
        "case {case:?}: expected the re-valued declared tag on the index, got {held:?}"
    );

    // And deleting the stack turns Resource Explorer back off in the Region.
    let (status, deleted) = on_stack(&router, region, "DeleteStack", stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let described = deleted_stack(&router, region, stack_name).await;
    let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert!(
        stack_status.is_empty() || stack_status == "DELETE_COMPLETE",
        "case {case:?}: expected the stack to be deleted, got {stack_status:?} with {described}"
    );
    let (status, refused) = index_once_gone(&router, region).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the Region to hold no index once the stack is deleted, got \
         {status} with {refused}"
    );
}
