// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ADDITIONAL ATTRIBUTES a `PutLogEvents` entity carries beside its
//! identity, and what the response says when one of them cannot be read.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response that is not computed from the shared store cannot pass.
//!
//! The rule under test: `Entity$attributes` are "additional attributes of the entity that are
//! not used to specify the identity of the entity" — each one a COORDINATE its producer states
//! about itself, named the way the guide the member links to names them: one of the names that
//! guide publishes, or a producer's own in the same `<Namespace>.<Name>` form. A word that
//! names no coordinate of anything is no attribute of an entity, which the call reports as
//! `rejectedEntityInfo.errorType` `InvalidAttributes` while still ingesting the batch and
//! reporting no `rejectedLogEventsInfo`. What a name STATES is the producer's own observation:
//! text held to the length its shape declares (`EntityAttributesValue`, 1..512) and to nothing
//! else — EXCEPT where the coordinate is one the SERVICE defines the values of (the platform an
//! entity runs on), which is readable only as one of those values and is rejected the same way
//! a name that names no coordinate is.
//!
//! The table spans what the rule generalises over: which name the value is stated under (the
//! guide's own names and a producer's namespaced ones), a value the guide documents for that
//! name, one it documents for ANOTHER name, text no guide documents, names that name no
//! attribute at all, every value a name drawn from a value set admits and values outside it,
//! and how many attributes the map holds — up to the whole count the member admits
//! (`EntityAttributes`, map length 0..10).

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// The log group every case below ingests into.
const GROUP: &str = "/entity/attributes";

/// The log stream every case below ingests into.
const STREAM: &str = "stream";

/// The `attributes` names the guide publishes, in the order it lists them. Source: the
/// CloudWatch User Guide table of entity attributes that `Entity$attributes` links to
/// (`smithy_query(query="doc", shape="Entity", member="attributes")` — "For details about how to
/// use the attributes, see How to add related information to telemetry").
const PUBLISHED_ATTRIBUTE_NAMES: [&str; 16] = [
    "AWS.Application",
    "AWS.Application.ARN",
    "AWS.ServiceNameSource",
    "EC2.AutoScalingGroup",
    "EC2.InstanceId",
    "EKS.Cluster",
    "Host",
    "K8s.Cluster",
    "K8s.Namespace",
    "K8s.Node",
    "K8s.Pod",
    "K8s.Workload",
    "PlatformType",
    "Telemetry.Agent",
    "Telemetry.SDK",
    "Telemetry.Source",
];

/// Values the guide DOCUMENTS for one name each, which a name stating a coordinate of the
/// producer's own takes whichever name it was documented for.
const DOCUMENTED_VALUES: [&str; 4] = ["AWS::EC2", "Generic", "Instrumentation", "RdsDbInstance"];

/// The platforms an entity can run ON, the values `PlatformType` states: the compute platforms
/// the guide's table publishes for that name — the container and instance platforms of AWS, its
/// serverless one, Kubernetes anywhere else, and the platform of a producer on none of them.
const PLATFORM_TYPES: [&str; 6] = [
    "AWS::EC2",
    "AWS::ECS",
    "AWS::EKS",
    "AWS::Lambda",
    "Generic",
    "K8s",
];

/// The values `name` is drawn FROM, for a published name whose coordinate the SERVICE defines
/// rather than the producer; `None` for one whose value is the producer's own text.
fn value_set(name: &str) -> Option<&'static [&'static str]> {
    (name == "PlatformType").then_some(&PLATFORM_TYPES)
}

/// A group and a stream to ingest into.
async fn ingesting_logs() -> Logs {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    logs
}

/// One two-event ingestion carrying an entity whose identity is complete and whose additional
/// attributes are `attributes`.
async fn put_with_attributes(logs: &Logs, case: &str, attributes: Value) -> Value {
    let at = now_ms() - 60 * 1_000;
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": [
                {"timestamp": at, "message": format!("{case}/first")},
                {"timestamp": at + 1, "message": format!("{case}/second")},
            ],
            "entity": {
                "keyAttributes": {"Type": "Service", "Name": "orders", "Environment": "prod"},
                "attributes": attributes,
            },
        }),
    )
    .await
}

