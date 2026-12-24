// SPDX-License-Identifier: CC0-1.0

//! What the SERVICE resolves for a router input or output the request left unresolved, end to
//! end over HTTP.
//!
//! Several members of a router resource are optional on the request and still reported for
//! the stored resource, because the service resolves them when it stores it:
//!
//! * the TYPE of an endpoint-backed configuration's transit encryption or decryption
//!   (`SourceEndpointRouterOutputConfiguration$DestinationTransitEncryptionType`,
//!   `DestinationEndpointRouterInputConfiguration$SourceTransitDecryptionType`), which names
//!   the variant of the required `EndpointEncryptionConfiguration` beside it, so a request
//!   that declares a different one is refused rather than stored self-contradicting;
//! * the forward error correction state of an RTP source or destination
//!   (`RtpRouterInputConfiguration$ForwardErrorCorrection`,
//!   `RtpRouterOutputConfiguration$ForwardErrorCorrection`), a feature the service applies
//!   only where it was asked for;
//! * the three content quality analysis features of a router input
//!   (`ContentQualityAnalysisFeatureConfiguration$BlackFrames` / `$FrozenFrames` /
//!   `$SilentAudio`), each switched off at the service's own threshold where the request
//!   configured none;
//! * `RouterInput$MaximumRoutedOutputs`, the per-input ceiling on simultaneously routed
//!   outputs, which TakeRouterInput applies;
//! * `RouterInput$IpAddress`, the address an input that receives its content over the network
//!   is reachable at.
//!
//! Each is resolved ONCE, when the resource is stored, so the create response and every later
//! projection of the same resource report it. The rows span what that rule generalises over:
//! each configuration variant that carries such a member, both values of each enum, a
//! configuration that carries the member in a PAIR of sources, and a request that declares the
//! member itself (which is kept, or refused where it contradicts the configuration).
//!
//! The harness is the one `flow_lifecycle` owns (one router, one shared engine), so every case
//! drives the request path a MediaConnect client reaches: routing, restJson1 deserialization,
//! constraint validation, handler, serialization.

use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::state as mc;

use crate::flow_lifecycle::Emulator;
use crate::router_input_restart::{
    create_body, create_router_input, get_router_input, make_owed_transitions_due,
};
use crate::router_output_configuration_targets::{
    create_body as create_output_body, get_router_output,
};
use crate::router_output_take_input::take_router_input;
use crate::router_outputs::{batch_get_router_outputs, create_router_output, minted_network_interface};

/// The `sourceTransitDecryption` / `destinationTransitEncryption` of an endpoint connection
/// whose key MediaConnect determines when the endpoint connects — the `Automatic` member of
/// `EndpointEncryptionConfiguration`.
fn automatic_endpoint_encryption() -> Value {
    json!({ "automatic": {} })
}

/// The same member over a key the caller holds in Secrets Manager — the union's other member,
/// so a row can ask for the other `EndpointEncryptionType`.
fn secrets_manager_endpoint_encryption() -> Value {
    json!({
        "secretsManager": {
            "encryptionSecret": {
                "secretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:mc-key",
                "roleArn": "arn:aws:iam::000000000000:role/mediaconnect-endpoint",
            },
        },
    })
}

/// A DESTINATION ENDPOINT router input configuration carrying `decryption`, with the TYPE
/// member set to `declared` only where the row declares one.
fn destination_endpoint_input(decryption: Value, declared: Option<&str>) -> Value {
    let mut payload = json!({
        "endpointLifecycleManagement": "UNMANAGED",
        "sourceTransitDecryption": decryption,
    });
    if let Some(declared) = declared {
        payload["sourceTransitDecryptionType"] = json!(declared);
    }
    json!({ "destinationEndpoint": payload })
}

/// A SOURCE ENDPOINT router output configuration carrying `encryption` — the output-side
/// counterpart of [`destination_endpoint_input`].
fn source_endpoint_output(encryption: Value, declared: Option<&str>) -> Value {
    let mut payload = json!({
        "endpointLifecycleManagement": "UNMANAGED",
        "destinationTransitEncryption": encryption,
    });
    if let Some(declared) = declared {
        payload["destinationTransitEncryptionType"] = json!(declared);
    }
    json!({ "sourceEndpoint": payload })
}

