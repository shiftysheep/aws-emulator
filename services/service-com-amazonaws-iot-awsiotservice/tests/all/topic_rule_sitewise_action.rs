// SPDX-License-Identifier: CC0-1.0

//! The AWS IoT RULES ENGINE's `iotSiteWise` action, end to end over the wire through the real
//! `MultiServiceRouter`, with the IoT data plane, IoT SiteWise, IAM and the token service
//! mounted on the same engine — so the action's effect is observed where a client observes it:
//! as the points that asset property's own `GetAssetPropertyValue` and
//! `GetAssetPropertyValueHistory` serve.
//!
//! The RULE asserted here: a message published to a topic an ENABLED topic rule's `FROM`-clause
//! topic filter covers has that rule's `iotSiteWise` action performed for it — every member of
//! every `putAssetPropertyValueEntries` entry rendered over the message, then written to the
//! asset property the entry names as the action's `roleArn` — so the value, the timestamp
//! (`timeInSeconds` + `offsetInNanos`) and the quality the payload carried are what a later read
//! of that property reports. The publisher is answered 200 whatever the action came to, which is
//! why every assertion below is made on the property.
//!
//! The tables span the class rather than one recorded case:
//!
//! * the first varies the VARIANT the entry states and the point it carries — a double, an
//!   integer, a string and a boolean reading, each with its own instant, nanosecond offset and
//!   quality — and reads each one back latest-first and through the history window;
//! * the second varies the PROPERTY the entry renders per message, over one rule whose filter
//!   covers several topics, so each topic's reading lands on its own property and on no other;
//! * the third varies what the action's ROLE admits: a role scoped to a branch of the asset
//!   hierarchy ingests inside that branch and nothing outside it, with both legs published
//!   through the same rule.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoding a `{topic}` path label travels under, the `awsQuery` form encoding an IAM
// call is written with, and the reading of one XML element a role's ARN is taken out of: the
// rules-engine suites of this crate share the one copy of each, which lives beside the first of
// them.
use crate::topic_rule_kinesis_action::{encode_component, form_encode, xml_text};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The role every rule of these cases performs its action as.
const WRITER_ROLE: &str = "rule-sitewise-writer";

/// The service principal a rule action's role must trust.
const IOT_PRINCIPAL: &str = "iot.amazonaws.com";

/// The IAM action an `iotSiteWise` rule action performs, as the action's own documentation
/// states it for the role it names.
const BATCH_PUT: &str = "iotsitewise:BatchPutAssetPropertyValue";

/// The condition key a policy scopes a grant to a branch of the asset hierarchy by.
const HIERARCHY_PATH_KEY: &str = "iotsitewise:assetHierarchyPath";

