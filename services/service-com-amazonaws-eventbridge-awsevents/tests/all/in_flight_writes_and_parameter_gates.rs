// SPDX-License-Identifier: CC0-1.0

//! The gates this service puts in front of a WRITE — end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the
//! real `MultiServiceRouter`, so routing, deserialization, the modelled-constraint
//! validator, the handler and serialization are all exercised.
//!
//! Four rules, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A connection's connectivity parameters are carried by the authorization type
//!    whose credentials are exchanged for a token and by no other, in BOTH members
//!    that carry them: a write naming either beside any other type is refused, and
//!    nothing is written — read back through `DescribeConnection`, which reports the
//!    connection missing.
//! 2. EventBridge applies one removal of a connection's authorization at a time:
//!    while the removal a previous call started is still being applied, another
//!    `DeauthorizeConnection` for that connection is refused as a concurrent
//!    modification. A connection whose authorization is still being ESTABLISHED
//!    holds no such writer, and neither does one whose removal has settled.
//! 3. EventBridge applies one change of an archive at a time: an update that
//!    RE-KEYS an archive starts work on what the archive holds, and a further
//!    update while that work is in flight is refused and writes NOTHING, which the
//!    following `DescribeArchive` shows. An update that re-keys nothing starts no
//!    such work.
//! 4. A member documented as an archive's ARN has to NAME an archive: the replay
//!    listing refuses an events ARN addressing any other kind of resource, while an
//!    archive ARN is a filter — one naming an archive that is not there matches
//!    nothing rather than being refused.
//!
//! The event bus's own dead-letter configuration — the write that names no queue —
//! is `event_bus_dead_letter_clearance`.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    self, ComAmazonawsEventbridgeAwseventsState,
};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "eu-central-1";

/// `ConnectionAuthorizationType`'s values, from
/// `smithy_query(query="shape", shape="ConnectionAuthorizationType")`.
const AUTHORIZATION_TYPES: [&str; 3] = ["API_KEY", "BASIC", "OAUTH_CLIENT_CREDENTIALS"];

/// The one value of that enum whose credentials are exchanged for a token at the
/// connection's own authorization endpoint.
const TOKEN_AUTHORIZATION: &str = "OAUTH_CLIENT_CREDENTIALS";

/// A VPC Lattice resource configuration ARN of the form
/// `ConnectivityResourceConfigurationArn$ResourceConfigurationArn` publishes
/// (`^arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}$`,
/// from `smithy_query(query="shape", shape="ConnectivityResourceConfigurationArn")`).
const RESOURCE_CONFIGURATION_ARN: &str =
    "arn:aws:vpc-lattice:eu-central-1:123456789012:resourceconfiguration/rcfg-0a1b2c3d4e5f6a7b8";

/// A second configuration ARN of the same published form, so no row passes on the
/// strength of one value.
const OTHER_RESOURCE_CONFIGURATION_ARN: &str =
    "arn:aws:vpc-lattice:eu-central-1:123456789012:resourceconfiguration/rcfg-9f8e7d6c5b4a39281";

/// The sentence this API states for connectivity parameters sent beside an
/// authorization type that cannot carry them, spelled out here rather than
/// imported, so a wrong wording in the implementation cannot make a row pass.
const CONNECTIVITY_PARAMETERS_REFUSAL: &str =
    "Parameter ConnectivityParameters is not valid. Reason: Parameter 'ConnectivityParameters' \
     is only supported with 'OAUTH_CLIENT_CREDENTIALS' AuthorizationType.";