/// A STANDARD router input configuration ingesting RTP on `port`, asking for `fec` only where
/// the row names one.
fn standard_rtp_input(interface_arn: &str, port: i64, fec: Option<&str>) -> Value {
    let mut rtp = json!({ "port": port });
    if let Some(fec) = fec {
        rtp["forwardErrorCorrection"] = json!(fec);
    }
    json!({ "standard": {
        "networkInterfaceArn": interface_arn,
        "protocolConfiguration": { "rtp": rtp },
    }})
}

/// A FAILOVER router input configuration: "a list of exactly two protocol configurations for
/// the failover input sources" — the PAIR each of whose entries carries the member the service
/// resolves.
fn failover_rtp_input(interface_arn: &str, first_port: i64, second_port: i64) -> Value {
    json!({ "failover": {
        "networkInterfaceArn": interface_arn,
        "sourcePriorityMode": "PRIMARY_SECONDARY",
        "primarySourceIndex": 0,
        "protocolConfigurations": [
            { "rtp": { "port": first_port } },
            { "rtp": { "port": second_port } },
        ],
    }})
}

/// A MERGE router input configuration — the other kind that configures a PAIR of sources.
fn merge_rtp_input(interface_arn: &str, first_port: i64, second_port: i64) -> Value {
    json!({ "merge": {
        "networkInterfaceArn": interface_arn,
        "mergeRecoveryWindowMilliseconds": 500,
        "protocolConfigurations": [
            { "rtp": { "port": first_port } },
            { "rtp": { "port": second_port } },
        ],
    }})
}

/// A STANDARD router output configuration delivering RTP to `port`.
fn standard_rtp_output(interface_arn: &str, port: i64, fec: Option<&str>) -> Value {
    let mut rtp = json!({ "destinationAddress": "198.51.100.10", "destinationPort": port });
    if let Some(fec) = fec {
        rtp["forwardErrorCorrection"] = json!(fec);
    }
    json!({ "standard": {
        "networkInterfaceArn": interface_arn,
        "protocolConfiguration": { "rtp": rtp },
    }})
}

/// One configuration, and the member the service must have resolved on it.
struct ResolvedCase {
    case: &'static str,
    /// The configuration the create carries.
    configuration: Value,
    /// Every value of the resolved member a reported configuration carries — one per place the
    /// configuration holds it, so a PAIR of sources yields two.
    resolved: fn(&Value) -> Vec<Value>,
    /// What each of those values must be.
    expected: Value,
}

fn destination_endpoint_type(configuration: &Value) -> Vec<Value> {
    vec![configuration["destinationEndpoint"]["sourceTransitDecryptionType"].clone()]
}

fn source_endpoint_type(configuration: &Value) -> Vec<Value> {
    vec![configuration["sourceEndpoint"]["destinationTransitEncryptionType"].clone()]
}

fn standard_input_fec(configuration: &Value) -> Vec<Value> {
    vec![configuration["standard"]["protocolConfiguration"]["rtp"]["forwardErrorCorrection"].clone()]
}

fn standard_output_fec(configuration: &Value) -> Vec<Value> {
    vec![configuration["standard"]["protocolConfiguration"]["rtp"]["forwardErrorCorrection"].clone()]
}

