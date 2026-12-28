// SPDX-License-Identifier: CC0-1.0

//! The Amazon CloudWatch Internet Monitor monitor a stack declares, end to end over each
//! service's own wire: the monitor exists in that service itself under the name the declaration
//! asked for, the values the type publishes are the ones that service reported, an update of a
//! property its own API applies in place re-points the same monitor, deleting the stack takes it
//! away — and a `MonitorName` outside the form the type's schema states fails the deployment at
//! the pre-deployment stage rather than being accepted.
//!
//! RULE: a resource type Amazon Web Services publishes is one a template may declare, and a
//! declaration of it is DEPLOYED by calling the service that owns the type — so `Ref` resolves in
//! that service, `Fn::GetAtt` carries what that service reported, and a value the type's schema
//! does not admit is CloudFormation's own property-validation failure, never the
//! `Template format error: Unrecognized resource types` refusal reserved for a type
//! CloudFormation does not know.
//!
//! The rows of the deploy table differ along what the rule generalises over: how many application
//! resources the monitor observes (none, one, two), how large its city-network cap is (the floor
//! the schema admits, a value inside it, the ceiling), whether the declaration states a traffic
//! percentage, how many tags it gives the monitor (none, one, two), and how many monitors one
//! stack declares.
//!
//! The refusal rows differ along the CLASS of spelling the form does not admit: a name carrying a
//! space, one carrying punctuation outside the alphabet, one carrying a character the alphabet
//! only resembles, and the empty name — each reported as the `VALIDATION_ERROR` operation event
//! quoting the rejected value and the published pattern at the property's own JSON pointer, with
//! the stack rolled back and no monitor of that name anywhere. Its positive control is a name the
//! alphabet admits at its edges, which deploys.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, settled_stack, settled_stack_status, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_lifecycle::{form_encode, output_value};
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The resource type under test. Source:
/// `state::provisioner::internetmonitor_monitors::INTERNETMONITOR_MONITOR`.
const MONITOR: &str = "AWS::InternetMonitor::Monitor";

/// The logical id every template below declares its monitor under.
const LOGICAL_ID: &str = "Monitor";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for a type AWS publishes — so no row of either
/// table may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// Internet Monitor's signing name, which is also its ARN namespace and its endpoint prefix (that
/// model's `sigv4Name` / `awsService.arnNamespace`).
const INTERNETMONITOR: &str = "internetmonitor";

/// The collection that service binds its monitor operations under
/// (`POST /v20210603/Monitors`, `GET /v20210603/Monitors/{MonitorName}`).
const MONITORS_URI: &str = "/v20210603/Monitors";

/// The form `AWS::InternetMonitor::Monitor`'s schema states for its `MonitorName`, which is the
/// `@pattern` Internet Monitor publishes for `CreateMonitor$MonitorName` (source:
/// `smithy_query(query="operation", operation="CreateMonitor", model_path="services/\
/// service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/\
/// com-amazonaws-internetmonitor-internetmonitor20210603.json")`).
const MONITOR_NAME_PATTERN: &str = r"^[a-zA-Z0-9_.-]+$";

/// The configuration state a monitor settles in once that service has built it
/// (`MonitorConfigState`), and the state a created one is answered in.
const ACTIVE: &str = "ACTIVE";

/// The error code and HTTP status that service answers for a monitor the account does not hold,
/// which is what says a deleted stack really took the monitor away.
const NOT_FOUND_STATUS: u16 = 404;

/// The terminal stack statuses the rows below wait for. Source: `state::status`.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The validation CloudFormation names for the check that holds a declaration's properties to its
/// type's schema, the `EventType` a validation result is reported under, and the two words a
/// failed one carries. Source: `state::property_validation`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// The key a stack of this suite carries its own tag under: CloudFormation propagates it to a
/// monitor, whose provider applies the propagated set beside the declaration's own.
const STACK_TAG_KEY: &str = "sim2real";