/// The emulator: one router carrying only this service over one shared engine, plus
/// that engine, so a test can read the record the handlers wrote and bring a change
/// the clock owes forward instead of waiting for it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// One `awsJson1_1` call to EventBridge over the router.
async fn events(emulator: &Emulator, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/events/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`), without its namespace; the empty string on a
/// success.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The `message` member of a failure body.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or_default()
}

/// The authorization parameters that carry `authorization_type`'s credentials.
fn auth_parameters(authorization_type: &str) -> Value {
    match authorization_type {
        "API_KEY" => json!({
            "ApiKeyAuthParameters": { "ApiKeyName": "x-api-key", "ApiKeyValue": "the-key" },
        }),
        "BASIC" => json!({
            "BasicAuthParameters": { "Username": "the-user", "Password": "the-password" },
        }),
        _ => json!({
            "OAuthParameters": {
                "ClientParameters": { "ClientID": "the-client", "ClientSecret": "the-secret" },
                "AuthorizationEndpoint": "https://authorization.example.com/oauth/token",
                "HttpMethod": "POST",
            },
        }),
    }
}

/// The connectivity parameters as a request carries them.
fn connectivity_parameters(configuration_arn: &str) -> Value {
    json!({ "ResourceParameters": { "ResourceConfigurationArn": configuration_arn } })
}

/// Where a request may carry a connection's connectivity parameters: the member of
/// the request itself, and the member of its authorization parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carrier {
    /// `CreateConnection$InvocationConnectivityParameters`.
    TheRequestsOwnMember,
    /// `CreateConnectionAuthRequestParameters$ConnectivityParameters`.
    TheAuthorizationParameters,
}

impl Carrier {
    /// Both of them, which is everywhere the rule holds.
    fn both() -> [Carrier; 2] {
        [
            Carrier::TheRequestsOwnMember,
            Carrier::TheAuthorizationParameters,
        ]
    }

    /// `request` with the connectivity parameters put where this carrier holds them.
    fn carried_in(self, request: &mut Value, authorization_type: &str, configuration_arn: &str) {
        match self {
            Carrier::TheRequestsOwnMember => {
                request["InvocationConnectivityParameters"] =
                    connectivity_parameters(configuration_arn);
            }
            Carrier::TheAuthorizationParameters => {
                let mut parameters = request["AuthParameters"].clone();
                if parameters.is_null() {
                    parameters = auth_parameters(authorization_type);
                }
                parameters["ConnectivityParameters"] =
                    connectivity_parameters(configuration_arn);
                request["AuthParameters"] = parameters;
            }
        }
    }
}

/// RULE 1: a connection's connectivity parameters are carried by the authorization
/// type that obtains a token and by no other, on BOTH writers of a connection and in
/// BOTH members that carry them.
///
/// The rows differ along the authorization type (every value of the modelled enum),
/// along the member the parameters are carried in, along the configuration ARN (two
/// values of the published form), and along the writer: a create that names the type
/// itself, and an update of a connection that already holds it, which names the type
/// for the first time, and one that changes the type and the parameters together.
#[tokio::test]
async fn connectivity_parameters_are_only_taken_with_the_token_authorization_type() {
    for carrier in Carrier::both() {
        for (index, authorization_type) in AUTHORIZATION_TYPES.into_iter().enumerate() {
            let takes_them = authorization_type == TOKEN_AUTHORIZATION;
            let configuration_arn = if index % 2 == 0 {
                RESOURCE_CONFIGURATION_ARN
            } else {
                OTHER_RESOURCE_CONFIGURATION_ARN
            };
            let case = format!("a create naming {authorization_type}, carried in {carrier:?}");
            let case = case.as_str();
            let emulator = emulator();
            let name = "connectivity-connection";
            let mut request = json!({
                "Name": name,
                "AuthorizationType": authorization_type,
                "AuthParameters": auth_parameters(authorization_type),
            });
            carrier.carried_in(&mut request, authorization_type, configuration_arn);
            let (status, body) = events(&emulator, "CreateConnection", &request).await;
            if takes_them {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the pairing is the one this API takes, got {status} {body}"
                );
            } else {
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (
                        400,
                        "ValidationException",
                        format!(
                            "Failed to create the connection(s). {CONNECTIVITY_PARAMETERS_REFUSAL}"
                        )
                        .as_str()
                    ),
                    "case {case:?}: expected the pairing refusal, got {status} {body}"
                );
            }

            // Nothing was written: the connection a refused create did not make is
            // reported missing by the read that resolves one.
            let (status, read) =
                events(&emulator, "DescribeConnection", &json!({ "Name": name })).await;
            if takes_them {
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeConnection answered {status} {read}"
                );
            } else {
                assert_eq!(
                    (status, error_code(&read), message(&read)),
                    (
                        400,
                        "ResourceNotFoundException",
                        format!(
                            "Failed to describe the connection(s). Connection '{name}' does not \
                             exist."
                        )
                        .as_str()
                    ),
                    "case {case:?}: a refused create leaves no connection, got {status} {read}"
                );
            }
        }
    }

    // The same pairing on the UPDATE, asked of the type the connection will HAVE:
    // (case, the type the connection holds, the type the update names, whether the
    //  update is taken)
    let rows: [(&str, &str, Option<&str>, bool); 5] = [
        (
            "an update of an api-key connection, naming no type",
            "API_KEY",
            None,
            false,
        ),
        (
            "an update of a basic connection, naming no type",
            "BASIC",
            None,
            false,
        ),
        (
            "an update of a token connection, naming no type",
            TOKEN_AUTHORIZATION,
            None,
            true,
        ),
        (
            "an update moving a connection onto the token type",
            "API_KEY",
            Some(TOKEN_AUTHORIZATION),
            true,
        ),
        (
            "an update moving a token connection off that type",
            TOKEN_AUTHORIZATION,
            Some("API_KEY"),
            false,
        ),
    ];

    for (row, held, named, taken) in rows {
        for carrier in Carrier::both() {
            let case = format!("{row}, carried in {carrier:?}");
            let case = case.as_str();
            let emulator = emulator();
            let name = "updated-connection";
            let (status, body) = events(
                &emulator,
                "CreateConnection",
                &json!({
                    "Name": name,
                    "AuthorizationType": held,
                    "AuthParameters": auth_parameters(held),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateConnection answered {status} {body}"
            );

            let mut request = json!({ "Name": name });
            if let Some(named) = named {
                request["AuthorizationType"] = json!(named);
                request["AuthParameters"] = auth_parameters(named);
            }
            let effective = named.unwrap_or(held);
            carrier.carried_in(&mut request, effective, RESOURCE_CONFIGURATION_ARN);
            // An update has to carry something this service writes, and the
            // authorization parameters are written beside the type they belong to
            // ("you must include only authorization parameters for the
            // AuthorizationType you specify"), so a row carrying the parameters
            // names that type — the one the connection ends up with either way,
            // which is what the pairing is asked of.
            if carrier == Carrier::TheAuthorizationParameters {
                request["AuthorizationType"] = json!(effective);
            }
            let (status, body) = events(&emulator, "UpdateConnection", &request).await;
            if taken {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the pairing is the one this API takes, got {status} {body}"
                );
            } else {
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (
                        400,
                        "ValidationException",
                        format!(
                            "Failed to update the connection(s). {CONNECTIVITY_PARAMETERS_REFUSAL}"
                        )
                        .as_str()
                    ),
                    "case {case:?}: expected the pairing refusal, got {status} {body}"
                );
            }
        }
    }
}

/// Bring the transition the clock owes the connection `name` forward to this
/// instant, so the state it is heading for is reached on the next call without
/// waiting out the span. The emulator stores a DUE INSTANT rather than sleeping,
/// which is exactly what makes this possible.
fn make_the_owed_transition_due(emulator: &Emulator, case: &str, name: &str) {
    let state = emulator
        .engine
        .state::<ComAmazonawsEventbridgeAwseventsState>();
    let mut store = state.lock();
    let record = store
        .connection_mut(name)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the connection {name:?}"));
    let pending = record
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the connection {name:?} is owed a transition"));
    pending.due = SystemTime::now();
}

/// RULE 2: one removal of a connection's authorization at a time.
///
/// The rows differ along the authorization type the connection holds and along the
/// removal already in flight (the deauthorization itself, and the removal of the
/// whole connection a delete started), and each row also asserts the two cases that
/// are NOT a concurrent modification: a connection straight after its create, and
/// the same connection once the removal in flight has settled.
#[tokio::test]
async fn a_second_deauthorization_over_one_in_flight_is_refused() {
    // (case, the authorization type, the operation that starts the removal)
    let rows: [(&str, &str, &str); 4] = [
        (
            "a deauthorization over a deauthorization, api key",
            "API_KEY",
            "DeauthorizeConnection",
        ),
        (
            "a deauthorization over a deauthorization, basic credentials",
            "BASIC",
            "DeauthorizeConnection",
        ),
        (
            "a deauthorization over a removal, api key",
            "API_KEY",
            "DeleteConnection",
        ),
        (
            "a deauthorization over a removal, basic credentials",
            "BASIC",
            "DeleteConnection",
        ),
    ];

    for (case, authorization_type, starts_it) in rows {
        let emulator = emulator();
        let name = "held-connection";
        let (status, body) = events(
            &emulator,
            "CreateConnection",
            &json!({
                "Name": name,
                "AuthorizationType": authorization_type,
                "AuthParameters": auth_parameters(authorization_type),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateConnection answered {status} {body}"
        );

        // A connection EventBridge has finished establishing holds no writer, so
        // the first removal is taken with no wait at all after the create.
        let (status, started) = events(&emulator, starts_it, &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {starts_it} answered {status} {started}"
        );

        let (status, refused) =
            events(&emulator, "DeauthorizeConnection", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ConcurrentModificationException",
                format!(
                    "Failed to deauthorize the connection(s). Connection '{name}' was modified \
                     concurrently."
                )
                .as_str()
            ),
            "case {case:?}: expected the concurrency refusal, got {status} {refused}"
        );

        // Once the removal in flight has settled, the connection has no writer
        // again: a deauthorization of one that is still there is taken, and one the
        // removal took away is reported missing.
        make_the_owed_transition_due(&emulator, case, name);
        let (status, again) =
            events(&emulator, "DeauthorizeConnection", &json!({ "Name": name })).await;
        if starts_it == "DeleteConnection" {
            assert_eq!(
                (status, error_code(&again)),
                (400, "ResourceNotFoundException"),
                "case {case:?}: the removal settled, so the connection is gone, got {status} \
                 {again}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a settled connection takes another deauthorization, got {status} \
                 {again}"
            );
        }
    }
}

/// The ARN of the bus `name` on this account and region, as `EventSourceArn` names
/// it.
fn bus_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-bus/{name}",
        engine::emulator_account_id()
    )
}

/// An ARN of this service with the resource segment the caller names.
fn events_arn(resource: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:{resource}",
        engine::emulator_account_id()
    )
}

/// An archive called `name` on a bus of its own, answering the bus's name.
async fn given_archive(emulator: &Emulator, case: &str, bus: &str, name: &str) {
    let (status, body) = events(emulator, "CreateEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateEventBus answered {status} {body}"
    );
    let (status, body) = events(
        emulator,
        "CreateArchive",
        &json!({ "ArchiveName": name, "EventSourceArn": bus_arn(bus) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateArchive answered {status} {body}"
    );
}

/// What `DescribeArchive` reports for `name`.
async fn describe_archive(emulator: &Emulator, case: &str, name: &str) -> Value {
    let (status, body) = events(
        emulator,
        "DescribeArchive",
        &json!({ "ArchiveName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeArchive answered {status} {body}"
    );
    body
}

/// Bring the end of the change in flight on the archive `name` forward to this
/// instant, so the next call sees an archive with no writer without waiting out the
/// span.
fn make_the_change_in_flight_due(emulator: &Emulator, case: &str, name: &str) {
    let state = emulator
        .engine
        .state::<ComAmazonawsEventbridgeAwseventsState>();
    let mut store = state.lock();
    let record = store
        .archive_mut(name)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the archive {name:?}"));
    assert!(
        record.change_in_flight_until.is_some(),
        "case {case:?}: the archive {name:?} has a change in flight"
    );
    record.change_in_flight_until = Some(SystemTime::now());
}

/// RULE 3: one change of an archive at a time, and a refused update writes nothing.
///
/// The rows differ along what the refused update carries (a description, a filter,
/// a retention, another key, and every member at once), so the rule is asserted
/// over the whole write rather than over the one member the report named. Each row
/// reads the archive back afterwards — a refused update leaves every member of it
/// as it was — and then retries the identical update, which the archive takes: the
/// change spans the write it collided with.
#[tokio::test]
async fn an_archive_update_over_a_change_in_flight_is_refused_and_writes_nothing() {
    // (case, the members the refused update carries)
    let rows: [(&str, Value); 5] = [
        ("a description", json!({ "Description": "the description" })),
        (
            "an event pattern",
            json!({ "EventPattern": json!({ "source": ["com.demo.orders"] }).to_string() }),
        ),
        ("a retention", json!({ "RetentionDays": 7 })),
        ("another key", json!({ "KmsKeyIdentifier": "a-third-key" })),
        (
            "every member at once",
            json!({
                "Description": "everything",
                "EventPattern": json!({ "detail-type": ["Thing Happened"] }).to_string(),
                "RetentionDays": 1,
                "KmsKeyIdentifier": "a-third-key",
            }),
        ),
    ];

    for (case, carried) in rows {
        let emulator = emulator();
        let name = "held-archive";
        given_archive(&emulator, case, "held-bus", name).await;
        let before = describe_archive(&emulator, case, name).await;

        // Re-keying an archive starts work on what the archive HOLDS, so the
        // archive has a writer when this call returns.
        let (status, rekeyed) = events(
            &emulator,
            "UpdateArchive",
            &json!({ "ArchiveName": name, "KmsKeyIdentifier": "the-archive-key" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the re-key answered {status} {rekeyed}"
        );

        let mut request = json!({ "ArchiveName": name });
        for (member, value) in carried.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let (status, refused) = events(&emulator, "UpdateArchive", &request).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ConcurrentModificationException",
                format!("Archive {name} was modified concurrently.").as_str()
            ),
            "case {case:?}: expected the concurrency refusal, got {status} {refused}"
        );

        // Nothing the refused update carried is applied: the archive reads back as
        // the re-key left it, down to carrying no description at all.
        let after = describe_archive(&emulator, case, name).await;
        assert_eq!(
            after.get("Description"),
            before.get("Description"),
            "case {case:?}: a refused update writes no description, got {after}"
        );
        assert_eq!(
            after.get("EventPattern"),
            before.get("EventPattern"),
            "case {case:?}: a refused update writes no event pattern, got {after}"
        );
        assert_eq!(
            after.get("RetentionDays"),
            before.get("RetentionDays"),
            "case {case:?}: a refused update writes no retention, got {after}"
        );
        assert_eq!(
            after["KmsKeyIdentifier"],
            json!(state::kms_key_identifier(REGION, "the-archive-key")),
            "case {case:?}: the archive keeps the key the re-key wrote, got {after}"
        );

        // The work is carried out while the refused caller is being answered, so
        // the SAME update is taken when that caller retries, and it lands.
        let (status, applied) = events(&emulator, "UpdateArchive", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry of the refused update is taken, got {status} {applied}"
        );
        let settled = describe_archive(&emulator, case, name).await;
        for (member, value) in carried.as_object().cloned().unwrap_or_default() {
            if member == "KmsKeyIdentifier" {
                continue;
            }
            assert_eq!(
                settled[&member],
                value,
                "case {case:?}: expected {member} to land, got {settled}"
            );
        }
    }
}

/// The other half of RULE 3: an update that re-keys NOTHING starts no work on what
/// the archive holds, so the next update is taken straight away — and a change that
/// nothing collided with is over once the clock has made it due.
///
/// The rows differ along what the first update carries: members that are settings
/// of the archive alone, and a `KmsKeyIdentifier` restating the key the archive
/// already names.
#[tokio::test]
async fn an_update_that_rekeys_nothing_leaves_the_archive_writable() {
    let rows: [(&str, Value); 4] = [
        ("a description", json!({ "Description": "as described" })),
        (
            "an event pattern",
            json!({ "EventPattern": json!({ "source": ["com.demo.orders"] }).to_string() }),
        ),
        ("a retention", json!({ "RetentionDays": 30 })),
        (
            "the key the archive already names, restated",
            json!({ "KmsKeyIdentifier": "the-archive-key" }),
        ),
    ];

    for (case, first) in rows {
        let emulator = emulator();
        let name = "writable-archive";
        given_archive(&emulator, case, "writable-bus", name).await;
        // Every row starts from an archive that already names the key, so the
        // restating row really restates one.
        let (status, keyed) = events(
            &emulator,
            "UpdateArchive",
            &json!({ "ArchiveName": name, "KmsKeyIdentifier": "the-archive-key" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first re-key answered {status} {keyed}"
        );
        make_the_change_in_flight_due(&emulator, case, name);

        let mut request = json!({ "ArchiveName": name });
        for (member, value) in first.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let (status, body) = events(&emulator, "UpdateArchive", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first update answered {status} {body}"
        );

        let (status, second) = events(
            &emulator,
            "UpdateArchive",
            &json!({ "ArchiveName": name, "Description": "and again" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an archive with no writer takes the next update, got {status} {second}"
        );
        let described = describe_archive(&emulator, case, name).await;
        assert_eq!(
            described["Description"],
            json!("and again"),
            "case {case:?}: the second update lands, got {described}"
        );
    }
}

/// RULE 4: the replay listing's `EventSourceArn` has to name an archive.
///
/// The rows differ along the kind of resource the ARN addresses — every other kind
/// of this service's resources whose ARN carries the separator the member's
/// modelled pattern requires — along whether the name after the `archive/` segment
/// is one an archive can CARRY (`ArchiveName` is `@length 1..48` with
/// `@pattern ^[\.\-_A-Za-z0-9]+$`, from
/// `smithy_query(query="shape", shape="ArchiveName")`, tested at that bound and one
/// past it — a name past it is a name no archive of any account carries, so such an
/// ARN addresses no archive at all), and along whether the archive
/// it names exists, which is a FILTER question and not a refusal.
#[tokio::test]
async fn the_replay_listing_refuses_an_event_source_that_names_no_archive() {
    let emulator = emulator();
    let case = "a listing filtered by an event source";
    given_archive(&emulator, case, "replayed-bus", "replayed-archive").await;

    // `ArchiveName`'s modelled maximum, written out here rather than imported, so a
    // wrong constant in the implementation cannot make a row pass.
    const ARCHIVE_NAME_MAX: usize = 48;
    let at_the_bound = events_arn(&format!("archive/{}", "a".repeat(ARCHIVE_NAME_MAX)));
    let past_the_bound = events_arn(&format!("archive/{}", "a".repeat(ARCHIVE_NAME_MAX + 1)));

    // (case, the submitted EventSourceArn, whether it names an archive)
    let rows: [(&str, String, bool); 9] = [
        ("an event bus ARN", bus_arn("replayed-bus"), false),
        ("a rule ARN", events_arn("rule/replayed-bus/a-rule"), false),
        (
            "an api-destination ARN",
            events_arn("api-destination/a-destination/abc123"),
            false,
        ),
        (
            "a connection ARN",
            events_arn("connection/a-connection/abc123"),
            false,
        ),
        (
            "a replay ARN",
            events_arn("replay/a-replay/and-more"),
            false,
        ),
        (
            "an archive ARN whose name is past the published bound",
            past_the_bound,
            false,
        ),
        (
            "an archive ARN whose name is at the published bound",
            at_the_bound,
            true,
        ),
        (
            "an archive ARN naming an archive that is not there",
            events_arn("archive/not-an-archive-of-this-account"),
            true,
        ),
        (
            "the archive's own ARN",
            events_arn("archive/replayed-archive"),
            true,
        ),
    ];

    for (row, event_source_arn, names_an_archive) in rows {
        let (status, body) = events(
            &emulator,
            "ListReplays",
            &json!({ "EventSourceArn": event_source_arn }),
        )
        .await;
        if names_an_archive {
            assert_eq!(
                (status, body["Replays"].clone()),
                (200, json!([])),
                "case {row:?}: an archive ARN is a filter, got {status} {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "ValidationException",
                    "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN."
                ),
                "case {row:?}: expected the archive-ARN requirement, got {status} {body}"
            );
        }
    }
}