/// The forward error correction state of every entry of a listed pair of sources.
fn pair_fec(configuration: &Value, member: &str) -> Vec<Value> {
    configuration[member]["protocolConfigurations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["rtp"]["forwardErrorCorrection"].clone())
        .collect()
}

fn failover_fec(configuration: &Value) -> Vec<Value> {
    pair_fec(configuration, "failover")
}

fn merge_fec(configuration: &Value) -> Vec<Value> {
    pair_fec(configuration, "merge")
}

/// Assert every place `case`'s configuration carries the resolved member reports `expected`.
fn assert_resolved(case: &str, source: &str, configuration: &Value, row: &ResolvedCase) {
    let values = (row.resolved)(configuration);
    assert!(
        !values.is_empty(),
        "case {case:?}: {source} reports the configuration the resolved member lives in, got \
         {configuration}"
    );
    for value in values {
        assert_eq!(
            value, row.expected,
            "case {case:?}: {source} reports the member the service resolved as {:?}, got \
             {value:?} in {configuration}",
            row.expected
        );
    }
}

/// A created router INPUT reports every member the service resolved for it, and so does every
/// later read of the same record.
#[tokio::test]
async fn a_created_router_input_reports_the_members_the_service_resolved() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-resolved-in").await;

    let rows = vec![
        ResolvedCase {
            case: "a DESTINATION ENDPOINT input over an automatic key",
            configuration: destination_endpoint_input(automatic_endpoint_encryption(), None),
            resolved: destination_endpoint_type,
            expected: json!(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
        },
        ResolvedCase {
            case: "a DESTINATION ENDPOINT input over a Secrets Manager key",
            configuration: destination_endpoint_input(
                secrets_manager_endpoint_encryption(),
                None,
            ),
            resolved: destination_endpoint_type,
            expected: json!(mc::ENDPOINT_ENCRYPTION_TYPE_SECRETS_MANAGER),
        },
        ResolvedCase {
            case: "a DESTINATION ENDPOINT input that declares the type its key configures",
            configuration: destination_endpoint_input(
                automatic_endpoint_encryption(),
                Some(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
            ),
            resolved: destination_endpoint_type,
            expected: json!(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
        },
        ResolvedCase {
            case: "a STANDARD RTP input that asked for no forward error correction",
            configuration: standard_rtp_input(&interface_arn, 5000, None),
            resolved: standard_input_fec,
            expected: json!(mc::FORWARD_ERROR_CORRECTION_STATE_DISABLED),
        },
        ResolvedCase {
            case: "a STANDARD RTP input that asked for forward error correction",
            configuration: standard_rtp_input(&interface_arn, 5010, Some("ENABLED")),
            resolved: standard_input_fec,
            expected: json!("ENABLED"),
        },
        ResolvedCase {
            case: "a FAILOVER input, both of whose RTP sources asked for none",
            configuration: failover_rtp_input(&interface_arn, 5020, 5022),
            resolved: failover_fec,
            expected: json!(mc::FORWARD_ERROR_CORRECTION_STATE_DISABLED),
        },
        ResolvedCase {
            case: "a MERGE input, both of whose RTP sources asked for none",
            configuration: merge_rtp_input(&interface_arn, 5030, 5032),
            resolved: merge_fec,
            expected: json!(mc::FORWARD_ERROR_CORRECTION_STATE_DISABLED),
        },
    ];

    for row in &rows {
        let case = row.case;
        let name = format!("ri-resolved-{}", case.replace(' ', "-"));
        let (status, code, created) =
            create_router_input(&emulator, create_body(&name, row.configuration.clone())).await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: CreateRouterInput answers 201, got {status} {code:?}: {created}"
        );
        assert_resolved(case, "the create", &created["routerInput"]["configuration"], row);

        // The same record, read back: the member was resolved into the STORE, not into one
        // response.
        let arn = created["routerInput"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN: {created}"))
            .to_string();
        let (status, code, read) = get_router_input(&emulator, &arn).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: GetRouterInput answers 200, got {status} {code:?}: {read}"
        );
        assert_resolved(case, "the read", &read["routerInput"]["configuration"], row);
    }
}

/// The same rule on the router OUTPUT side, read back through GetRouterOutput and through the
/// BATCH read, so no projection of the record drops what the service resolved.
#[tokio::test]
async fn a_created_router_output_reports_the_members_the_service_resolved() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-resolved-out").await;

    let rows = vec![
        ResolvedCase {
            case: "a SOURCE ENDPOINT output over an automatic key",
            configuration: source_endpoint_output(automatic_endpoint_encryption(), None),
            resolved: source_endpoint_type,
            expected: json!(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
        },
        ResolvedCase {
            case: "a SOURCE ENDPOINT output over a Secrets Manager key",
            configuration: source_endpoint_output(secrets_manager_endpoint_encryption(), None),
            resolved: source_endpoint_type,
            expected: json!(mc::ENDPOINT_ENCRYPTION_TYPE_SECRETS_MANAGER),
        },
        ResolvedCase {
            case: "a STANDARD RTP output that asked for no forward error correction",
            configuration: standard_rtp_output(&interface_arn, 5004, None),
            resolved: standard_output_fec,
            expected: json!(mc::FORWARD_ERROR_CORRECTION_STATE_DISABLED),
        },
        ResolvedCase {
            case: "a STANDARD RTP output that asked for forward error correction",
            configuration: standard_rtp_output(&interface_arn, 5006, Some("ENABLED")),
            resolved: standard_output_fec,
            expected: json!("ENABLED"),
        },
    ];

    for row in &rows {
        let case = row.case;
        let name = format!("ro-resolved-{}", case.replace(' ', "-"));
        let (status, code, created) =
            create_router_output(&emulator, create_output_body(&name, row.configuration.clone()))
                .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: CreateRouterOutput answers 201, got {status} {code:?}: {created}"
        );
        assert_resolved(case, "the create", &created["routerOutput"]["configuration"], row);

        let arn = created["routerOutput"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN: {created}"))
            .to_string();
        let (status, code, read) = get_router_output(&emulator, &arn).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: GetRouterOutput answers 200, got {status} {code:?}: {read}"
        );
        assert_resolved(case, "the read", &read["routerOutput"]["configuration"], row);

        let (status, code, batch) = batch_get_router_outputs(&emulator, &[&arn]).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: BatchGetRouterOutput answers 200, got {status} {code:?}: {batch}"
        );
        assert_resolved(
            case,
            "the batch read",
            &batch["routerOutputs"][0]["configuration"],
            row,
        );
    }
}

