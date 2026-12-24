// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the `## Errors` census each operation of this service carries in
//! its module doc — the COMPLETENESS half, which the sibling suites
//! `error_census_states_what_the_handler_answers` and
//! `census_names_the_code_each_answer_carries` leave open because both walk the entries a
//! census already HAS.
//!
//! The rule under test: a census enumerates the whole set its own preamble names — the errors
//! the model declares on the operation shape, merged with the errors this SERVICE declares for
//! every one of its operations, and widened by the `extra_errors` the generated error channel
//! is built with — so every shape of that set carries exactly ONE entry and no entry names a
//! shape outside it. A shape missing from the census is the failure mode this matters for: a
//! reader of the contract is told the operation has fewer ways to fail than its handler can
//! really answer with, which is exactly what a client writes its error handling against.
//!
//! The first test spans the whole class — every operation file of this service crossed with
//! every shape its contract covers — and derives both sides from the service itself: the set
//! from the MODEL on disk plus the attribute the file widens the channel with, the entries
//! from the census text. So an operation this service gains, a shape the model adds, or an
//! entry deleted fails here rather than leaving a contract quietly short.
//!
//! The second test drives the shape this suite was filed over — the service-common
//! `InternalServerException`, which every one of these handlers constructs and no census
//! listed — over the wire, through EVERY operation of this service, against a mounted engine
//! that exposes no store for it. That is the condition each census entry now states, so a
//! census that names it is held against what a client really gets. Every wire case drives a
//! real `POST /` awsJson1_0 request through the `MultiServiceRouter` — the harness of
//! `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use crate::error_census_states_what_the_handler_answers::{
    census_entry_for, census_shape, operation_sources,
};
use crate::gateway_lifecycle::{call, create_body, never_created_arn, Reply, REGION};
use crate::gateway_server_association::message_of;
use crate::hypervisor_property_mappings::hypervisor_arn_in;
use crate::metadata_sync_over_the_wire::role_arn;
use crate::regional_single_resource_scope::model_path;
use crate::validation_census_names_every_cause::{error_census, ops_dir, NO_ERROR_CODE};

/// The short name of a Smithy shape id: everything after the namespace separator.
fn short_name(id: &str) -> String {
    id.split('#').next_back().unwrap_or(id).to_string()
}

/// The Smithy model this crate ships, parsed — the authority on which errors a census has to
/// enumerate, read off the model rather than listed beside the table.
fn model() -> Value {
    let path = model_path();
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("the model {path:?} must be read: {error}"));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("the model {path:?} must be JSON: {error}"))
}

/// The shape map of the model.
fn shapes(model: &Value) -> &serde_json::Map<String, Value> {
    model
        .get("shapes")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("the model must hold a shape map"))
}

/// The error shapes one shape's own `errors` list names, by short name.
fn errors_of(shape: &Value) -> BTreeSet<String> {
    shape
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error.get("target").and_then(Value::as_str))
                .map(short_name)
                .collect()
        })
        .unwrap_or_default()
}

/// The errors this SERVICE declares for EVERY one of its operations — the set the merge a
/// census's preamble names brings in, read off the service shape of the model.
fn service_errors(model: &Value) -> BTreeSet<String> {
    shapes(model)
        .values()
        .find(|shape| shape.get("type").and_then(Value::as_str) == Some("service"))
        .map(errors_of)
        .unwrap_or_else(|| panic!("the model must declare this service's own shape"))
}

/// The errors the model declares on ONE operation shape.
fn operation_errors(model: &Value, operation: &str) -> BTreeSet<String> {
    let suffix = format!("#{operation}");
    shapes(model)
        .iter()
        .find(|(id, shape)| {
            id.ends_with(&suffix) && shape.get("type").and_then(Value::as_str) == Some("operation")
        })
        .map(|(_, shape)| errors_of(shape))
        .unwrap_or_else(|| panic!("case {operation:?}: the model must declare the operation shape"))
}

