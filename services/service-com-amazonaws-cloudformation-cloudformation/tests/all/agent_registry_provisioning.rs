// SPDX-License-Identifier: CC0-1.0

//! A stack that declares an `AWS::AgentRegistry::Registry` and an
//! `AWS::AgentRegistry::RegistryRecord` deploys: the registry and the record are created in the
//! Amazon Web Services Agent Registry control plane's own store, the stack publishes the ARNs
//! that service minted, deleting the stack takes both away — and a record naming a registry that
//! service does not hold fails the resource with that service's own refusal and rolls the stack
//! back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error.** `agent_registry_resource_types.rs` is the admission
//! half of that rule, which this crate settles on its own; this suite is the PROVISIONING half,
//! so it mounts the Agent Registry control plane beside CloudFormation on a router of its OWN —
//! the shared harness leaves it out, and the router's own cross-service test binary is at the
//! link bound this project holds it to.
//!
//! The rows of the deploy table differ along what the rule generalises over: which of the two
//! types the stack declares (the registry alone, the registry with one record, the registry with
//! two records of different record types), which of the types' properties the declaration states
//! (a name alone; a description, a discovery configuration and an auto-detection configuration
//! whose boolean is quoted; the type's own `Tags` in the list spelling and in the map spelling),
//! how a record names its registry (`Ref` and `Fn::GetAtt RegistryId`), which published return
//! value an output reads (`Ref`, `Fn::GetAtt RegistryArn`, `Fn::GetAtt RegistryId`,
//! `Fn::GetAtt Status`, `Fn::GetAtt RecordArn`, `Fn::GetAtt RecordId`) and the template spelling
//! (JSON with long-form intrinsics, YAML with the short-form tags).
//!
//! Nothing here waits a fixed time: a registry's creation and a stack's transition are both
//! clock-owed, so every wait polls the condition until it holds or a generous deadline passes
//! (the harness's own waiter, and [`poll_until`] for the control plane's own reads).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{create_stack, member, settled_stack, stack_event_reasons, xml_text, REGION};
use crate::stack_lifecycle::output_value;

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the spans a registry owes, so a loaded host still reaches the condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The signing name the Agent Registry control plane publishes, which is also its ARN namespace
/// (`sigv4Name: agent-registry`, `awsService.arnNamespace: agent-registry`); its own endpoint is
/// addressed at the `endpointPrefix` below.
const AGENT_REGISTRY: &str = "agent-registry";
const AGENT_REGISTRY_CONTROL: &str = "agent-registry-control";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The two resource types under test.
pub(crate) const REGISTRY_TYPE: &str = "AWS::AgentRegistry::Registry";
pub(crate) const RECORD_TYPE: &str = "AWS::AgentRegistry::RegistryRecord";

/// The status the control plane settles a created registry at, and the one a created record
/// settles at (`RegistryStatus`, `RegistryRecordStatus`).
const REGISTRY_READY: &str = "READY";
const RECORD_DRAFT: &str = "DRAFT";

/// The ARN prefix a registry of this account and Region carries (`RegistryArn`:
/// `^arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/[a-zA-Z0-9]{12,16}$`), built
/// from the account the engine mints rather than from a literal.
fn registry_arn_prefix() -> String {
    format!(
        "arn:aws:{AGENT_REGISTRY}:{REGION}:{}:registry/",
        engine::emulator_account_id()
    )
}