/// A request whose declared transit encryption TYPE names something other than the key
/// configuration beside it is refused: the two would contradict each other in the stored
/// record.
#[tokio::test]
async fn a_declared_transit_encryption_type_that_contradicts_its_key_configuration_is_refused() {
    let emulator = Emulator::new();

    let rows: Vec<(&str, bool, Value)> = vec![
        (
            "a router input declaring SECRETS_MANAGER over an automatic key",
            true,
            destination_endpoint_input(
                automatic_endpoint_encryption(),
                Some(mc::ENDPOINT_ENCRYPTION_TYPE_SECRETS_MANAGER),
            ),
        ),
        (
            "a router input declaring AUTOMATIC over a Secrets Manager key",
            true,
            destination_endpoint_input(
                secrets_manager_endpoint_encryption(),
                Some(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
            ),
        ),
        (
            "a router output declaring SECRETS_MANAGER over an automatic key",
            false,
            source_endpoint_output(
                automatic_endpoint_encryption(),
                Some(mc::ENDPOINT_ENCRYPTION_TYPE_SECRETS_MANAGER),
            ),
        ),
        (
            "a router output declaring AUTOMATIC over a Secrets Manager key",
            false,
            source_endpoint_output(
                secrets_manager_endpoint_encryption(),
                Some(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC),
            ),
        ),
    ];

    for (case, is_input, configuration) in rows {
        let name = format!("rr-contradicting-{}", case.replace(' ', "-"));
        let (status, code, refusal) = if is_input {
            create_router_input(&emulator, create_body(&name, configuration)).await
        } else {
            create_router_output(&emulator, create_output_body(&name, configuration)).await
        };
        assert_eq!(
            (status, code.as_deref()),
            (400, Some("BadRequestException")),
            "case {case:?}: a declared type the key configuration contradicts is refused, got \
             {status} {code:?}: {refusal}"
        );
        let message = refusal["message"].as_str().unwrap_or_default().to_string();
        assert!(
            message.contains(mc::ENDPOINT_ENCRYPTION_TYPE_AUTOMATIC)
                && message.contains(mc::ENDPOINT_ENCRYPTION_TYPE_SECRETS_MANAGER),
            "case {case:?}: the refusal names the configured and the declared type, got \
             {message:?}"
        );
    }
}

/// Every content quality analysis feature a request did not configure is reported configured
/// — switched off, at the threshold the service resolves — and a feature the request DID
/// configure is reported as it asked.
#[tokio::test]
async fn the_content_quality_analysis_features_a_request_left_out_are_resolved() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-cqa").await;

    let enabled = json!({ "state": "ENABLED", "thresholdSeconds": 10 });
    let resolved = json!({
        "state": mc::CONTENT_QUALITY_ANALYSIS_STATE_DISABLED,
        "thresholdSeconds": mc::ROUTER_CQA_DEFAULT_THRESHOLD_SECONDS,
    });

    // Each row is one shape the request's `ContentQualityAnalysisConfiguration` takes, with
    // the three features the stored input must report for it.
    let rows: Vec<(&str, Option<Value>, [Value; 3])> = vec![
        (
            "no content quality analysis configuration at all",
            None,
            [resolved.clone(), resolved.clone(), resolved.clone()],
        ),
        (
            "a content level that configures no feature",
            Some(json!({ "contentLevel": {} })),
            [resolved.clone(), resolved.clone(), resolved.clone()],
        ),
        (
            "a content level that configures black frames alone",
            Some(json!({ "contentLevel": { "blackFrames": enabled } })),
            [enabled.clone(), resolved.clone(), resolved.clone()],
        ),
        (
            "a content level that configures all three features",
            Some(json!({ "contentLevel": {
                "blackFrames": enabled,
                "frozenFrames": { "state": "ENABLED", "thresholdSeconds": 60 },
                "silentAudio": { "state": "DISABLED", "thresholdSeconds": 45 },
            }})),
            [
                enabled.clone(),
                json!({ "state": "ENABLED", "thresholdSeconds": 60 }),
                json!({ "state": "DISABLED", "thresholdSeconds": 45 }),
            ],
        ),
    ];

    for (index, (case, requested, expected)) in rows.into_iter().enumerate() {
        let port = 6000 + i64::try_from(index).unwrap_or_default() * 10;
        let mut body = create_body(
            &format!("ri-cqa-{index}"),
            standard_rtp_input(&interface_arn, port, None),
        );
        if let Some(requested) = requested {
            body["contentQualityAnalysisConfiguration"] = requested;
        }
        let (status, code, created) = create_router_input(&emulator, body).await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: CreateRouterInput answers 201, got {status} {code:?}: {created}"
        );
        let arn = created["routerInput"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN: {created}"))
            .to_string();
        let (status, code, read) = get_router_input(&emulator, &arn).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: GetRouterInput answers 200, got {status} {code:?}: {read}"
        );

        for (source, reported) in [
            ("the create", &created["routerInput"]),
            ("the read", &read["routerInput"]),
        ] {
            assert_eq!(
                reported["contentQualityAnalysisType"].as_str(),
                Some(mc::ROUTER_CQA_TYPE_CONTENT_LEVEL),
                "case {case:?}: {source} reports the one analysis type the enum declares, got \
                 {reported}"
            );
            let content_level = &reported["contentQualityAnalysisConfiguration"]["contentLevel"];
            for (member, expected) in ["blackFrames", "frozenFrames", "silentAudio"]
                .into_iter()
                .zip(expected.iter())
            {
                assert_eq!(
                    &content_level[member], expected,
                    "case {case:?}: {source} reports {member} as {expected}, got {:?}",
                    content_level[member]
                );
            }
        }
    }
}

