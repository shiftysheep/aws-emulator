// SPDX-License-Identifier: CC0-1.0

//! The THING a suite run's primary device names, resolved against the plane that owns thing
//! records.
//!
//! The rule under test:
//!
//! > `SuiteRunConfiguration$primaryDevice` names the device a run drives, and a thing is a
//! > record of the AWS IoT control plane rather than of Device Advisor — so a start whose
//! > `primaryDevice.thingArn` names a thing that plane holds no record for is refused with the
//! > modelled `ValidationException` (HTTP 400) and the service's sentence `Thing does not
//! > exist for <thingArn>`, before any run is minted, leaving the definition's run list empty;
//! > once that plane holds the thing, the identical request starts a run.
//!
//! Only an emulator with the AWS IoT control plane mounted can pin this: which things exist is
//! that plane's to answer, so every row that needs a thing REGISTERS it through IoT's own
//! `CreateThing` on the same engine rather than writing a record this service would then read
//! back, and the row whose thing is gone deletes it through IoT's own `DeleteThing`.
//!
//! The rows differ along what the rule generalises over: whether that plane holds the thing
//! (never held, held, held and then deleted), the punctuation the thing's name carries, and how
//! the device is named (by its thing, by its certificate alone, by both).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iotdeviceadvisor_iotsenateservice as iotdeviceadvisor;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call below signs for.
const REGION: &str = "us-east-1";

/// The account every ARN a row writes by hand names: the one this emulator mints ARNs for.
const ACCOUNT: &str = "000000000000";

/// The role a suite definition names as the role Device Advisor reaches its devices under.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/DeviceAdvisorRole";

/// A certificate ARN, the other principal `primaryDevice` may name a device by
/// (`DeviceUnderTest$certificateArn`).
const CERTIFICATE_ARN: &str =
    "arn:aws:iot:us-east-1:000000000000:cert/1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b";

/// The ARN a thing of this account is named by
/// (`arn:${Partition}:iot:${Region}:${Account}:thing/${ThingName}`).
fn thing_arn(name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/{name}")
}

/// Device Advisor and the AWS IoT control plane on ONE engine: the thing a run's primary
/// device names is registered through IoT's own API and resolved by Device Advisor over the
/// in-process hop to it.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answer, reduced to what a client branches on.
struct Answer {
    status: u16,
    body: Value,
    error_code: Option<String>,
}

