// SPDX-License-Identifier: CC0-1.0

//! The DELETE guard a CONNECTED router output carries, end to end over HTTP.
//!
//! RULE: a router output that is connected to the resource it delivers into cannot be
//! deleted. The connection is made by the pair of members its configuration carries and
//! broken by an UPDATE — "to connect the router output to the MediaLive input, provide both
//! `mediaLiveInputArn` and `mediaLivePipelineId`. To disconnect it, call the update operation
//! and omit both fields while keeping this configuration object"
//! (`smithy_query(query="shape",shape="MediaLiveInputRouterOutputConfiguration")`, and the
//! same sentence on `MediaConnectFlowRouterOutputConfiguration` for `flowArn` and
//! `flowSourceArn`) — so DeleteRouterOutput answers the modelled `BadRequestException` (400)
//! while the connection stands, saying which call breaks it, and leaves the output exactly as
//! it was. Once the disconnecting update has been applied the SAME delete is accepted.
//!
//! The rows vary what the rule generalises over: which `RouterOutputConfiguration` member the
//! output carries (all four the model declares), whether that configuration names a
//! destination at all, whether it names BOTH members of the connecting pair or only one, and
//! how many other router outputs the store holds while the delete is judged.

use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::state as mc;

use crate::flow_lifecycle::Emulator;
use crate::router_output_lifecycle::delete_router_output;
use crate::router_outputs::{
    create_router_output, minted_configuration_targets, standard_with_protocol,
    ConfigurationTargets, MEDIALIVE_INPUT_ARN,
};
// The disconnecting UPDATE is the call that breaks a connection, so the suite that pins
// UpdateRouterOutput's own rules owns the request helper.
use crate::update_router_output::update_router_output;

/// The automatic transit encryption both connecting configurations require.
fn automatic_encryption() -> Value {
    json!({
        "encryptionKeyType": "AUTOMATIC",
        "encryptionKeyConfiguration": { "automatic": {} },
    })
}

/// One router output: the configuration it is created with, the configuration that
/// DISCONNECTS it (`None` for one that is connected to nothing), and what the delete must
/// answer while it stands as created.
struct Case {
    case: &'static str,
    configuration: Value,
    disconnected: Option<Value>,
    /// The resource the refusal names, or `None` when the delete is accepted.
    connected_to: Option<&'static str>,
}

fn cases(targets: &ConfigurationTargets) -> Vec<Case> {
    vec![
        Case {
            case: "a STANDARD output egresses on an interface and is connected to nothing",
            configuration: standard_with_protocol(
                &targets.interface_arn,
                json!({ "rtp": { "destinationAddress": "203.0.113.10", "destinationPort": 5004,
                    "forwardErrorCorrection": "ENABLED" } }),
                "RTP",
            ),
            disconnected: None,
            connected_to: None,
        },
        Case {
            case: "a MEDIACONNECT FLOW output connected to a flow source",
            configuration: json!({ "mediaConnectFlow": {
                "flowArn": targets.flow_arn,
                "flowSourceArn": targets.flow_source_arn,
                "destinationTransitEncryption": automatic_encryption(),
            }}),
            disconnected: Some(json!({ "mediaConnectFlow": {
                "destinationTransitEncryption": automatic_encryption(),
            }})),
            connected_to: Some("Flow Source"),
        },
        Case {
            case: "a MEDIACONNECT FLOW output naming a flow but no flow source",
            configuration: json!({ "mediaConnectFlow": {
                "flowArn": targets.flow_arn,
                "destinationTransitEncryption": automatic_encryption(),
            }}),
            disconnected: None,
            connected_to: None,
        },
        Case {
            case: "a MEDIALIVE INPUT output connected to a pipeline of an input",
            configuration: json!({ "mediaLiveInput": {
                "mediaLiveInputArn": MEDIALIVE_INPUT_ARN,
                "mediaLivePipelineId": "PIPELINE_0",
                "destinationTransitEncryption": automatic_encryption(),
            }}),
            disconnected: Some(json!({ "mediaLiveInput": {
                "destinationTransitEncryption": automatic_encryption(),
            }})),
            connected_to: Some("MediaLive Input"),
        },
        Case {
            case: "a MEDIALIVE INPUT output naming an input but no pipeline",
            configuration: json!({ "mediaLiveInput": {
                "mediaLiveInputArn": MEDIALIVE_INPUT_ARN,
                "destinationTransitEncryption": automatic_encryption(),
            }}),
            disconnected: None,
            connected_to: None,
        },
        Case {
            case: "a SOURCE ENDPOINT output is represented by an endpoint, connected to \
                   nothing",
            configuration: json!({ "sourceEndpoint": {
                "endpointLifecycleManagement": "UNMANAGED",
                // An endpoint connection's encryption is an
                // `EndpointEncryptionConfiguration`, whose `Automatic` member is the key
                // MediaConnect determines when the endpoint connects.
                "destinationTransitEncryption": { "automatic": {} },
            }}),
            disconnected: None,
            connected_to: None,
        },
    ]
}