/// An input that RECEIVES its content over the network is reachable at an address of its own,
/// and one that takes its content from another AWS resource is not.
#[tokio::test]
async fn an_input_that_receives_over_the_network_reports_an_address_of_its_own() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-address").await;

    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a DESTINATION ENDPOINT input",
            destination_endpoint_input(automatic_endpoint_encryption(), None),
            true,
        ),
        (
            "a STANDARD input on a router network interface",
            standard_rtp_input(&interface_arn, 7000, None),
            true,
        ),
        (
            "a MEDIALIVE CHANNEL input",
            json!({ "mediaLiveChannel": {
                "sourceTransitDecryption": { "encryptionKeyType": "AUTOMATIC",
                    "encryptionKeyConfiguration": { "automatic": {} } },
            }}),
            false,
        ),
    ];

    for (index, (case, configuration, expects_address)) in rows.into_iter().enumerate() {
        let (status, code, created) = create_router_input(
            &emulator,
            create_body(&format!("ri-address-{index}"), configuration),
        )
        .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: CreateRouterInput answers 201, got {status} {code:?}: {created}"
        );
        let arn = created["routerInput"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN: {created}"))
            .to_string();
        let (_, _, read) = get_router_input(&emulator, &arn).await;

        for (source, reported) in [
            ("the create", &created["routerInput"]),
            ("the read", &read["routerInput"]),
        ] {
            let address = reported["ipAddress"].as_str();
            assert_eq!(
                address.is_some(),
                expects_address,
                "case {case:?}: {source} reports an IpAddress only for an input that receives \
                 over the network, got {reported}"
            );
            if let Some(address) = address {
                let octets: Vec<&str> = address.split('.').collect();
                assert!(
                    octets.len() == 4
                        && octets.iter().all(|octet| {
                            octet.parse::<u16>().is_ok_and(|value| value <= 255)
                        }),
                    "case {case:?}: {source} reports a dotted-quad IpAddress, got {address:?}"
                );
            }
        }
    }
}