impl Answer {
    /// The `message` the answer carries, or the empty string where it carries none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the framework's own concern; the credential scope is what
        // routes a request in this harness.
        router.set_request_authentication(false);
        router.register_service(iotdeviceadvisor::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iot_awsiotservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One request against a `restJson1` surface of this assembly, signed in scope for
    /// `signing_name` — which is what routes it to that service.
    async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(serde_json::to_vec(&value).expect("the request body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization(signing_name))
            .body(payload)
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer {
            status,
            body,
            error_code,
        }
    }

    /// One Device Advisor call.
    async fn advisor(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        self.call("iotdeviceadvisor", method, path, body).await
    }

    /// Register one thing through AWS IoT's own `CreateThing` (`POST /things/{thingName}`),
    /// answering the ARN that plane minted for it.
    async fn given_thing(&self, name: &str) -> String {
        let created = self
            .call("iot", "POST", &format!("/things/{name}"), Some(json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "CreateThing {name} must succeed, got {} with {}",
            created.status, created.body
        );
        created.body["thingArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateThing {name} answered no thingArn: {}", created.body))
            .to_string()
    }

    /// Remove one thing through AWS IoT's own `DeleteThing` (`DELETE /things/{thingName}`).
    async fn delete_thing(&self, name: &str) {
        let deleted = self
            .call("iot", "DELETE", &format!("/things/{name}"), None)
            .await;
        assert_eq!(
            deleted.status, 200,
            "DeleteThing {name} must succeed, got {} with {}",
            deleted.status, deleted.body
        );
    }

    /// `CreateSuiteDefinition`, answering the id it minted.
    async fn given_definition(&self, name: &str) -> String {
        let created = self
            .advisor(
                "POST",
                "/suiteDefinitions",
                Some(json!({
                    "suiteDefinitionConfiguration": {
                        "suiteDefinitionName": name,
                        "rootGroup": "",
                        "devicePermissionRoleArn": ROLE_ARN,
                        "intendedForQualification": true,
                    }
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateSuiteDefinition {name} must succeed, got {} with {}",
            created.status, created.body
        );
        created.body["suiteDefinitionId"]
            .as_str()
            .unwrap_or_else(|| panic!("no suiteDefinitionId in {}", created.body))
            .to_string()
    }

    /// `StartSuiteRun` of `definition` with `primary_device` as the run's primary device.
    async fn start_run(&self, definition: &str, primary_device: Value) -> Answer {
        self.advisor(
            "POST",
            &format!("/suiteDefinitions/{definition}/suiteRuns"),
            Some(json!({
                "suiteRunConfiguration": {
                    "primaryDevice": primary_device,
                    "parallelRun": false,
                }
            })),
        )
        .await
    }

    /// The run ids `ListSuiteRuns` reports for `definition`.
    async fn listed_runs(&self, definition: &str) -> Vec<String> {
        let listed = self
            .advisor(
                "GET",
                &format!("/suiteRuns?suiteDefinitionId={definition}"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "ListSuiteRuns must answer 200, got {} with {}",
            listed.status, listed.body
        );
        listed.body["suiteRunsList"]
            .as_array()
            .map(|runs| {
                runs.iter()
                    .filter_map(|run| run["suiteRunId"].as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The `Authorization` header a call presents: a SigV4 credential scope naming the service the
/// request is routed to. Signed in scope only — authentication is off in this suite.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One row: how the run names its primary device, and whether the start is refused.
struct Row {
    case: &'static str,
    /// The `primaryDevice` the request carries.
    primary_device: Value,
    /// The ARN the refusal must state, for a row that is refused.
    refused_for: Option<String>,
}

/// RULE: a start is served only where the AWS IoT control plane holds the thing the run's
/// primary device names; a thing it holds no record for is refused with the modelled
/// `ValidationException` and the service's own sentence, and no run is minted.
#[tokio::test]
async fn a_runs_primary_device_must_name_a_thing_the_registry_holds() {
    let emulator = Emulator::new();

    // The things that plane HOLDS when the rows run: one plain name, and one carrying the
    // punctuation that plane's own name grammar admits.
    let held = emulator.given_thing("advisor-device-1").await;
    let punctuated = emulator.given_thing("fleet:eu_1-2").await;
    // One it held and no longer holds: created through that plane's own API and then removed
    // through it, so the absence is that plane's answer rather than a name nobody ever used.
    let deleted = emulator.given_thing("advisor-device-gone").await;
    emulator.delete_thing("advisor-device-gone").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a thing the registry holds",
            primary_device: json!({ "thingArn": held }),
            refused_for: None,
        },
        Row {
            case: "a thing whose name carries the punctuation the registry admits",
            primary_device: json!({ "thingArn": punctuated }),
            refused_for: None,
        },
        Row {
            case: "a held thing named beside the certificate it is reached through",
            primary_device: json!({ "thingArn": held, "certificateArn": CERTIFICATE_ARN }),
            refused_for: None,
        },
        Row {
            // Nothing to resolve: the device is named by its certificate, and the shape's own
            // requirement (one of the two ARNs) is satisfied.
            case: "a device named by its certificate alone",
            primary_device: json!({ "certificateArn": CERTIFICATE_ARN }),
            refused_for: None,
        },
        Row {
            case: "a thing the registry never held",
            primary_device: json!({ "thingArn": thing_arn("advisor-device-absent") }),
            refused_for: Some(thing_arn("advisor-device-absent")),
        },
        Row {
            case: "a thing the registry held and no longer holds",
            primary_device: json!({ "thingArn": deleted }),
            refused_for: Some(deleted.clone()),
        },
        Row {
            // `ThingName` is `^[a-zA-Z0-9:_-]+$`
            // (`smithy_query(query="operation",operation="CreateThing",
            // model_path="services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json")`),
            // so a name it admits that nobody registered is a thing that plane ANSWERS it
            // holds none of — the same answer whichever characters the name uses.
            case: "a punctuated name the registry admits and holds nothing under",
            primary_device: json!({ "thingArn": thing_arn("fleet:eu_9-9") }),
            refused_for: Some(thing_arn("fleet:eu_9-9")),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        // A run of one definition blocks the next start of the SAME definition, so each row
        // starts its run against a definition of its own.
        let definition = emulator.given_definition(&format!("primary-device-{index}")).await;
        let started = emulator.start_run(&definition, row.primary_device.clone()).await;

        if let Some(refused_for) = row.refused_for {
            assert_eq!(
                (started.status, started.error_code.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: a primary device naming no registered thing must be refused, \
                 got {} {:?} {}",
                started.status,
                started.error_code,
                started.body
            );
            assert_eq!(
                started.message(),
                format!("Thing does not exist for {refused_for}"),
                "case {case:?}: the refusal must state the ARN the device was named by, got {}",
                started.body
            );
            // The refusal is TOTAL: nothing was minted, so the definition's run list is empty.
            let listed = emulator.listed_runs(&definition).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a refused start must mint no run, got {listed:?}"
            );
            continue;
        }

        assert_eq!(
            (started.status, started.error_code.as_deref()),
            (200, None),
            "case {case:?}: expected HTTP 200 from StartSuiteRun, got {} {:?} {}",
            started.status,
            started.error_code,
            started.body
        );
        let run_id = started.body["suiteRunId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no suiteRunId in {}", started.body))
            .to_string();
        // The accepted run is a stored resource: its own reader answers for it, with the
        // configuration the start carried.
        let read = emulator
            .advisor(
                "GET",
                &format!("/suiteDefinitions/{definition}/suiteRuns/{run_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetSuiteRun, got {} {}",
            read.status, read.body
        );
        let stored = &read.body["suiteRunConfiguration"]["primaryDevice"];
        for member in ["thingArn", "certificateArn"] {
            assert_eq!(
                stored[member], row.primary_device[member],
                "case {case:?}: the stored primary device must carry the {member} the start \
                 named, got {stored}"
            );
        }
        assert_eq!(
            emulator.listed_runs(&definition).await,
            vec![run_id],
            "case {case:?}: the started run must be the definition's one run"
        );
    }
}

/// RULE, the other way round: the refusal is about the RECORD, not about the request — the
/// identical start that was refused while the registry held no such thing is served once that
/// plane holds it.
#[tokio::test]
async fn the_same_start_is_served_once_the_registry_holds_the_thing() {
    let emulator = Emulator::new();
    let definition = emulator.given_definition("registered-later").await;
    let name = "advisor-device-registered-later";
    let device = json!({ "thingArn": thing_arn(name) });

    let refused = emulator.start_run(&definition, device.clone()).await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some("ValidationException")),
        "a start naming an unregistered thing must be refused, got {} {:?} {}",
        refused.status,
        refused.error_code,
        refused.body
    );
    assert_eq!(
        refused.message(),
        format!("Thing does not exist for {}", thing_arn(name)),
        "the refusal must state the ARN the device was named by, got {}",
        refused.body
    );
    assert!(
        emulator.listed_runs(&definition).await.is_empty(),
        "the refused start must have minted no run"
    );

    // The one thing that changes is the RECORD: the request is the same bytes.
    let registered = emulator.given_thing(name).await;
    assert_eq!(
        registered,
        thing_arn(name),
        "the registry must hold the thing under the ARN the request named it by"
    );
    let started = emulator.start_run(&definition, device).await;
    assert_eq!(
        (started.status, started.error_code.as_deref()),
        (200, None),
        "the identical start must be served once the registry holds the thing, got {} {:?} {}",
        started.status,
        started.error_code,
        started.body
    );
    assert_eq!(
        emulator.listed_runs(&definition).await.len(),
        1,
        "the served start must leave exactly one run on the definition"
    );
}