/// The message a connected output's delete is refused with: MediaConnect's validation
/// envelope (`mc::validation_failed_message`) around the sentence naming the connected
/// resource and the call that breaks the connection.
fn refusal_message(connected_to: &str) -> String {
    mc::validation_failed_message(&format!(
        "Cannot delete a Router Output while it is connected to a {connected_to}. First update \
         the Router Output to break the connection and then try again."
    ))
}

/// Create one router output and answer its ARN.
async fn create(emulator: &Emulator, case: &str, index: usize, configuration: &Value) -> String {
    let (status, code, created) = create_router_output(
        emulator,
        json!({
            "name": format!("ro-guard-{index}"),
            "configuration": configuration.clone(),
            "maximumBitrate": 20_000_000_i64,
            "routingScope": "REGIONAL",
            "tier": "OUTPUT_20",
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case {case:?}: CreateRouterOutput expected 201, got {status} {code:?}: {created}"
    );
    created["routerOutput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN: {created}"))
        .to_string()
}

/// The router output GetRouterOutput reports for `arn`, asserted to be readable.
async fn read(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let (status, code, body) = emulator
        .send("GET", &format!("/v1/routerOutput/{arn}"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "case {case:?}: the output must still be readable, got {status} {code:?}: {body}"
    );
    body["routerOutput"].clone()
}

/// A delete is refused while the output is connected, with the modelled error and the
/// sentence naming the connected resource; the output survives the refusal; the disconnecting
/// update then makes the SAME delete succeed. An output connected to nothing is deleted
/// straight away.
#[tokio::test]
async fn a_connected_router_output_is_not_deletable_until_it_is_disconnected() {
    let emulator = Emulator::new();
    let targets = minted_configuration_targets(&emulator, "ro-guard").await;
    let rows = cases(&targets);

    // Created up front, so each delete below is judged against a store holding every other
    // output as well and cannot be answering about a store with one record in it.
    let mut arns: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        arns.push(create(&emulator, row.case, index, &row.configuration).await);
    }
    // The creates' own transitions are made due through the store rather than waited out, so
    // the outcome is the store's and not the host's speed.
    crate::router_input_restart::make_owed_transitions_due(&emulator);

    for (row, arn) in rows.iter().zip(&arns) {
        let case = row.case;
        let before = read(&emulator, case, arn).await;
        let (status, code, answered) = delete_router_output(&emulator, arn).await;

        let Some(connected_to) = row.connected_to else {
            assert_eq!(
                (status, code.as_deref()),
                (202, None),
                "case {case:?}: an output connected to nothing is deleted, got {status} \
                 {code:?}: {answered}"
            );
            continue;
        };

        assert_eq!(
            (status, code.as_deref(), answered["message"].as_str()),
            (
                400,
                Some("BadRequestException"),
                Some(refusal_message(connected_to).as_str()),
            ),
            "case {case:?}: a connected output's delete is refused, naming the connected \
             resource and the call that breaks the connection, got {status} {code:?}: \
             {answered}"
        );

        // The refusal persisted nothing: the output is still readable, in the state it was
        // in, with the configuration it was created with.
        let after = read(&emulator, case, arn).await;
        assert_eq!(
            (after["state"].as_str(), &after["configuration"]),
            (before["state"].as_str(), &before["configuration"]),
            "case {case:?}: the refused delete left the output exactly as it was, got {after}"
        );

        // The disconnecting update is the call the refusal names, and it makes the SAME
        // delete succeed.
        let disconnected = row
            .disconnected
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: a connected row states its disconnect"));
        let (status, code, updated) =
            update_router_output(&emulator, arn, json!({ "configuration": disconnected })).await;
        assert_eq!(
            (status, code.as_deref()),
            (202, None),
            "case {case:?}: the disconnecting update expected 202, got {status} {code:?}: \
             {updated}"
        );
        crate::router_input_restart::make_owed_transitions_due(&emulator);

        let (status, code, accepted) = delete_router_output(&emulator, arn).await;
        assert_eq!(
            (
                status,
                code.as_deref(),
                accepted["state"].as_str(),
            ),
            (202, None, Some(mc::ROUTER_OUTPUT_STATE_DELETING)),
            "case {case:?}: the delete is accepted once the output is disconnected, got \
             {status} {code:?}: {accepted}"
        );
    }
}