/// The shapes one operation's file widens its generated error channel with — the
/// `extra_errors = [...]` of its `#[operation_error]` attribute, read off the source so the
/// set a census is held against is the one that file really builds.
fn widened_errors(text: &str) -> BTreeSet<String> {
    let Some(list) = text
        .split_once("extra_errors = [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| list)
    else {
        return BTreeSet::new();
    };
    list.split(',')
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// The operation one source file implements, read off the `//! @op <Operation>` header every
/// handler of this crate opens with.
fn operation_of(text: &str, source: &str) -> String {
    text.lines()
        .find_map(|line| line.trim_end().strip_prefix("//! @op "))
        .unwrap_or_else(|| panic!("case {source:?}: the handler must name the operation it implements"))
        .trim()
        .to_string()
}

/// Every operation of this service, with the ONE file implementing it — derived from the
/// sources, so the tables below span whatever this crate really holds.
fn operations_by_source() -> BTreeMap<String, String> {
    operation_sources()
        .into_iter()
        .map(|source| {
            let text = fs::read_to_string(ops_dir().join(&source)).unwrap_or_else(|error| {
                panic!("case {source:?}: the file must be readable, got {error}")
            });
            (operation_of(&text, &source), source)
        })
        .collect()
}

/// RULE: every operation's `## Errors` census enumerates exactly the set its preamble names —
/// the model's errors for that operation, merged with the ones this SERVICE declares for every
/// operation and widened by `extra_errors` — with one entry per shape and no entry for a shape
/// outside it.
///
/// The span is the whole class on the axis the rule generalises over: every operation file of
/// this service crossed with every shape of its own contract, both sides derived from the
/// service rather than written out here.
#[test]
fn every_census_enumerates_exactly_the_shapes_its_own_preamble_names() {
    let model = model();
    let common = service_errors(&model);
    assert!(
        common.len() > 1,
        "case the model: this service declares errors for every one of its operations, so the \
         merge a census names must bring in more than one shape, got {common:?}"
    );

    let mut checked = 0usize;
    for (operation, source) in operations_by_source() {
        let text = fs::read_to_string(ops_dir().join(&source))
            .unwrap_or_else(|error| panic!("case {source:?}: the file must be readable, got {error}"));

        let mut enumerated = common.clone();
        enumerated.extend(operation_errors(&model, &operation));
        enumerated.extend(widened_errors(&text));
        let expected: BTreeMap<String, usize> =
            enumerated.iter().map(|shape| (shape.clone(), 1)).collect();

        let mut listed: BTreeMap<String, usize> = BTreeMap::new();
        for entry in error_census(&source) {
            if let Some(shape) = census_shape(&entry) {
                *listed.entry(shape.to_string()).or_default() += 1;
            }
        }

        assert_eq!(
            listed, expected,
            "case {source:?}: its ## Errors census must carry exactly one entry per shape of \
             the set it enumerates for {operation}, got the entries {listed:?} against {expected:?}"
        );
        checked += 1;
    }
    assert!(
        checked > 1,
        "case the operations directory: the census of every operation must have been read, \
         checked {checked}"
    );
}

/// The sentence this service states when the engine it is mounted on exposes no store for it,
/// written out rather than read off the handlers, so re-wording it fails here.
const STATE_UNAVAILABLE_SENTENCE: &str = "Backup gateway state is unavailable on this engine.";

/// An engine that is not the one holding this service's store: a handler asking
/// `crate::state::service_state` for its state on this engine is answered `None`, which is the
/// condition every census entry for the server error now states.
#[derive(Debug)]
struct EngineWithoutThisServicesStore;

/// The router the wire cases below dispatch through: this service mounted on an engine that
/// exposes no store for it, built exactly as `gateway_lifecycle::build_router` builds the
/// in-memory one.
fn router_without_a_store() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(backup_gateway::EmulatedService::new(Arc::new(
        EngineWithoutThisServicesStore,
    )));
    router
}

/// A hypervisor ARN of this endpoint naming no stored record.
fn hypervisor_arn() -> String {
    hypervisor_arn_in("aws", "hype-00000999")
}

/// A virtual-machine ARN of this endpoint naming no stored record — the `vm/vm-<id>` form this
/// service mints (`crate::state::MintedResource`), well inside the modelled
/// `ResourceArn` pattern's `[a-zA-Z-0-9]+`.
fn machine_arn() -> String {
    format!(
        "arn:aws:backup-gateway:{REGION}:{}:vm/vm-0000000000000999",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One request per operation of this service, every member inside its modelled constraints and
/// every ARN well-formed for this endpoint, so each one reaches its handler rather than the
/// boundary validator or the identifier gate ahead of the state lookup.
fn requests() -> Vec<(&'static str, Value)> {
    let gateway = never_created_arn();
    let hypervisor = hypervisor_arn();
    vec![
        (
            "AssociateGatewayToServer",
            json!({ "GatewayArn": gateway, "ServerArn": hypervisor }),
        ),
        (
            "CreateGateway",
            create_body("gw-no-store", "0000000000", &BTreeMap::new()),
        ),
        ("DeleteGateway", json!({ "GatewayArn": gateway })),
        ("DeleteHypervisor", json!({ "HypervisorArn": hypervisor })),
        (
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": gateway }),
        ),
        (
            "GetBandwidthRateLimitSchedule",
            json!({ "GatewayArn": gateway }),
        ),
        ("GetGateway", json!({ "GatewayArn": gateway })),
        ("GetHypervisor", json!({ "HypervisorArn": hypervisor })),
        (
            "GetHypervisorPropertyMappings",
            json!({ "HypervisorArn": hypervisor }),
        ),
        ("GetVirtualMachine", json!({ "ResourceArn": machine_arn() })),
        (
            "ImportHypervisorConfiguration",
            json!({ "Name": "hv-no-store", "Host": "198.51.100.240" }),
        ),
        ("ListGateways", json!({})),
        ("ListHypervisors", json!({})),
        ("ListTagsForResource", json!({ "ResourceArn": gateway })),
        ("ListVirtualMachines", json!({})),
        (
            "PutBandwidthRateLimitSchedule",
            json!({ "GatewayArn": gateway, "BandwidthRateLimitIntervals": [] }),
        ),
        (
            "PutHypervisorPropertyMappings",
            json!({
                "HypervisorArn": hypervisor,
                "VmwareToAwsTagMappings": [],
                "IamRoleArn": role_arn("aws", "backup-gateway-no-store"),
            }),
        ),
        (
            "PutMaintenanceStartTime",
            json!({ "GatewayArn": gateway, "HourOfDay": 1, "MinuteOfHour": 2 }),
        ),
        (
            "StartVirtualMachinesMetadataSync",
            json!({ "HypervisorArn": hypervisor }),
        ),
        (
            "TagResource",
            json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": "env", "Value": "no-store" }],
            }),
        ),
        (
            "TestHypervisorConfiguration",
            json!({ "GatewayArn": gateway, "Host": "198.51.100.241" }),
        ),
        (
            "UntagResource",
            json!({ "ResourceARN": gateway, "TagKeys": ["env"] }),
        ),
        ("UpdateGatewayInformation", json!({ "GatewayArn": gateway })),
        ("UpdateGatewaySoftwareNow", json!({ "GatewayArn": gateway })),
        ("UpdateHypervisor", json!({ "HypervisorArn": hypervisor })),
    ]
}

/// RULE, over the wire, for the shape this suite was filed over: the server error every census
/// now lists is a failure mode a client can really be answered with, and it is answered the one
/// way — HTTP 500 `InternalServerException`, carrying no `ErrorCode` member and the sentence
/// stating that the state is unavailable — by every operation of this service, which is what
/// the entry added to each census states.
///
/// The rows span the class the rule generalises over: EVERY operation of this service, the set
/// derived from its own sources rather than written out, each driven with members inside their
/// modelled constraints so the request reaches the handler.
#[tokio::test]
async fn every_operation_answers_the_server_error_its_census_now_states() {
    let by_operation = operations_by_source();
    let driven: BTreeSet<String> = requests()
        .into_iter()
        .map(|(operation, _)| operation.to_string())
        .collect();
    assert_eq!(
        driven,
        by_operation.keys().cloned().collect::<BTreeSet<String>>(),
        "case the operations directory: every operation of this service must be driven below"
    );

    let router = router_without_a_store();
    for (operation, body) in requests() {
        let reply: Reply = call(&router, operation, &body).await;
        assert_eq!(
            (reply.status, reply.code.as_deref(), reply.str_at("/ErrorCode")),
            (500, Some("InternalServerException"), None),
            "case {operation:?} on an engine holding no store: it must be answered 500 \
             InternalServerException carrying no ErrorCode, got {} {:?}",
            reply.status,
            reply.body
        );
        assert_eq!(
            message_of(&reply),
            STATE_UNAVAILABLE_SENTENCE,
            "case {operation:?}: the server error must state that this service's state is \
             unavailable, got {:?}",
            reply.body
        );

        // The other half of the rule: that answer is the one the operation's own contract
        // predicts — the entry states the status this service answers at and that the answer
        // carries no `ErrorCode` member.
        let source = by_operation
            .get(operation)
            .unwrap_or_else(|| panic!("case {operation:?}: it must be implemented in one file"));
        let entry = census_entry_for(source, "InternalServerException");
        for stated in ["HTTP 500", NO_ERROR_CODE] {
            assert!(
                entry.contains(stated),
                "case {operation:?}: its census entry for InternalServerException must state \
                 {stated:?}, got {entry:?}"
            );
        }
    }
}