/// CloudFormation and the service that OWNS both declared types, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call one Agent Registry control-plane operation over its own restJson1 wire, on the method
/// and URI its `@http` binding names, signed for the name its model declares.
pub(crate) async fn agent_registry(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(document) => bytes::Bytes::from(document.to_string()),
        None => bytes::Bytes::new(),
    };
    let host = format!("{AGENT_REGISTRY_CONTROL}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{AGENT_REGISTRY}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(payload)
        .expect("a well-formed Agent Registry control-plane request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `RegistryId` one `RegistryIdentifier` names: the segment after the ARN's own `registry/`
/// path, which is the single path segment every call on a registry is addressed by.
pub(crate) fn registry_id_of(identifier: &str) -> &str {
    let after_path = identifier
        .split_once("registry/")
        .map_or(identifier, |(_, rest)| rest);
    after_path
        .split_once('/')
        .map_or(after_path, |(registry_id, _)| registry_id)
}

/// The `RecordId` one `RegistryRecordArn` names: the segment after its `record/` path.
pub(crate) fn record_id_of(record_arn: &str) -> &str {
    record_arn
        .split_once("record/")
        .map_or(record_arn, |(_, record_id)| record_id)
}

/// `GetRegistry` for one identifier.
pub(crate) async fn get_registry(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    let uri = format!("/registries/{}", registry_id_of(identifier));
    agent_registry(router, "GET", &uri, None).await
}

/// `GetRegistryRecord` for one record ARN: the registry and the record it names are the two
/// labels that read is addressed by.
pub(crate) async fn get_record(router: &MultiServiceRouter, record_arn: &str) -> (u16, Value) {
    let uri = format!(
        "/registries/{}/records/{}",
        registry_id_of(record_arn),
        record_id_of(record_arn)
    );
    agent_registry(router, "GET", &uri, None).await
}

/// The registry ARNs `ListRegistries` reports for this account and Region.
pub(crate) async fn listed_registries(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) =
        agent_registry(router, "POST", "/registries-list", Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListRegistries, got {status} with {answered}"
    );
    answered["registries"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary["registryArn"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The record ARNs `ListRegistryRecords` reports for one registry.
pub(crate) async fn listed_records(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> Vec<String> {
    let uri = format!("/registries/{}/records-list", registry_id_of(identifier));
    let (status, answered) = agent_registry(router, "POST", &uri, Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListRegistryRecords, got {status} with {answered}"
    );
    answered["registryRecords"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary["recordArn"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Look again until `look` reports the condition holds or [`SETTLE_DEADLINE`] passes, panicking
/// with `case` and whatever the last look saw.
///
/// What is being waited for is a CONDITION the clock makes true, never an elapsed time, so
/// nothing here sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a stack, then wait for it to settle and answer the `DescribeStacks` body.
pub(crate) async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the Agent Registry types are types \
         a template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected both types to be recognised, got {body}"
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// Assert the stack rested in `CREATE_COMPLETE`, naming — for a create that did NOT — the
/// failure reasons the owning service's own refusal was reported on the resource with, which is
/// where a deployment says WHY it rolled back.
pub(crate) async fn assert_create_completed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    body: &str,
) {
    let status = xml_text(body, "StackStatus").unwrap_or_default();
    if status == "CREATE_COMPLETE" {
        return;
    }
    let reasons = stack_event_reasons(router, REGION, stack_name).await;
    panic!("case {case:?}: expected the create to complete, got {status:?} with {reasons:?}");
}

/// One record a row's stack declares.
struct DeclaredRecord {
    /// The output the stack publishes the record's ARN under.
    arn_output: &'static str,
    /// The `Name` the declaration states and the `RecordType` it carries.
    name: &'static str,
    record_type: &'static str,
}

/// One row of the deploy table.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The `Name` the registry's declaration states.
    registry_name: &'static str,
    records: Vec<DeclaredRecord>,
}

/// A `Descriptors` value per `RecordType`, as the type's own property spells it — every member
/// of that structure with its initial letter upper-cased
/// (`smithy_query(query="shape",shape="Descriptors")`).
pub(crate) fn descriptors_for(record_type: &str) -> Value {
    match record_type {
        "MCP" => json!({
            "McpServer": {
                "Data": r#"{"name":"com.example/checkout","description":"Checkout tools","version":"1.4.2"}"#,
                "DataSchemaVersion": "2025-06-18"
            }
        }),
        "AGENT" => json!({
            "A2aAgentCard": { "Data": "{\"name\":\"checkout\"}", "DataSchemaVersion": "0.2.1" }
        }),
        _ => json!({ "Custom": { "Data": "{\"anything\":true}" } }),
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The registry ALONE, with its name the one property, and every value its type
        // publishes read back through `Outputs`.
        Row {
            case: "a registry alone, with every published return value read back",
            stack_name: "agent-registry-only",
            registry_name: "catalog-alone",
            records: Vec::new(),
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Registry": {
                        "Type": REGISTRY_TYPE,
                        "Properties": { "Name": "catalog-alone" }
                    }
                },
                "Outputs": {
                    "RegistryRef": { "Value": { "Ref": "Registry" } },
                    "RegistryArn": { "Value": { "Fn::GetAtt": ["Registry", "RegistryArn"] } },
                    "RegistryId": { "Value": { "Fn::GetAtt": ["Registry", "RegistryId"] } },
                    "RegistryStatus": { "Value": { "Fn::GetAtt": ["Registry", "Status"] } }
                }
            })
            .to_string(),
        },
        // The registry with ONE record naming it by `Ref` — the ARN that service minted — and
        // carrying a description, a discovery configuration and an auto-detection configuration
        // whose boolean is QUOTED, which is how a template spells one.
        Row {
            case: "a registry configured in full, with one MCP record naming it by Ref",
            stack_name: "agent-registry-record",
            registry_name: "catalog-configured",
            records: vec![DeclaredRecord {
                arn_output: "RecordArn",
                name: "checkout-tools",
                record_type: "MCP",
            }],
            template: json!({
                "Resources": {
                    "Registry": {
                        "Type": REGISTRY_TYPE,
                        "Properties": {
                            "Name": "catalog-configured",
                            "Description": "the catalog a stack deployed",
                            "DiscoveryConfiguration": { "AuthorizerType": "AWS_IAM" },
                            "AutoDetectionConfiguration": { "Scope": "ACCOUNT", "Enabled": "true" },
                            "Tags": [{ "Key": "team", "Value": "agents" }]
                        }
                    },
                    "Record": {
                        "Type": RECORD_TYPE,
                        "Properties": {
                            "RegistryId": { "Ref": "Registry" },
                            "Name": "checkout-tools",
                            "DisplayName": "Checkout tools",
                            "RecordType": "MCP",
                            "RecordVersion": "1.4.2",
                            "Descriptors": descriptors_for("MCP"),
                            "Tags": { "team": "agents" }
                        }
                    }
                },
                "Outputs": {
                    "RegistryRef": { "Value": { "Ref": "Registry" } },
                    "RecordRef": { "Value": { "Ref": "Record" } },
                    "RecordArn": { "Value": { "Fn::GetAtt": ["Record", "RecordArn"] } },
                    "RecordId": { "Value": { "Fn::GetAtt": ["Record", "RecordId"] } },
                    "RecordStatus": { "Value": { "Fn::GetAtt": ["Record", "Status"] } }
                }
            })
            .to_string(),
        },
        // TWO records of different record types in one registry, each naming it by
        // `Fn::GetAtt RegistryId` — the bare id, the other form that service's identifier
        // member accepts — in the YAML spelling with the short-form intrinsic tags.
        Row {
            case: "two records of different types naming their registry by its id, in YAML",
            stack_name: "agent-registry-yaml",
            registry_name: "catalog-yaml",
            records: vec![
                DeclaredRecord {
                    arn_output: "FirstArn",
                    name: "support-agent",
                    record_type: "AGENT",
                },
                DeclaredRecord {
                    arn_output: "SecondArn",
                    name: "inventory-tools",
                    record_type: "MCP",
                },
            ],
            template: format!(
                "\
Resources:
  Registry:
    Type: {REGISTRY_TYPE}
    Properties:
      Name: catalog-yaml
  First:
    Type: {RECORD_TYPE}
    Properties:
      RegistryId: !GetAtt Registry.RegistryId
      Name: support-agent
      RecordType: AGENT
      Descriptors:
        A2aAgentCard:
          Data: '{{\"name\":\"checkout\"}}'
          DataSchemaVersion: 0.2.1
  Second:
    Type: {RECORD_TYPE}
    Properties:
      RegistryId: !GetAtt Registry.RegistryId
      Name: inventory-tools
      RecordType: MCP
      Descriptors:
        McpServer:
          Data: '{{\"name\":\"com.example/inventory\",\"description\":\"Inventory tools\",\"version\":\"2.0.0\"}}'
          DataSchemaVersion: 2025-06-18
Outputs:
  RegistryRef:
    Value: !Ref Registry
  FirstArn:
    Value: !GetAtt First.RecordArn
  SecondArn:
    Value: !GetAtt Second.RecordArn
"
            ),
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_publishes_what_the_agent_registry_control_plane_minted() {
    for row in rows() {
        let router = emulator();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert_create_completed(&router, case, row.stack_name, &body).await;

        // What `Ref` resolved to is the registry ARN that service minted, and it resolves
        // THERE: the control plane's own read answers the registry the template declared.
        let registry_ref = output_value(&body, "RegistryRef")
            .unwrap_or_else(|| panic!("case {case:?}: no RegistryRef output in {body}"));
        assert!(
            registry_ref.starts_with(&registry_arn_prefix()),
            "case {case:?}: expected the published value to be a registry ARN of the modelled \
             form, got {registry_ref:?}"
        );
        let (status, registry) = get_registry(&router, &registry_ref).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the Agent Registry control plane to resolve the published \
             identity {registry_ref:?}, got {status} with {registry}"
        );
        assert_eq!(
            registry["name"].as_str(),
            Some(row.registry_name),
            "case {case:?}: expected the registry the template declared, got {registry}"
        );
        assert_eq!(
            registry["status"].as_str(),
            Some(REGISTRY_READY),
            "case {case:?}: expected the stack to hold the resource open until the registry was \
             ready, got {registry}"
        );
        assert!(
            listed_registries(&router, case).await.contains(&registry_ref),
            "case {case:?}: expected ListRegistries to report the registry the stack created"
        );

        // The attributes the stack published for the registry are what that service reports.
        for (attribute, member) in [("RegistryArn", "registryArn"), ("RegistryId", "registryId")] {
            if let Some(published) = output_value(&body, attribute) {
                assert_eq!(
                    Some(published.as_str()),
                    registry[member].as_str(),
                    "case {case:?}: expected the published {attribute} to be the {member} that \
                     service reports, got {registry}"
                );
            }
        }
        if let Some(published) = output_value(&body, "RegistryStatus") {
            assert_eq!(
                published, REGISTRY_READY,
                "case {case:?}: expected the published Status to be the one the registry settled \
                 at, got {published:?}"
            );
        }

        // Every declared record resolves in the registry the declaration named it in.
        let records = listed_records(&router, case, &registry_ref).await;
        assert_eq!(
            records.len(),
            row.records.len(),
            "case {case:?}: expected the registry to hold exactly the declared records, got \
             {records:?}"
        );
        for declared in &row.records {
            let arn = output_value(&body, declared.arn_output).unwrap_or_else(|| {
                panic!("case {case:?}: no {} output in {body}", declared.arn_output)
            });
            assert!(
                arn.starts_with(&registry_ref) && arn.contains("/record/"),
                "case {case:?}: expected the record ARN to be minted under the registry's, got \
                 {arn:?}"
            );
            assert!(
                records.contains(&arn),
                "case {case:?}: expected ListRegistryRecords to report {arn:?}, got {records:?}"
            );
            let (status, record) = get_record(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the control plane to resolve {arn:?}, got {status} with \
                 {record}"
            );
            assert_eq!(
                (
                    record["name"].as_str(),
                    record["recordType"].as_str(),
                    record["status"].as_str(),
                ),
                (
                    Some(declared.name),
                    Some(declared.record_type),
                    Some(RECORD_DRAFT)
                ),
                "case {case:?}: expected the record the template declared, settled at its \
                 created status, got {record}"
            );
        }
    }
}

#[tokio::test]
async fn deleting_the_stack_deletes_the_registry_and_the_records_it_created() {
    let router = emulator();
    let case = "a registry and its two records deleted with their stack";
    let stack_name = "agent-registry-deleted";
    let template = json!({
        "Resources": {
            "Registry": {
                "Type": REGISTRY_TYPE,
                "Properties": { "Name": "catalog-deleted" }
            },
            "First": {
                "Type": RECORD_TYPE,
                "Properties": {
                    "RegistryId": { "Ref": "Registry" },
                    "Name": "first-record",
                    "RecordType": "MCP",
                    "Descriptors": descriptors_for("MCP")
                }
            },
            "Second": {
                "Type": RECORD_TYPE,
                "Properties": {
                    "RegistryId": { "Ref": "Registry" },
                    "Name": "second-record",
                    "RecordType": "CUSTOM",
                    "Descriptors": descriptors_for("CUSTOM")
                }
            }
        },
        "Outputs": {
            "RegistryRef": { "Value": { "Ref": "Registry" } },
            "FirstArn": { "Value": { "Fn::GetAtt": ["First", "RecordArn"] } },
            "SecondArn": { "Value": { "Fn::GetAtt": ["Second", "RecordArn"] } }
        }
    })
    .to_string();

    let body = create_and_settle(&router, case, stack_name, &template).await;
    assert_create_completed(&router, case, stack_name, &body).await;
    let registry_ref = output_value(&body, "RegistryRef")
        .unwrap_or_else(|| panic!("case {case:?}: no RegistryRef output in {body}"));
    assert_eq!(
        listed_records(&router, case, &registry_ref).await.len(),
        2,
        "case {case:?}: expected the registry to hold the two records the stack created"
    );

    let (status, deleted) = crate::harness::call(
        &router,
        "DeleteStack",
        &[member("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    // The registry's own delete is asynchronous, so the wait is on the control plane no longer
    // holding it — the condition, never an elapsed span.
    poll_until(case, "the control plane to let the registry go", || async {
        let (status, answered) = get_registry(&router, &registry_ref).await;
        (status == 404, format!("HTTP {status} with {answered}"))
    })
    .await;
    assert!(
        !listed_registries(&router, case)
            .await
            .contains(&registry_ref),
        "case {case:?}: expected the registry to be gone from ListRegistries"
    );
    for output in ["FirstArn", "SecondArn"] {
        let arn = output_value(&body, output)
            .unwrap_or_else(|| panic!("case {case:?}: no {output} output in {body}"));
        let (status, record) = get_record(&router, &arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the record {arn:?} to be gone from the control plane, got \
             {status} with {record}"
        );
    }
}

#[tokio::test]
async fn a_record_declared_in_a_registry_created_outside_the_stack_deploys() {
    let router = emulator();
    let case = "a record whose registry was created through the control plane's own API";
    let stack_name = "agent-registry-outside-registry";
    // The registry is created through that service's own `CreateRegistry` — the stack declares
    // the record alone — and the stack is submitted at once, without waiting for anything: the
    // registry's creation is asynchronous, so this is the case a client reaches when the record
    // is deployed while the registry it names is still coming up.
    let (status, created) = agent_registry(
        &router,
        "POST",
        "/registries",
        Some(json!({ "name": "catalog-outside" })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateRegistry, got {status} with {created}"
    );
    let registry_arn = created["registryArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no registryArn in {created}"))
        .to_string();

    let template = json!({
        "Resources": {
            "Rec": {
                "Type": RECORD_TYPE,
                "Properties": {
                    "RegistryId": registry_arn,
                    "Name": "outside-record",
                    "RecordType": "MCP",
                    "Descriptors": descriptors_for("MCP")
                }
            }
        },
        "Outputs": { "RecordArn": { "Value": { "Fn::GetAtt": ["Rec", "RecordArn"] } } }
    })
    .to_string();
    let body = create_and_settle(&router, case, stack_name, &template).await;
    assert_create_completed(&router, case, stack_name, &body).await;
    let arn = output_value(&body, "RecordArn")
        .unwrap_or_else(|| panic!("case {case:?}: no RecordArn output in {body}"));
    let (status, record) = get_record(&router, &arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the control plane to resolve {arn:?}, got {status} with {record}"
    );
    assert!(
        listed_records(&router, case, &registry_arn)
            .await
            .contains(&arn),
        "case {case:?}: expected the record to be listed in the registry it was declared in"
    );
}

#[tokio::test]
async fn a_record_naming_a_registry_that_does_not_exist_rolls_the_stack_back() {
    let router = emulator();
    let case = "a record declared in a registry the control plane does not hold";
    let stack_name = "agent-registry-missing-registry";
    // A registry id of the modelled form (`^[a-zA-Z0-9]{12,16}$`) that names no registry: what
    // fails the resource is the owning service's own refusal, not a template-format error.
    let absent_registry = "zzzzzzzzzzzz";
    let template = json!({
        "Resources": {
            "Rec": {
                "Type": RECORD_TYPE,
                "Properties": {
                    "RegistryId": absent_registry,
                    "Name": "orphan-record",
                    "RecordType": "MCP",
                    "Descriptors": descriptors_for("MCP")
                }
            }
        },
        "Outputs": { "RecordRef": { "Value": { "Ref": "Rec" } } }
    })
    .to_string();

    let body = create_and_settle(&router, case, stack_name, &template).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the failed create to be rolled back rather than publish an ARN \
         the control plane never minted, got {body}"
    );
    assert!(
        output_value(&body, "RecordRef").is_none(),
        "case {case:?}: expected no output for a resource nothing created, got {body}"
    );

    let reasons = stack_event_reasons(&router, REGION, stack_name).await;
    assert!(
        reasons.iter().all(|reason| !reason.contains(UNRECOGNIZED_TYPES)),
        "case {case:?}: expected no template-format error for types AWS publishes, got {reasons:?}"
    );
    assert!(
        reasons.iter().any(|reason| {
            reason.contains(absent_registry) && reason.contains("HandlerErrorCode: NotFound")
        }),
        "case {case:?}: expected the owning service's own not-found refusal, naming the registry \
         the declaration asked for, got {reasons:?}"
    );

    // And nothing was created: the control plane holds no registry at all.
    assert!(
        listed_registries(&router, case).await.is_empty(),
        "case {case:?}: expected the control plane to hold no registry"
    );
}