/// The emulator: the IoT control plane, the IoT data plane, IoT SiteWise, IAM and the token
/// service on ONE engine — the shape `core/router/src/lib.rs` mounts them in.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iotsitewise_awsiotsitewise::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router }
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`: the scope is how
/// the router picks the claiming service. Signature verification is off in this harness, so the
/// value itself is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One HTTP answer: the status and the body, read as JSON where there is one.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

impl Emulator {
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Answer {
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("authorization", authorization(signing_name))
            .header("content-type", content_type);
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("a well-formed request"),
            )
            .await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// One IoT SiteWise call over its restJson1 wire, answered with `(status, body)`.
    async fn sitewise(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable body"))
            .unwrap_or_default();
        let answer = self
            .send(method, uri, "iotsitewise", "application/json", payload)
            .await;
        (answer.status, answer.json())
    }

    /// `CreateTopicRule`: the restJson1 `POST /rules/{ruleName}` of the IoT control plane, whose
    /// body IS the `topicRulePayload`.
    async fn create_topic_rule(&self, case: &str, rule_name: &str, payload: &Value) {
        let answer = self
            .send(
                "POST",
                &format!("/rules/{rule_name}"),
                "iot",
                "application/json",
                serde_json::to_vec(payload).expect("the payload serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateTopicRule({rule_name}) answered {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `Publish` of the IoT data plane: `POST /topics/{topic}`, the call the rules engine runs
    /// on. An accepted publish is a 200 whatever the rules did with it.
    async fn publish(&self, case: &str, topic: &str, payload: &Value) {
        let answer = self
            .send(
                "POST",
                &format!("/topics/{}?qos=1", encode_component(topic)),
                "iotdata",
                "application/octet-stream",
                serde_json::to_vec(payload).expect("the payload serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: Publish({topic}) answered {} {}",
            answer.status,
            answer.text()
        );
    }

    /// One IAM call over the `awsQuery` protocol, answered with its XML body.
    async fn iam(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let answer = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: {action} answered {} {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }

    /// The latest point of an asset property, or `Value::Null` when the property holds none.
    async fn latest(&self, case: &str, asset: &str, property: &str) -> Value {
        let (status, body) = self
            .sitewise(
                "GET",
                &format!("/properties/latest?assetId={asset}&propertyId={property}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetAssetPropertyValue answered {status} {body}"
        );
        body.get("propertyValue").cloned().unwrap_or(Value::Null)
    }

    /// Everything an asset property holds between `from` and `to`, as its history reports it.
    async fn history(
        &self,
        case: &str,
        asset: &str,
        property: &str,
        from: i64,
        to: i64,
    ) -> Vec<Value> {
        let (status, body) = self
            .sitewise(
                "GET",
                &format!(
                    "/properties/history?assetId={asset}&propertyId={property}&startDate={}\
                     &endDate={}",
                    query_date(from),
                    query_date(to)
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetAssetPropertyValueHistory answered {status} {body}"
        );
        body["assetPropertyValueHistory"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

/// A trust policy admitting one service principal, written as a client sends it.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A role trusting the IoT service principal and carrying `document` as its inline policy;
/// answered with the ARN IAM persisted.
async fn given_role(emulator: &Emulator, case: &str, name: &str, document: &str) -> String {
    let trust = trust_policy(IOT_PRINCIPAL);
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
    let arn = xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole reported no Arn: {created}"));
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "rule-action"),
                ("PolicyDocument", document),
            ],
        )
        .await;
    arn
}

/// An identity policy allowing the ingestion on one resource.
fn ingest_on(resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": BATCH_PUT, "Resource": resource }],
    })
    .to_string()
}

/// An identity policy allowing the ingestion anywhere under one branch of the asset hierarchy:
/// the branch's root and everything below it, which is how IoT SiteWise documents a grant scoped
/// that way.
fn ingest_under(root_asset_id: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": BATCH_PUT,
            "Resource": "*",
            "Condition": {
                "StringLike": {
                    HIERARCHY_PATH_KEY: [
                        format!("/{root_asset_id}"),
                        format!("/{root_asset_id}/*"),
                    ],
                },
            },
        }],
    })
    .to_string()
}

/// Create an asset model and return its id.
async fn given_model(emulator: &Emulator, case: &str, body: Value) -> String {
    let (status, parsed) = emulator.sitewise("POST", "/asset-models", Some(body)).await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateAssetModel answered {status} {parsed}"
    );
    parsed["assetModelId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateAssetModel reported no id: {parsed}"))
        .to_string()
}

/// Create an asset of `model` and return `(assetId, assetArn)`.
async fn given_asset(emulator: &Emulator, case: &str, name: &str, model: &str) -> (String, String) {
    let (status, parsed) = emulator
        .sitewise(
            "POST",
            "/assets",
            Some(json!({ "assetName": name, "assetModelId": model })),
        )
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateAsset({name}) answered {status} {parsed}"
    );
    (
        parsed["assetId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateAsset reported no id: {parsed}"))
            .to_string(),
        parsed["assetArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateAsset reported no ARN: {parsed}"))
            .to_string(),
    )
}

/// The id of the property `name` of the stored asset `asset`, read back through `DescribeAsset`.
async fn property_id(emulator: &Emulator, case: &str, asset: &str, name: &str) -> String {
    let (status, described) = emulator
        .sitewise("GET", &format!("/assets/{asset}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAsset({asset}) answered {status} {described}"
    );
    described["assetProperties"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAsset reported no properties"))
        .iter()
        .find(|property| property["name"] == name)
        .and_then(|property| property["id"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: no property {name:?} in {described}"))
        .to_string()
}

/// The topic rule payload every case stores: one `iotSiteWise` action whose single entry is
/// written entirely out of substitution templates, exactly as a fleet's rule is.
fn sitewise_rule(topic: &str, role_arn: &str, variant: Value) -> Value {
    json!({
        "sql": format!("SELECT * FROM '{topic}'"),
        "awsIotSqlVersion": "2016-03-23",
        "ruleDisabled": false,
        "actions": [{
            "iotSiteWise": {
                "roleArn": role_arn,
                "putAssetPropertyValueEntries": [{
                    "entryId": "${entry}",
                    "assetId": "${asset}",
                    "propertyId": "${prop}",
                    "propertyValues": [{
                        "value": variant,
                        "timestamp": {
                            "timeInSeconds": "${sec}",
                            "offsetInNanos": "${nanos}",
                        },
                        "quality": "${grade}",
                    }],
                }],
            },
        }],
    })
}

/// The payload a device publishes: the entry, the asset, the property, the reading, the instant
/// and the quality the rule's templates are rendered from.
fn reading(
    entry: &str,
    asset: &str,
    property: &str,
    value: Value,
    seconds: i64,
    nanos: i64,
    quality: &str,
) -> Value {
    json!({
        "entry": entry,
        "asset": asset,
        "prop": property,
        "reading": value,
        "sec": seconds,
        "nanos": nanos,
        "grade": quality,
    })
}

/// The RFC 3339 form a query-bound timestamp takes on the wire: `startDate` and `endDate` carry
/// no `@timestampFormat`, so an `@httpQuery` timestamp uses Smithy's default `date-time` format.
fn query_date(seconds: i64) -> String {
    aws_smithy_types::DateTime::from_secs(seconds)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("a formattable timestamp")
}

/// The current second of the host clock, which is what a device stamps its reading with.
fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or_default()
}

#[tokio::test]
async fn a_published_payload_lands_on_the_asset_property_the_action_names() {
    let emulator = emulator();
    let case = "the rule's action ingests the published point";
    // One measurement property per data type a reading can carry, so a row differs only in the
    // VARIANT its entry states and the value the payload supplies for it.
    let model = given_model(
        &emulator,
        case,
        json!({
            "assetModelName": "Line",
            "assetModelProperties": [
                {"name": "Temperature", "dataType": "DOUBLE", "type": {"measurement": {}}},
                {"name": "Cycles", "dataType": "INTEGER", "type": {"measurement": {}}},
                {"name": "Status", "dataType": "STRING", "type": {"measurement": {}}},
                {"name": "Running", "dataType": "BOOLEAN", "type": {"measurement": {}}},
            ],
        }),
    )
    .await;
    let (asset, asset_arn) = given_asset(&emulator, case, "Line 7", &model).await;
    let role = given_role(&emulator, case, WRITER_ROLE, &ingest_on(&asset_arn)).await;

    let at = now_seconds();
    // (case, the property, the variant the entry states, the published reading, the nanosecond
    // offset, the quality, the point the property must then report)
    let rows: &[(&str, &str, Value, Value, i64, &str, Value)] = &[
        (
            "a double reading",
            "Temperature",
            json!({"doubleValue": "${reading}"}),
            json!(100.375),
            250_000_000,
            "UNCERTAIN",
            json!({"doubleValue": 100.375}),
        ),
        (
            "an integer reading",
            "Cycles",
            json!({"integerValue": "${reading}"}),
            json!(42),
            0,
            "GOOD",
            json!({"integerValue": 42}),
        ),
        (
            "a string reading",
            "Status",
            json!({"stringValue": "${reading}"}),
            json!("warm"),
            125,
            "BAD",
            json!({"stringValue": "warm"}),
        ),
        (
            "a boolean reading",
            "Running",
            json!({"booleanValue": "${reading}"}),
            json!(true),
            999_999_999,
            "GOOD",
            json!({"booleanValue": true}),
        ),
    ];
    for (index, (case, property, variant, published, nanos, quality, expected)) in
        rows.iter().enumerate()
    {
        let property_id = property_id(&emulator, case, &asset, property).await;
        let topic = format!("sim2real/line-7/{}", property.to_lowercase());
        let rule = format!("sitewise_{index}");
        emulator
            .create_topic_rule(case, &rule, &sitewise_rule(&topic, &role, variant.clone()))
            .await;
        // Each row stamps its own second, so one row's point cannot be read as another's.
        let seconds = at - (index as i64);
        emulator
            .publish(
                case,
                &topic,
                &reading(
                    &format!("e-{index}"),
                    &asset,
                    &property_id,
                    published.clone(),
                    seconds,
                    *nanos,
                    quality,
                ),
            )
            .await;

        let latest = emulator.latest(case, &asset, &property_id).await;
        assert_eq!(
            latest,
            json!({
                "value": expected,
                "timestamp": {"timeInSeconds": seconds, "offsetInNanos": nanos},
                "quality": quality,
            }),
            "case {case:?}: expected the published point on {property}, got {latest}"
        );
        // The same point, read through the history window the issue's client reads it over.
        let history = emulator
            .history(case, &asset, &property_id, seconds - 1, seconds + 1)
            .await;
        assert_eq!(
            history,
            vec![latest.clone()],
            "case {case:?}: expected exactly the published point in the window, got {history:?}"
        );
    }
}

#[tokio::test]
async fn each_topic_routes_to_the_property_its_entry_names() {
    let emulator = emulator();
    let case = "one rule, one property per topic";
    let model = given_model(
        &emulator,
        case,
        json!({
            "assetModelName": "Line",
            "assetModelProperties": [
                {"name": "Inlet", "dataType": "DOUBLE", "type": {"measurement": {}}},
                {"name": "Outlet", "dataType": "DOUBLE", "type": {"measurement": {}}},
                {"name": "Spare", "dataType": "DOUBLE", "type": {"measurement": {}}},
            ],
        }),
    )
    .await;
    let (asset, asset_arn) = given_asset(&emulator, case, "Line 9", &model).await;
    let role = given_role(&emulator, case, WRITER_ROLE, &ingest_on(&asset_arn)).await;
    // ONE rule over a single-level wildcard, so which property a message lands on is decided by
    // the entry the message renders rather than by which rule matched.
    emulator
        .create_topic_rule(
            case,
            "sitewise_fanout",
            &sitewise_rule(
                "sim2real/+/reading",
                &role,
                json!({"doubleValue": "${reading}"}),
            ),
        )
        .await;

    let at = now_seconds();
    // (case, the topic published to, the property its entry names, the reading it carries)
    let rows: &[(&str, &str, &str, f64)] = &[
        ("the inlet topic", "sim2real/inlet/reading", "Inlet", 12.5),
        ("the outlet topic", "sim2real/outlet/reading", "Outlet", 71.25),
    ];
    let mut landed: Vec<(String, Value)> = Vec::new();
    for (index, (case, topic, property, published)) in rows.iter().enumerate() {
        let property_id = property_id(&emulator, case, &asset, property).await;
        let seconds = at - (index as i64);
        emulator
            .publish(
                case,
                topic,
                &reading(
                    &format!("e-{index}"),
                    &asset,
                    &property_id,
                    json!(published),
                    seconds,
                    0,
                    "GOOD",
                ),
            )
            .await;
        let latest = emulator.latest(case, &asset, &property_id).await;
        assert_eq!(
            latest["value"],
            json!({"doubleValue": published}),
            "case {case:?}: expected {published} on {property}, got {latest}"
        );
        landed.push((property_id, latest));
    }
    // Neither topic's reading reached the other's property, and the property no topic named
    // holds nothing at all.
    for (index, (property_id, expected)) in landed.iter().enumerate() {
        let latest = emulator.latest("after both publishes", &asset, property_id).await;
        assert_eq!(
            &latest, expected,
            "case \"property {index} after both publishes\": expected {expected}, got {latest}"
        );
    }
    let spare = property_id(&emulator, case, &asset, "Spare").await;
    assert_eq!(
        emulator.latest(case, &asset, &spare).await,
        Value::Null,
        "case \"the property no topic named\": expected no point at all"
    );
}

#[tokio::test]
async fn a_role_scoped_to_an_asset_hierarchy_path_drops_writes_outside_it() {
    let emulator = emulator();
    let case = "a role scoped to one branch of the hierarchy";
    let sensor_model = given_model(
        &emulator,
        case,
        json!({
            "assetModelName": "Sensor",
            "assetModelProperties": [
                {"name": "Temperature", "dataType": "DOUBLE", "type": {"measurement": {}}},
            ],
        }),
    )
    .await;
    let site_model = given_model(
        &emulator,
        case,
        json!({
            "assetModelName": "Site",
            "assetModelHierarchies": [
                {"name": "sensors", "childAssetModelId": sensor_model},
            ],
        }),
    )
    .await;
    let (site, _site_arn) = given_asset(&emulator, case, "Site 1", &site_model).await;
    let (inside, _inside_arn) = given_asset(&emulator, case, "Sensor inside", &sensor_model).await;
    let (outside, _outside_arn) =
        given_asset(&emulator, case, "Sensor outside", &sensor_model).await;

    // The branch: the sensor INSIDE is associated under the site, the one outside is nobody's
    // child, so their hierarchy paths differ by exactly the grant's scope.
    let (status, described) = emulator
        .sitewise("GET", &format!("/asset-models/{site_model}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAssetModel answered {status} {described}"
    );
    let hierarchy = described["assetModelHierarchies"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the site model reports no hierarchy"))
        .to_string();
    let (status, associated) = emulator
        .sitewise(
            "POST",
            &format!("/assets/{site}/associate"),
            Some(json!({ "hierarchyId": hierarchy, "childAssetId": inside })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssociateAssets answered {status} {associated}"
    );

    let role = given_role(&emulator, case, WRITER_ROLE, &ingest_under(&site)).await;
    let topic = "sim2real/sensors/reading";
    emulator
        .create_topic_rule(
            case,
            "sitewise_scoped",
            &sitewise_rule(topic, &role, json!({"doubleValue": "${reading}"})),
        )
        .await;

    let at = now_seconds();
    // (case, the asset the entry names, whether the role's branch covers it)
    let rows: &[(&str, &str, bool)] = &[
        ("an asset inside the branch", inside.as_str(), true),
        ("an asset outside the branch", outside.as_str(), false),
    ];
    for (index, (case, asset, covered)) in rows.iter().enumerate() {
        let property_id = property_id(&emulator, case, asset, "Temperature").await;
        let seconds = at - (index as i64);
        emulator
            .publish(
                case,
                topic,
                &reading(
                    &format!("e-{index}"),
                    asset,
                    &property_id,
                    json!(3.5),
                    seconds,
                    0,
                    "GOOD",
                ),
            )
            .await;
        let latest = emulator.latest(case, asset, &property_id).await;
        if *covered {
            assert_eq!(
                latest["value"],
                json!({"doubleValue": 3.5}),
                "case {case:?}: expected the reading to land, got {latest}"
            );
        } else {
            assert_eq!(
                latest,
                Value::Null,
                "case {case:?}: expected the write to be dropped, got {latest}"
            );
        }
    }
}