/// The three tags CloudFormation records on every resource it provisions. Source:
/// `state::provisioning::{STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG}`.
const CLOUDFORMATION_TAG_PREFIX: &str = "aws:cloudformation:";

/// CloudFormation and the service that OWNS the declared type, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_internetmonitor_internetmonitor20210603::EmulatedService::new(engine),
    );
    router
}

/// One Internet Monitor call over the `restJson1` wire its model declares, on the method and URI
/// that operation's own `@http` binding names, signed for that model's own `sigv4Name`.
async fn internet_monitor(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let host = format!("{INTERNETMONITOR}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{INTERNETMONITOR}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed Internet Monitor request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Every monitor name that service holds for the account, which is what says whether a refused
/// deployment created one at all — a name the published form does not admit is refused by that
/// service's own read, so the LISTING is where such a name's absence shows.
async fn listed_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) = internet_monitor(router, "GET", MONITORS_URI, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListMonitors, got {status} with {answered}"
    );
    answered
        .get("Monitors")
        .and_then(Value::as_array)
        .map(|monitors| {
            monitors
                .iter()
                .filter_map(|monitor| monitor.get("MonitorName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// That service's own read of ONE monitor, by name.
async fn get_monitor(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    internet_monitor(
        router,
        "GET",
        &format!("{MONITORS_URI}/{}", form_encode(name)),
        None,
    )
    .await
}

/// The tags that service holds on one monitor, by the ARN the stack published — the `@httpLabel`
/// of `GET /tags/{ResourceArn}`, escaped as a single path segment the way an SDK sends a
/// non-greedy label.
async fn list_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> BTreeMap<String, String> {
    let (status, answered) =
        internet_monitor(router, "GET", &format!("/tags/{}", form_encode(arn)), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListTagsForResource for {arn}, got {status} with \
         {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The ARN that service holds a monitor of this account and Region under
/// (`arn:aws:internetmonitor:<region>:<account>:monitor/<name>`), built from the account the
/// engine mints rather than from a literal.
fn monitor_arn(name: &str) -> String {
    format!(
        "arn:aws:{INTERNETMONITOR}:{REGION}:{}:monitor/{name}",
        engine::emulator_account_id()
    )
}

/// The ARNs a declared monitor observes: application resources of this account, whose own
/// existence Internet Monitor does not check.
fn observed(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| {
            format!(
                "arn:aws:ec2:{REGION}:{}:vpc/vpc-0000000000000000{index}",
                engine::emulator_account_id()
            )
        })
        .collect()
}

/// One declared monitor as the `Resources` entry a template carries it as.
fn declaration(
    name: &str,
    resources: &[String],
    city_networks: i64,
    traffic_percentage: Option<i64>,
    tags: &[(&str, &str)],
) -> Value {
    let mut properties = json!({
        "MonitorName": name,
        "Status": ACTIVE,
        "MaxCityNetworksToMonitor": city_networks,
    });
    if !resources.is_empty() {
        properties["Resources"] = Value::Array(
            resources
                .iter()
                .map(|arn| Value::from(arn.as_str()))
                .collect(),
        );
    }
    if let Some(percentage) = traffic_percentage {
        properties["TrafficPercentageToMonitor"] = Value::from(percentage);
    }
    if !tags.is_empty() {
        properties["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    json!({ "Type": MONITOR, "Properties": properties })
}

/// The template one deploy row submits: its monitors, each publishing its `Ref`, its `MonitorArn`
/// and the `CreatedAt` that service recorded for it.
fn template(
    names: &[String],
    resources: &[String],
    city_networks: i64,
    traffic_percentage: Option<i64>,
    tags: &[(&str, &str)],
) -> String {
    let mut declared = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for (index, name) in names.iter().enumerate() {
        let logical = format!("{LOGICAL_ID}{index}");
        declared.insert(
            logical.clone(),
            declaration(name, resources, city_networks, traffic_percentage, tags),
        );
        outputs.insert(
            format!("Name{index}"),
            json!({ "Value": { "Ref": logical } }),
        );
        outputs.insert(
            format!("Arn{index}"),
            json!({ "Value": { "Fn::GetAtt": [logical, "MonitorArn"] } }),
        );
        outputs.insert(
            format!("CreatedAt{index}"),
            json!({ "Value": { "Fn::GetAtt": [logical, "CreatedAt"] } }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": declared,
        "Outputs": outputs,
    })
    .to_string()
}

/// One row of the deploy table.
struct Deploy {
    case: &'static str,
    /// How many application resources each declared monitor observes.
    resources: usize,
    /// The city-network cap the declaration states, and the one an update changes it to.
    city_networks: i64,
    updated_city_networks: i64,
    /// The traffic percentage the declaration states, or `None` for one that states none.
    traffic_percentage: Option<i64>,
    /// The tags the declaration gives each monitor.
    tags: &'static [(&'static str, &'static str)],
    /// How many monitors the stack declares.
    monitors: usize,
}

/// RULE: a template declaring `AWS::InternetMonitor::Monitor` is admitted, the monitor is created
/// in Internet Monitor itself under the declared name, the stack publishes that name as `Ref` and
/// the values that service reported as `Fn::GetAtt`, the monitor carries the declaration's tags
/// beside the ones CloudFormation propagates, an `UpdateStack` changing only the city-network cap
/// re-points the SAME monitor (its `CreatedAt` unchanged), and `DeleteStack` takes it away — after
/// which that service's own read of it answers its modelled 404.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_monitor_is_created_updated_and_deleted_in_that_service() {
    let rows = [
        Deploy {
            case: "a monitor observing nothing yet, at the floor the schema admits",
            resources: 0,
            city_networks: 1,
            updated_city_networks: 5,
            traffic_percentage: None,
            tags: &[],
            monitors: 1,
        },
        Deploy {
            case: "a monitor observing one resource, carrying one tag and a traffic percentage",
            resources: 1,
            city_networks: 100,
            updated_city_networks: 1,
            traffic_percentage: Some(50),
            tags: &[("owner", "networking")],
            monitors: 1,
        },
        Deploy {
            case: "two monitors in one stack, each observing two resources at the schema ceiling",
            resources: 2,
            city_networks: 500_000,
            updated_city_networks: 250_000,
            traffic_percentage: Some(100),
            tags: &[("owner", "networking"), ("tier", "prod")],
            monitors: 2,
        },
    ];
    for (row_index, row) in rows.iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let stack = format!("im-deploy-{row_index}");
        let names: Vec<String> = (0..row.monitors)
            .map(|index| format!("im-{row_index}-{index}"))
            .collect();
        let resources = observed(row.resources);

        let (status, created) = create_stack(
            &router,
            &stack,
            &template(
                &names,
                &resources,
                row.city_networks,
                row.traffic_percentage,
                row.tags,
            ),
            &[
                member("Tags.member.1.Key", STACK_TAG_KEY),
                member("Tags.member.1.Value", &stack),
            ],
        )
        .await;
        assert!(
            !created.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
             {created}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — a {MONITOR} is a type a template \
             may declare — got {status} with {created}"
        );

        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        let mut created_at_of = Vec::new();
        for (index, name) in names.iter().enumerate() {
            // `Ref` publishes the monitor's own name, which is what every call of that service on
            // a monitor binds as its URI label.
            let published_name = output_value(&described, &format!("Name{index}"));
            assert_eq!(
                published_name.as_deref(),
                Some(name.as_str()),
                "case {case:?}: expected Ref to publish the monitor's name, got {published_name:?}"
            );

            // ...and the monitor really is in that service, reported by its own read.
            let (read, reported) = get_monitor(&router, name).await;
            assert_eq!(
                read, 200,
                "case {case:?}: expected Internet Monitor to hold {name}, got {read} with \
                 {reported}"
            );
            assert_eq!(
                (
                    reported.get("MonitorName").and_then(Value::as_str),
                    reported.get("Status").and_then(Value::as_str),
                    reported
                        .get("MaxCityNetworksToMonitor")
                        .and_then(Value::as_i64),
                    reported
                        .get("TrafficPercentageToMonitor")
                        .and_then(Value::as_i64),
                    reported
                        .get("Resources")
                        .and_then(Value::as_array)
                        .map(Vec::len),
                ),
                (
                    Some(name.as_str()),
                    Some(ACTIVE),
                    Some(row.city_networks),
                    row.traffic_percentage,
                    Some(row.resources),
                ),
                "case {case:?}: expected the declared monitor in Internet Monitor, got {reported}"
            );

            // `Fn::GetAtt` carries what that service reported, not a value these naming rules
            // invented: the ARN it holds the monitor under and the instant of its own clock.
            let published_arn = output_value(&described, &format!("Arn{index}"));
            assert_eq!(
                (
                    published_arn.as_deref(),
                    reported.get("MonitorArn").and_then(Value::as_str),
                ),
                (
                    Some(monitor_arn(name).as_str()),
                    Some(monitor_arn(name).as_str()),
                ),
                "case {case:?}: expected Fn::GetAtt MonitorArn to be that service's own ARN, got \
                 {published_arn:?} against {reported}"
            );
            let published_created_at = output_value(&described, &format!("CreatedAt{index}"));
            assert_eq!(
                published_created_at.as_deref(),
                reported.get("CreatedAt").and_then(Value::as_str),
                "case {case:?}: expected Fn::GetAtt CreatedAt to be the instant that service \
                 recorded, got {published_created_at:?} against {reported}"
            );
            created_at_of.push(published_created_at);

            // The tags are the declaration's own BESIDE the ones CloudFormation propagates: the
            // stack-level key and the three records naming the stack and the resource's place in
            // it.
            let held = list_tags(&router, case, &monitor_arn(name)).await;
            for (key, value) in row.tags {
                assert_eq!(
                    held.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected the declared tag {key:?} on {name}, got {held:?}"
                );
            }
            assert_eq!(
                held.get(STACK_TAG_KEY).map(String::as_str),
                Some(stack.as_str()),
                "case {case:?}: expected the stack-level tag on {name}, got {held:?}"
            );
            assert_eq!(
                held.keys()
                    .filter(|key| key.starts_with(CLOUDFORMATION_TAG_PREFIX))
                    .count(),
                3,
                "case {case:?}: expected CloudFormation's own three records on {name}, got \
                 {held:?}"
            );
        }

        // An UPDATE of a property that service applies in place re-points the SAME monitor: its
        // name, its ARN and the instant the create recorded all stand.
        let (updated_status, updated) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack),
                member(
                    "TemplateBody",
                    &template(
                        &names,
                        &resources,
                        row.updated_city_networks,
                        row.traffic_percentage,
                        row.tags,
                    ),
                ),
                member("Tags.member.1.Key", STACK_TAG_KEY),
                member("Tags.member.1.Value", &stack),
            ],
        )
        .await;
        assert_eq!(
            updated_status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {updated_status} with \
             {updated}"
        );
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached, UPDATE_COMPLETE,
            "case {case:?}: expected the update to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        for (index, name) in names.iter().enumerate() {
            let (read, reported) = get_monitor(&router, name).await;
            assert_eq!(
                (
                    read,
                    reported
                        .get("MaxCityNetworksToMonitor")
                        .and_then(Value::as_i64),
                    reported.get("MonitorArn").and_then(Value::as_str),
                    reported
                        .get("CreatedAt")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                ),
                (
                    200,
                    Some(row.updated_city_networks),
                    Some(monitor_arn(name).as_str()),
                    created_at_of[index].clone(),
                ),
                "case {case:?}: expected the in-place update of {name}, got {reported}"
            );
        }

        // Deleting the stack takes the monitor away: that service's own read then answers its
        // modelled 404.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack).await;
        let reported = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            reported.is_empty() || reported == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {reported:?}"
        );
        for name in &names {
            let (gone_status, gone) = get_monitor(&router, name).await;
            assert_eq!(
                gone_status, NOT_FOUND_STATUS,
                "case {case:?}: expected {name} to be gone, got {gone_status} with {gone}"
            );
        }
    }
}

/// One row of the name-form table: the `MonitorName` a template declares, and whether the
/// pre-deployment stage refuses it.
struct NameRow {
    case: &'static str,
    name: &'static str,
    /// Whether the published form admits the name: a declaration it admits DEPLOYS.
    admitted: bool,
}

/// RULE: CloudFormation holds a declared property value to the `pattern` its resource type's
/// schema states, so a `MonitorName` outside the alphabet Internet Monitor publishes for it fails
/// the deployment at the pre-deployment stage — the operation records a `VALIDATION_ERROR` result
/// naming the resource, the validation, its status and failure mode, the rejected value beside the
/// form it is held to, and the property's own JSON pointer; the stack settles
/// `ROLLBACK_COMPLETE`, and no monitor of that name exists in that service at all. A name the form
/// admits is deployed instead, which is the control.
#[tokio::test(flavor = "current_thread")]
async fn a_monitor_name_outside_the_published_form_rolls_the_stack_back() {
    let rows = [
        NameRow {
            case: "a name carrying a space",
            name: "acme monitor",
            admitted: false,
        },
        NameRow {
            case: "a name carrying punctuation outside the alphabet",
            name: "acme!monitor",
            admitted: false,
        },
        NameRow {
            case: "a name carrying a character the alphabet only resembles",
            name: "acme/monitor",
            admitted: false,
        },
        NameRow {
            // The control: every character the alphabet admits, at the edges of the form.
            case: "a name over the whole alphabet the form admits",
            name: "Acme_monitor.1-2",
            admitted: true,
        },
    ];
    for (row_index, row) in rows.iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let stack = format!("im-name-{row_index}");
        let body = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                LOGICAL_ID: declaration(row.name, &[], 1, None, &[]),
            },
        })
        .to_string();

        // The SUBMIT is accepted whatever the declaration states for a property: the type is one
        // Amazon Web Services publishes.
        let (status, created) = create_stack(&router, &stack, &body, &[]).await;
        assert!(
            !created.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
             {created}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );

        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        let expected = if row.admitted {
            CREATE_COMPLETE
        } else {
            ROLLBACK_COMPLETE
        };
        assert_eq!(
            reached, expected,
            "case {case:?}: expected the stack to settle {expected}, got {reached} with failure \
             reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        let results = validation_results(&router, case, &stack).await;
        let expected_results: Vec<Vec<String>> = if row.admitted {
            Vec::new()
        } else {
            vec![vec![
                LOGICAL_ID.to_string(),
                MONITOR.to_string(),
                VALIDATION_ERROR.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                format!(
                    "Property value [{}] does not match pattern: {MONITOR_NAME_PATTERN}",
                    row.name
                ),
                format!("/Resources/{LOGICAL_ID}/Properties/MonitorName"),
            ]]
        };
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
        );

        // Internet Monitor, the service that OWNS the type, is the proof: a refused deployment
        // asked it for nothing, while an admitted one really created the monitor. The LISTING is
        // what answers either way — a read addressed by a name outside the published form is
        // refused by that service's own input validation rather than reporting an absence.
        let held = listed_names(&router, case).await;
        let expected_held: Vec<String> = if row.admitted {
            vec![row.name.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            held, expected_held,
            "case {case:?}: expected Internet Monitor to hold {expected_held:?}, got {held:?}"
        );
    }
}