/// `RouterInput$MaximumRoutedOutputs` is reported for every input, and it is the number of
/// router outputs TakeRouterInput lets one input carry at a time.
#[tokio::test]
async fn an_input_reports_and_applies_its_ceiling_on_routed_outputs() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-fanout").await;
    let ceiling = mc::MAXIMUM_ROUTED_OUTPUTS_PER_ROUTER_INPUT;

    let (status, code, created) = create_router_input(
        &emulator,
        create_body("ri-fanout", standard_rtp_input(&interface_arn, 8000, None)),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "CreateRouterInput answers 201, got {status} {code:?}: {created}"
    );
    let input_arn = created["routerInput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers an ARN: {created}"))
        .to_string();
    assert_eq!(
        created["routerInput"]["maximumRoutedOutputs"].as_i64(),
        Some(i64::from(ceiling)),
        "the create reports the ceiling on simultaneously routed outputs, got {created}"
    );

    // One output more than the ceiling, so the take that would pass it is a real one.
    let mut output_arns = Vec::new();
    for index in 0..=ceiling {
        let name = format!("ro-fanout-{index}");
        let port = 9000 + i64::from(index) * 2;
        let (status, code, output) = create_router_output(
            &emulator,
            create_output_body(&name, standard_rtp_output(&interface_arn, port, None)),
        )
        .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "CreateRouterOutput answers 201 for {name:?}, got {status} {code:?}: {output}"
        );
        output_arns.push(
            output["routerOutput"]["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("the create of {name:?} answers an ARN: {output}"))
                .to_string(),
        );
    }
    // A take is accepted only for a settled output, and a created one is still `CREATING`
    // until the span it owes has passed: the store is moved past every owed change rather than
    // waited on, so the outcome is decided by the STORE and not by how fast the host runs.
    make_owed_transitions_due(&emulator);

    for (index, output_arn) in output_arns.iter().take(ceiling as usize).enumerate() {
        let (status, code, taken) =
            take_router_input(&emulator, output_arn, Some(&input_arn)).await;
        assert_eq!(
            (status, code.as_deref()),
            (202, None),
            "the take of output {index} is inside the ceiling, got {status} {code:?}: {taken}"
        );
    }

    let (status, code, refusal) = take_router_input(
        &emulator,
        output_arns
            .last()
            .expect("the loop above created more than one output"),
        Some(&input_arn),
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (409, Some("ConflictException")),
        "a take past the ceiling is refused as a conflict with the input's current state, got \
         {status} {code:?}: {refusal}"
    );
    let message = refusal["message"].as_str().unwrap_or_default().to_string();
    assert!(
        message.contains(&ceiling.to_string()) && message.contains(&input_arn),
        "the refusal names the input and the ceiling it already holds, got {message:?}"
    );

    let (status, code, read) = get_router_input(&emulator, &input_arn).await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "GetRouterInput answers 200, got {status} {code:?}: {read}"
    );
    assert_eq!(
        (
            read["routerInput"]["routedOutputs"].as_i64(),
            read["routerInput"]["maximumRoutedOutputs"].as_i64(),
        ),
        (Some(i64::from(ceiling)), Some(i64::from(ceiling))),
        "the refused take left the input carrying exactly the ceiling it reports, got {read}"
    );
}
