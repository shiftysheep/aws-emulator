// SPDX-License-Identifier: CC0-1.0

//! The return values an `AWS::AmazonMQ::Broker` publishes, end to end: a stack whose outputs read
//! every one of them reaches `CREATE_COMPLETE`, and each output carries what Amazon MQ reports for
//! the broker the stack created there.
//!
//! RULE: a resource type's `Fn::GetAtt` return values are exactly the ones that type publishes,
//! each computed from the owning service's own record of the provisioned resource; and a resource
//! whose owning service answers its create while still bringing the resource up is not reported
//! created until that service reports it ready.
//!
//! For this type those are the broker's `Arn`, the `ConfigurationId` and `ConfigurationRevision`
//! of the configuration in force on it, and the per-protocol endpoint lists and instance
//! `IpAddresses` of each broker instance — all but the ARN values that exist only once Amazon MQ
//! has brought the broker up, which is also why the stack may not be reported complete before it
//! does.
//!
//! The rows differ along what the rule generalises over: which ENGINE the broker runs, which
//! decides how many wires it serves and therefore which of the per-protocol lists carry an entry
//! at all — a RabbitMQ broker serves AMQP alone, an ActiveMQ broker all five.
//!
//! Everything goes over the wire each service speaks through the router this suite builds: the
//! CloudFormation calls over its awsQuery wire and the Amazon MQ read over that service's own
//! `restJson1` wire, so what is asserted is what a client that deploys the template and then calls
//! Amazon MQ observes. Nothing is decided by how fast the host runs: the stack is waited for as the
//! CONDITION it settles in, and the ONE read of the broker that is taken without waiting at all is
//! the assertion that the stack held its resource open until the broker was up.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    create_stack, settled_stack, settled_stack_status, stack_event_reasons, REGION,
};
use crate::stack_lifecycle::{form_encode, output_value};

/// The `BrokerState` Amazon MQ reports a broker in once it has finished coming up.
const BROKER_RUNNING: &str = "RUNNING";

/// Which list-valued return value of the type carries an endpoint of each scheme Amazon MQ
/// publishes a broker's wires under, as `(scheme, attribute)` pairs.
///
/// Source: the type's own "Return values" section, which publishes `AmqpEndpoints`,
/// `MqttEndpoints`, `OpenWireEndpoints`, `StompEndpoints` and `WssEndpoints` each "of each broker
/// instance as a list of strings", against the schemes Amazon MQ publishes those protocols under
/// (OpenWire over TLS as `ssl`, AMQP as `amqp+ssl` for an ActiveMQ broker and `amqps` for a
/// RabbitMQ one, and `stomp+ssl`, `mqtt+ssl` and `wss` for the rest).
const ENDPOINT_ATTRIBUTE_OF_SCHEME: &[(&str, &str)] = &[
    ("ssl", "OpenWireEndpoints"),
    ("amqp+ssl", "AmqpEndpoints"),
    ("amqps", "AmqpEndpoints"),
    ("stomp+ssl", "StompEndpoints"),
    ("mqtt+ssl", "MqttEndpoints"),
    ("wss", "WssEndpoints"),
];

/// Every per-protocol endpoint list the type publishes, which is every attribute named in
/// [`ENDPOINT_ATTRIBUTE_OF_SCHEME`].
const ENDPOINT_LIST_ATTRIBUTES: &[&str] = &[
    "AmqpEndpoints",
    "MqttEndpoints",
    "OpenWireEndpoints",
    "StompEndpoints",
    "WssEndpoints",
];

/// The attribute carrying the addresses of the network interfaces attached to the broker's
/// instances, which the type publishes as a list the same way.
const IP_ADDRESSES_ATTRIBUTE: &str = "IpAddresses";

/// The three return values of the type that are each ONE value.
const SINGLE_ATTRIBUTES: &[&str] = &["Arn", "ConfigurationId", "ConfigurationRevision"];