/// The messages the group's stream holds, in the order a read reports them.
async fn stored_messages(logs: &Logs) -> Vec<String> {
    let page = logs
        .ok(
            "GetLogEvents",
            &json!({"logGroupName": GROUP, "logStreamName": STREAM, "startFromHead": true}),
        )
        .await;
    page["events"]
        .as_array()
        .unwrap_or_else(|| panic!("GetLogEvents reports an events list, got {page}"))
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// What one case asserts: the attributes the entity carries and whether they can be read.
fn rows() -> Vec<(String, Value, bool)> {
    let mut rows: Vec<(String, Value, bool)> = Vec::new();
    let named = PUBLISHED_ATTRIBUTE_NAMES.iter().copied().chain([
        // A producer's own coordinates, in the same namespaced form the guide's names take.
        "Producer.OwnAttribute",
        "K8s.Deployment",
        "Service.Mesh.Name",
    ]);
    for name in named {
        // A coordinate the service defines the values of is read as one of them and as nothing
        // else: a value of ANOTHER name's list, the same value in another case and another
        // form, and text no guide documents are all outside the set.
        if let Some(values) = value_set(name) {
            for value in values {
                rows.push((
                    format!("{name}={value:?}, a value of its own set"),
                    json!({ name: value }),
                    true,
                ));
            }
            for value in [
                "Instrumentation",
                "aws::ec2",
                "AWS.EC2",
                "ManagedMainframe",
                "a value a producer chose",
            ] {
                rows.push((
                    format!("{name}={value:?}, a value outside its set"),
                    json!({ name: value }),
                    false,
                ));
            }
            continue;
        }
        // A name that names an attribute is read whatever it states: a value the guide
        // documents for it, one it documents for another name, and text no guide documents.
        for value in DOCUMENTED_VALUES
            .iter()
            .copied()
            .chain(["i-0123456789abcdef0", "a value a producer chose", "aws::ec2"])
        {
            rows.push((
                format!("{name}={value:?}, the producer's own text"),
                json!({name: value}),
                true,
            ));
        }
    }
    // A bare word the guide does not publish names no coordinate of anything, so it is no
    // attribute of an entity, whatever text it states and however long the name is.
    for name in ["a", "OwnAttribute", "platformtype", "Producer.", ".OwnAttribute"] {
        rows.push((
            format!("{name:?}, a name that names no attribute"),
            json!({name: "AWS::EC2"}),
            false,
        ));
    }
    // How many attributes the map holds, and a published name beside free-text ones.
    rows.push((
        "no attributes at all".to_string(),
        json!({}),
        true,
    ));
    rows.push((
        "free-text coordinates beside a published platform".to_string(),
        json!({
            "PlatformType": "AWS::EKS",
            "EKS.Cluster": "orders-cluster",
            "K8s.Namespace": "orders",
            "K8s.Workload": "orders-api",
        }),
        true,
    ));
    rows.push((
        "free-text coordinates beside a platform outside the values it is drawn from".to_string(),
        json!({
            "PlatformType": "ManagedMainframe",
            "EKS.Cluster": "orders-cluster",
            "K8s.Namespace": "orders",
            "K8s.Workload": "orders-api",
        }),
        false,
    ));
    // The WHOLE map the member admits — "attributes: EntityAttributes map length 0..10" — is
    // read, the guide's own names and a producer's namespaced ones alike.
    let mut filled = serde_json::Map::new();
    for (at, name) in PUBLISHED_ATTRIBUTE_NAMES.iter().take(9).enumerate() {
        filled.insert((*name).to_string(), json!(format!("value-{at}")));
    }
    filled.insert("Producer.OwnAttribute".to_string(), json!("value-9"));
    rows.push((
        "as many attributes as the map admits".to_string(),
        Value::Object(filled.clone()),
        true,
    ));
    // One name that names no attribute, beside nine that do, is still the entity's unreadable
    // attribute.
    let mut with_unreadable = filled;
    with_unreadable.remove("Producer.OwnAttribute");
    with_unreadable.insert("OwnAttribute".to_string(), json!("value-9"));
    rows.push((
        "one name that names no attribute among the attributes the map admits".to_string(),
        Value::Object(with_unreadable),
        false,
    ));
    rows
}

/// RULE: an additional attribute is read when its NAME names an attribute — one the guide
/// publishes, or a producer's own in the same namespaced form — and, where that name states a
/// coordinate the service defines the values of, when it states one of those values; a word that
/// names no coordinate of anything and a value outside the set its name is drawn from are no
/// readable attribute of an entity, which the response reports as `InvalidAttributes` — and the
/// batch is ingested either way, with no `rejectedLogEventsInfo`.
#[tokio::test]
async fn an_additional_attribute_is_read_by_the_name_it_states() {
    for (case, attributes, readable) in rows() {
        let logs = ingesting_logs().await;
        let answer = put_with_attributes(&logs, &case, attributes).await;
        let reported = answer
            .get("rejectedEntityInfo")
            .and_then(|info| info.get("errorType"))
            .and_then(Value::as_str);
        let expected = if readable {
            None
        } else {
            Some("InvalidAttributes")
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected rejectedEntityInfo.errorType {expected:?}, got {answer}"
        );
        // "When the entity is rejected, the events may still be accepted": an entity
        // rejection never rejects the batch.
        assert_eq!(
            answer.get("rejectedLogEventsInfo"),
            None,
            "case {case:?}: expected no rejectedLogEventsInfo, got {answer}"
        );
        assert!(
            answer
                .get("nextSequenceToken")
                .and_then(Value::as_str)
                .is_some(),
            "case {case:?}: an accepted batch answers a nextSequenceToken, got {answer}"
        );
        // Every event of the batch is readable afterwards, in order.
        let stored = stored_messages(&logs).await;
        let want = vec![format!("{case}/first"), format!("{case}/second")];
        assert_eq!(
            stored, want,
            "case {case:?}: expected the batch stored in order, got {stored:?}"
        );
    }
}