/// What separates the entries of a list-valued value wherever one string carries the whole list,
/// which is also what `Fn::Join` is asked to write them with here.
const LIST_SEPARATOR: &str = ",";

/// CloudFormation and Amazon MQ, which OWNS the declared type, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_mq_mq::EmulatedService::new(engine));
    router
}

/// Amazon MQ's own read of ONE broker, by the id that service minted: `GET /v1/brokers/{BrokerId}`,
/// signed for that model's own `sigv4Name`.
async fn describe_broker(router: &MultiServiceRouter, broker_id: &str) -> (u16, Value) {
    let host = format!("mq.{REGION}.amazonaws.com");
    let uri = format!("/v1/brokers/{}", form_encode(broker_id));
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/mq/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Amazon MQ request");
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

/// The entries Amazon MQ's own report of a broker gives the list-valued attribute `attribute`: the
/// matching endpoint of each broker instance, in the order that service reports the instances and
/// their endpoints.
fn reported_entries(described: &Value, attribute: &str) -> Vec<String> {
    let instances = described
        .get("brokerInstances")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entries = Vec::new();
    for instance in &instances {
        if attribute == IP_ADDRESSES_ATTRIBUTE {
            if let Some(address) = instance.get("ipAddress").and_then(Value::as_str) {
                entries.push(address.to_string());
            }
            continue;
        }
        let endpoints = instance
            .get("endpoints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for endpoint in endpoints.iter().filter_map(Value::as_str) {
            let carried = endpoint.split_once("://").is_some_and(|(scheme, _)| {
                ENDPOINT_ATTRIBUTE_OF_SCHEME
                    .iter()
                    .any(|(published, named)| *published == scheme && *named == attribute)
            });
            if carried {
                entries.push(endpoint.to_string());
            }
        }
    }
    entries
}

/// The single value Amazon MQ reports for the return value `attribute`.
fn reported_single(described: &Value, attribute: &str) -> String {
    let reported = match attribute {
        "Arn" => described.get("brokerArn").and_then(Value::as_str).map(ToString::to_string),
        "ConfigurationId" => described
            .pointer("/configurations/current/id")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        _ => described
            .pointer("/configurations/current/revision")
            .map(ToString::to_string),
    };
    reported.unwrap_or_default()
}

/// The template of a broker of `engine`, whose outputs read every return value the type publishes:
/// the ARN and the configuration in force as the single values they are, each per-protocol
/// endpoint list and the instance addresses joined into one, and the first AMQP endpoint selected
/// out of its list — "for attributes that return a list, use `Fn::Select`".
fn template_of(engine: &str, version: &str, host: &str, name: &str) -> String {
    let mut outputs = serde_json::Map::new();
    outputs.insert("BrokerId".to_string(), json!({ "Value": { "Ref": "Broker" } }));
    for attribute in SINGLE_ATTRIBUTES {
        outputs.insert(
            (*attribute).to_string(),
            json!({ "Value": { "Fn::GetAtt": ["Broker", attribute] } }),
        );
    }
    for attribute in ENDPOINT_LIST_ATTRIBUTES
        .iter()
        .copied()
        .chain([IP_ADDRESSES_ATTRIBUTE])
    {
        outputs.insert(
            attribute.to_string(),
            json!({
                "Value": { "Fn::Join": [LIST_SEPARATOR, { "Fn::GetAtt": ["Broker", attribute] }] },
            }),
        );
    }
    outputs.insert(
        "FirstAmqpEndpoint".to_string(),
        json!({
            "Value": { "Fn::Select": ["0", { "Fn::GetAtt": ["Broker", "AmqpEndpoints"] }] },
        }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Broker": {
                "Type": "AWS::AmazonMQ::Broker",
                "Properties": {
                    "BrokerName": name,
                    "EngineType": engine,
                    "EngineVersion": version,
                    "HostInstanceType": host,
                    "DeploymentMode": "SINGLE_INSTANCE",
                    "PubliclyAccessible": true,
                    "Users": [{ "Username": "attr-app", "Password": "attr-secret-9" }],
                },
            },
        },
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// RULE: every return value the type publishes resolves, and carries what Amazon MQ reports for the
/// broker — so a stack reading any of them completes instead of being unwound, and the broker it
/// declares is already up when it does.
#[tokio::test(flavor = "current_thread")]
async fn a_broker_publishes_every_return_value_its_type_documents() {
    let rows = [
        ("a RabbitMQ broker, which serves AMQP alone", "RABBITMQ", "3.13", "mq.m5.large", 1),
        ("an ActiveMQ broker, which serves all five wires", "ACTIVEMQ", "5.18", "mq.t3.micro", 5),
    ];

    for (index, (case, engine, version, host, wires)) in rows.into_iter().enumerate() {
        let router = emulator();
        let stack = format!("mq-attributes-{index}");
        let name = format!("mq-attributes-broker-{index}");
        let template = template_of(engine, version, host, &name);

        let (status, body) = create_stack(&router, &stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        let broker_id = output_value(&described, "BrokerId")
            .unwrap_or_else(|| panic!("case {case:?}: no BrokerId output in {described}"));

        // A completed create is a broker Amazon MQ reports UP: this read is taken ONCE, with no
        // waiting at all, because the stack holding its resource open until that service brought
        // the broker up is the very thing being checked here.
        let (status, broker) = describe_broker(&router, &broker_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon MQ to resolve {broker_id:?}, got {status} with {broker}"
        );
        assert_eq!(
            broker.get("brokerState").and_then(Value::as_str),
            Some(BROKER_RUNNING),
            "case {case:?}: a stack is not complete while the broker it declares is still coming \
             up, got {broker}"
        );

        // Every single-valued return value is the one Amazon MQ reports for the broker.
        for attribute in SINGLE_ATTRIBUTES {
            let wanted = reported_single(&broker, attribute);
            assert!(
                !wanted.is_empty(),
                "case {case:?}: Amazon MQ reported nothing for {attribute}, so the output cannot \
                 be judged: {broker}"
            );
            let published = output_value(&described, attribute);
            assert_eq!(
                published.as_deref(),
                Some(wanted.as_str()),
                "case {case:?}: expected the stack to publish {attribute} {wanted:?}, got \
                 {published:?}"
            );
        }

        // ...and every list-valued one carries the entries that service reports for it, in its own
        // order — the EMPTY list for a protocol a broker of this engine does not serve.
        let mut served = 0;
        for attribute in ENDPOINT_LIST_ATTRIBUTES
            .iter()
            .copied()
            .chain([IP_ADDRESSES_ATTRIBUTE])
        {
            let entries = reported_entries(&broker, attribute);
            if attribute != IP_ADDRESSES_ATTRIBUTE && !entries.is_empty() {
                served += 1;
            }
            let wanted = entries.join(LIST_SEPARATOR);
            let published = output_value(&described, attribute);
            assert_eq!(
                published.as_deref(),
                Some(wanted.as_str()),
                "case {case:?}: expected the stack to publish {attribute} {wanted:?}, got \
                 {published:?} for the broker {broker}"
            );
        }
        assert_eq!(
            served, wires,
            "case {case:?}: expected {wires} of the type's per-protocol endpoint lists to carry an \
             entry, got {served} for the broker {broker}"
        );

        // The documented reading of ONE entry of a list-valued attribute resolves to that entry.
        let amqp = reported_entries(&broker, "AmqpEndpoints");
        assert_eq!(
            output_value(&described, "FirstAmqpEndpoint").as_deref(),
            amqp.first().map(String::as_str),
            "case {case:?}: expected Fn::Select to read the broker's first AMQP endpoint, got \
             {described}"
        );
    }
}
