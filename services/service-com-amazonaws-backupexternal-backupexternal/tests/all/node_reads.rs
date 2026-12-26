// SPDX-License-Identifier: CC0-1.0

//! `GetNode` and `VerifyNodes` over the wire: the NODE surface of an appliance.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * an operation addressed by a resource's own ARN answers out of the stored record that
//!   ARN resolves to, and REFUSES (404 `ResourceNotFoundException`) an ARN this emulator
//!   holds no such resource for — never an empty success and never an unmodelled 501;
//! * a node is resolved against the node collection of the appliance the request names, so
//!   a node of another appliance, of another Region, or one nothing brought up, resolves to
//!   nothing;
//! * `GetNode` renders the same members `ListNodes` renders, out of the same two records;
//! * `VerifyNodes` verifies nodes standing in `PENDING_VERIFICATION`, which promotes each
//!   onto the appliance (`PENDING_NODE_ADDITION`, and `AVAILABLE` once the clock owes it),
//!   and refuses an empty `NodeArns` (400 `ValidationException`), an appliance on its way
//!   out and a node in a status it cannot verify (409 `ConflictException`), leaving the
//!   appliance and every node it holds exactly as they stood.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::{
    APPLIANCE_ENVIRONMENT_TYPE_VALUES, NODE_MANAGEMENT_STATUS_VALUES,
};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "eu-central-1";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every case decides its own time: with the clock stopped, no transition falls due
        // until a case advances it, so a status asserted here cannot depend on how fast the
        // host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    /// Move this emulator's clock on past a transition's span, which is how a case crosses
    /// one without waiting for it.
    fn settle(&self) {
        ::service_common::clock::advance(
            &*self.engine,
            state::TRANSITION_SPAN + Duration::from_secs(1),
        )
        .expect("the in-memory engine holds a clock");
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance of `environment_type` that must be accepted, answering its
    /// `ApplianceArn`.
    async fn create_appliance(&self, case: &str, environment_type: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": format!("nodes-{case}"),
                    "EnvironmentType": environment_type,
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(case, 201);
        answer.text(case, "ApplianceArn")
    }

    /// Record `nodes` on the stored appliance, as nodes that came up on it.
    ///
    /// A node registers itself out of band — no operation of this model registers one — so a
    /// case that needs an appliance holding nodes records them in the store directly, the way
    /// the sibling suites arrange a state no operation reaches.
    fn register_nodes(&self, appliance_arn: &str, nodes: Vec<state::ApplianceNode>) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.extend(nodes);
    }

    /// Drop the node `node_arn` from the stored appliance, leaving every other node it holds.
    fn release_node(&self, appliance_arn: &str, node_arn: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.retain(|node| node.arn != node_arn);
    }

    async fn get_node(&self, appliance_arn: &str, node_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!(
                "/appliances/appliance/{}/node/{}",
                encoded(appliance_arn),
                encoded(node_arn)
            ),
            None,
        )
        .await
    }

    async fn list_nodes(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/appliances/appliance/{}/nodes", encoded(appliance_arn)),
            None,
        )
        .await
    }

    async fn verify_nodes(&self, appliance_arn: &str, node_arns: &[String]) -> Answer {
        self.call(
            "POST",
            "/appliances/node/verify-nodes",
            Some(json!({ "ApplianceArn": appliance_arn, "NodeArns": node_arns })),
        )
        .await
    }

    async fn get_appliance(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/appliances/appliance/{}", encoded(appliance_arn)),
            None,
        )
        .await
    }

    async fn delete_appliance(&self, case: &str, appliance_arn: &str) {
        let answer = self
            .call(
                "DELETE",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
    }

    /// The management status `GetNode` reports for one node, which is how a case reads a
    /// node's status back through the API rather than out of the store.
    async fn node_status(&self, case: &str, appliance_arn: &str, node_arn: &str) -> String {
        let answer = self.get_node(appliance_arn, node_arn).await;
        answer.expect_status(case, 200);
        answer.text(case, "NodeManagementStatus")
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':']).next().unwrap_or(raw).to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }

    /// The `VerifiedNodes` list the answer carries, which the model makes `@required`.
    fn verified_nodes(&self, case: &str) -> Vec<Value> {
        self.document["VerifiedNodes"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: VerifiedNodes is @required, got {}",
                    self.document
                )
            })
            .clone()
    }
}

/// Percent-encode the one reserved character an ARN carries so the whole ARN fits the single
/// URI label these operations bind it to: `:` is a path delimiter (RFC 3986 section 2.2).
/// Written out rather than pulled from an escaping crate so this test target adds no
/// dependency, as the sibling suites that bind an ARN to a URI label do.
fn encoded(arn: &str) -> String {
    arn.replace('%', "%25").replace(':', "%3A")
}

/// The 36-character identifier an ARN of this service ends with, as the modelled patterns
/// publish it (`:appliance:[a-zA-Z0-9-]{36}$`, `:appliance-node:[a-zA-Z0-9-]{36}$`).
fn resource_id(arn: &str) -> String {
    arn.rsplit_once(':')
        .map_or_else(|| arn.to_string(), |(_, id)| id.to_string())
}

/// The identifier of the `index`th node a case records, written in the 36-character layout
/// `NodeArn`'s modelled pattern admits (`:appliance-node:[a-zA-Z0-9-]{36}$`).
fn node_id(index: usize) -> String {
    format!("00000000-0000-0000-0000-{index:012}")
}

fn node_arn_of(index: usize) -> String {
    state::node_arn(REGION, &node_id(index))
}

/// The `index`th node of a case, as it came up: a distinct ARN and a distinct address, so an
/// answer about the wrong node fails the case that read it.
fn node(index: usize) -> state::ApplianceNode {
    state::ApplianceNode::registered(
        node_arn_of(index),
        format!("10.0.1.{index}"),
        Some("1.2.3".to_string()),
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + index as u64),
    )
}

/// The ARNs of `count` nodes, in the order they came up.
fn node_arns(count: usize) -> Vec<String> {
    (0..count).map(node_arn_of).collect()
}

/// The wire rendering of a stored instant: `restJson1` carries a `Timestamp` member as
/// seconds since the epoch.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant at or after the epoch")
        .as_secs_f64()
}

/// RULE: a read of one node answers out of the stored node and the appliance that holds it —
/// the appliance's ARN and environment, the node's own ARN, address, status, creation time
/// and software version, and the health a node in that status reports.
///
/// The rows differ along the appliance's environment and the node's management status, which
/// is what the rendering varies over; the statuses span the whole modelled vocabulary.
#[tokio::test]
async fn a_node_read_answers_out_of_the_stored_record() {
    for environment_type in APPLIANCE_ENVIRONMENT_TYPE_VALUES {
        let emulator = Emulator::new();
        let appliance_arn = emulator
            .create_appliance(environment_type, environment_type)
            .await;
        let deleted_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut recorded: Vec<state::ApplianceNode> = Vec::new();
        for (index, status) in NODE_MANAGEMENT_STATUS_VALUES.iter().enumerate() {
            let mut held = node(index);
            held.management_status = (*status).to_string();
            // A node that is gone carries the instant it went; one that is not carries none.
            if *status == state::NODE_STATUS_DELETED {
                held.deleted_at = Some(deleted_at);
            }
            recorded.push(held);
        }
        emulator.register_nodes(&appliance_arn, recorded.clone());

        for held in &recorded {
            let case = format!("{environment_type} {}", held.management_status);
            let answer = emulator.get_node(&appliance_arn, &held.arn).await;
            answer.expect_status(&case, 200);

            let expected_health = if held.management_status == state::NODE_STATUS_AVAILABLE {
                "HEALTHY"
            } else {
                "UNKNOWN"
            };
            let expected = json!({
                "ApplianceArn": appliance_arn,
                "NodeArn": held.arn,
                "IpAddress": held.ip_address,
                "EnvironmentType": environment_type,
                "NodeManagementStatus": held.management_status,
                "HealthStatus": expected_health,
                "SoftwareVersion": held.software_version,
                "CreatedAt": held.created_at.duration_since(SystemTime::UNIX_EPOCH)
                    .expect("an instant at or after the epoch").as_secs(),
            });
            for (member, value) in expected
                .as_object()
                .expect("an object of expected members")
                .iter()
            {
                let reported = &answer.document[member];
                let matches = if member == "CreatedAt" {
                    reported.as_f64() == Some(epoch_seconds(held.created_at))
                } else {
                    reported == value
                };
                assert!(
                    matches,
                    "case {case:?}: expected {member} {value}, got {reported} in {}",
                    answer.document
                );
            }
            assert_eq!(
                answer.document["DeletedAt"].as_f64(),
                held.deleted_at.map(epoch_seconds),
                "case {case:?}: a node that is gone carries the instant it went, got {}",
                answer.document
            );
            assert!(
                answer.document["Notifications"].is_null(),
                "case {case:?}: nothing notifies about a node in this slice, got {}",
                answer.document
            );
            assert!(
                answer.document["Tags"].is_null(),
                "case {case:?}: nothing tags a node in this slice, got {}",
                answer.document
            );
        }

        // The read and the listing speak about the SAME records: every member both render is
        // rendered identically.
        let listing = emulator.list_nodes(&appliance_arn).await;
        listing.expect_status(environment_type, 200);
        let entries = listing.document["Nodes"]
            .as_array()
            .expect("Nodes is @required")
            .clone();
        for entry in entries {
            let node_arn = entry["NodeArn"].as_str().expect("every entry has a NodeArn");
            let case = format!("{environment_type} {node_arn} read against the listing");
            let answer = emulator.get_node(&appliance_arn, node_arn).await;
            answer.expect_status(&case, 200);
            for member in entry.as_object().expect("an entry is an object").keys() {
                assert_eq!(
                    answer.document[member], entry[member],
                    "case {case:?}: the read and the listing must agree about {member}, got {} \
                     against {entry}",
                    answer.document
                );
            }
        }
    }
}

/// RULE: a read is a READ — it reports the same node however often it is called, and changes
/// nothing a later caller sees.
#[tokio::test]
async fn a_node_read_reports_the_same_node_however_often_it_is_called() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("repeated", "VMWARE").await;
    emulator.register_nodes(&appliance_arn, (0..3).map(node).collect::<Vec<_>>());

    let first = emulator.get_node(&appliance_arn, &node_arn_of(1)).await;
    first.expect_status("repeated", 200);
    for repeat in 1..=3 {
        let again = emulator.get_node(&appliance_arn, &node_arn_of(1)).await;
        again.expect_status("repeated", 200);
        assert_eq!(
            again.document, first.document,
            "case {repeat}: a read reports what was there before"
        );
    }
    // ... and the listing still reports every node the appliance held before the reads.
    let listing = emulator.list_nodes(&appliance_arn).await;
    listing.expect_status("repeated", 200);
    assert_eq!(
        listing.document["Nodes"]
            .as_array()
            .expect("Nodes is @required")
            .len(),
        3,
        "case repeated: reading nodes must not change what the appliance holds, got {}",
        listing.document
    );
}

/// RULE: a `NodeArn` the named appliance holds no node for names nothing to report, and is
/// refused 404 `ResourceNotFoundException` naming the node ARN the request sent.
///
/// The rows differ along what makes the ARN resolve to nothing: an identifier nothing ever
/// brought up, a node held by ANOTHER appliance, a node ARN of another Region, a node ARN of
/// another account, and a node the appliance no longer holds — each inside `NodeArn`'s own
/// pattern, so the request reaches the handler.
#[tokio::test]
async fn a_node_the_appliance_holds_no_record_of_is_refused() {
    let emulator = Emulator::new();
    // The store holds two appliances with nodes, so a refusal cannot come from an empty
    // store.
    let appliance_arn = emulator.create_appliance("held", "EC2").await;
    emulator.register_nodes(&appliance_arn, (0..2).map(node).collect::<Vec<_>>());
    let other_arn = emulator.create_appliance("other", "EC2").await;
    emulator.register_nodes(&other_arn, vec![node(7)]);
    // A node this appliance held and holds no longer.
    emulator.release_node(&appliance_arn, &node_arn_of(1));

    let rows: [(&str, String); 5] = [
        ("an identifier nothing brought up", node_arn_of(42)),
        ("a node of another appliance", node_arn_of(7)),
        (
            "a node ARN of another Region",
            state::node_arn("us-west-2", &node_id(0)),
        ),
        (
            "a node ARN of another account",
            node_arn_of(0).replace(
                &format!(":{}:", ::engine::emulator_account_id()),
                ":210987654321:",
            ),
        ),
        ("a node no longer held", node_arn_of(1)),
    ];

    for (case, node_arn) in rows {
        let answer = emulator.get_node(&appliance_arn, &node_arn).await;
        answer.expect_status(case, 404);
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled refusal, got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            format!("Node not found: {node_arn}"),
            "case {case:?}: expected the read's wording for an unresolvable node"
        );
    }

    // The node the appliance DOES hold still reads, so the refusals above are about the ARN
    // asked for and not about the operation.
    let answer = emulator.get_node(&appliance_arn, &node_arn_of(0)).await;
    answer.expect_status("a node the appliance holds", 200);
}

/// RULE: an `ApplianceArn` this emulator holds no appliance for holds no node either, and
/// every node operation addressed by one is refused 404 `ResourceNotFoundException` naming
/// the appliance's own identifier.
///
/// The rows differ along what makes the ARN resolve to nothing and along which operation was
/// addressed by it, since the rule is the operation's, not one handler's.
#[tokio::test]
async fn a_node_operation_on_an_appliance_no_record_is_held_for_is_refused() {
    let emulator = Emulator::new();
    let held_arn = emulator.create_appliance("held", "EC2").await;
    emulator.register_nodes(&held_arn, vec![node(0)]);

    let rows: [(&str, String); 3] = [
        (
            "an identifier never minted",
            state::appliance_arn(REGION, "ffffffff-ffff-ffff-ffff-ffffffffffff"),
        ),
        (
            "an appliance of another Region",
            state::appliance_arn("us-west-2", "11111111-1111-1111-1111-111111111111"),
        ),
        (
            "an appliance of another account",
            held_arn.replace(
                &format!(":{}:", ::engine::emulator_account_id()),
                ":210987654321:",
            ),
        ),
    ];

    for (case, appliance_arn) in rows {
        for (operation, answer) in [
            (
                "GetNode",
                emulator.get_node(&appliance_arn, &node_arn_of(0)).await,
            ),
            (
                "VerifyNodes",
                emulator.verify_nodes(&appliance_arn, &node_arns(1)).await,
            ),
        ] {
            let case = format!("{operation} on {case}");
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: expected the modelled refusal, got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                format!("Appliance not found: {}", resource_id(&appliance_arn)),
                "case {case:?}: expected the service's wording for an unresolvable appliance"
            );
        }
    }
}

/// RULE: verifying nodes promotes every node the request names onto the appliance — each
/// leaves `PENDING_VERIFICATION` for `PENDING_NODE_ADDITION`, which is the status the answer
/// reports, and reaches `AVAILABLE` once the clock owes it — and touches no other node.
///
/// The rows differ along how many of the appliance's nodes the request names, which ones,
/// and whether it names one of them twice.
#[tokio::test]
async fn verifying_nodes_promotes_every_node_the_request_names() {
    // (case, how many nodes the appliance holds, the node indexes the request names, the
    // distinct nodes the answer reports).
    let rows: [(&str, usize, &[usize], &[usize]); 5] = [
        ("one node of one", 1, &[0], &[0]),
        ("one node of three", 3, &[1], &[1]),
        ("two nodes of three", 3, &[2, 0], &[2, 0]),
        ("every node", 3, &[0, 1, 2], &[0, 1, 2]),
        ("the same node twice", 2, &[1, 1], &[1]),
    ];

    for (case, held, requested, expected) in rows {
        let emulator = Emulator::new();
        let appliance_arn = emulator.create_appliance(case, "EC2").await;
        emulator.register_nodes(
            &appliance_arn,
            (0..held).map(node).collect::<Vec<state::ApplianceNode>>(),
        );

        let asked: Vec<String> = requested.iter().copied().map(node_arn_of).collect();
        let answer = emulator.verify_nodes(&appliance_arn, &asked).await;
        answer.expect_status(case, 200);
        let reported = answer.verified_nodes(case);
        let expected_entries: Vec<Value> = expected
            .iter()
            .copied()
            .map(|index| {
                json!({
                    "NodeArn": node_arn_of(index),
                    "NodeManagementStatus": state::NODE_STATUS_PENDING_NODE_ADDITION,
                })
            })
            .collect();
        assert_eq!(
            reported, expected_entries,
            "case {case:?}: expected one entry per distinct node named, in the order named"
        );

        // The promotion is BACKED: a read of each node reports the status the answer did,
        // and a node the request did not name is untouched.
        for index in 0..held {
            let node_case = format!("{case}: node {index} straight after the verification");
            let expected_status = if expected.contains(&index) {
                state::NODE_STATUS_PENDING_NODE_ADDITION
            } else {
                state::NODE_STATUS_PENDING_VERIFICATION
            };
            assert_eq!(
                emulator
                    .node_status(&node_case, &appliance_arn, &node_arn_of(index))
                    .await,
                expected_status,
                "case {node_case:?}: expected {expected_status}"
            );
        }

        // The addition completes a span later, on the clock rather than on a wait.
        emulator.settle();
        for index in 0..held {
            let node_case = format!("{case}: node {index} once the addition fell due");
            let expected_status = if expected.contains(&index) {
                state::NODE_STATUS_AVAILABLE
            } else {
                state::NODE_STATUS_PENDING_VERIFICATION
            };
            assert_eq!(
                emulator
                    .node_status(&node_case, &appliance_arn, &node_arn_of(index))
                    .await,
                expected_status,
                "case {node_case:?}: expected {expected_status}"
            );
        }
    }
}

/// What a case arranges before it asks the verification to refuse.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// A `NodeArns` carrying nothing at all.
    EmptyList,
    /// A node ARN the appliance holds no node for.
    UnknownNode,
    /// A list whose FIRST entry the appliance holds and whose second it does not.
    PartlyUnknown,
    /// An appliance whose deletion has settled.
    DeletedAppliance,
    /// An appliance whose deletion is still running.
    DeletingAppliance,
    /// A node that was verified already.
    AlreadyVerified,
    /// A node that is up and serving, so there is nothing to verify about it.
    AvailableNode,
}

/// RULE: a verification the service cannot perform is refused with the modelled error for
/// its class — 400 `ValidationException` for a request naming no node, 404
/// `ResourceNotFoundException` for a node the appliance does not hold, 409
/// `ConflictException` for an appliance or a node whose state does not admit the call — and
/// leaves the appliance and every node it holds exactly as they stood.
///
/// The rows span every negative class, differing along which half of the request fails and
/// along the state that refuses it.
#[tokio::test]
async fn a_verification_the_service_cannot_perform_is_refused_and_changes_nothing() {
    // Two nodes come up on every case's appliance, so a refusal can be shown to leave both
    // where they stood.
    const HELD: usize = 2;

    for refusal in [
        Refusal::EmptyList,
        Refusal::UnknownNode,
        Refusal::PartlyUnknown,
        Refusal::DeletedAppliance,
        Refusal::DeletingAppliance,
        Refusal::AlreadyVerified,
        Refusal::AvailableNode,
    ] {
        let case = format!("{refusal:?}");
        let emulator = Emulator::new();
        let appliance_arn = emulator.create_appliance(&case, "EC2").await;
        emulator.register_nodes(
            &appliance_arn,
            (0..HELD).map(node).collect::<Vec<state::ApplianceNode>>(),
        );
        // The status every node of this case stands in before the refused call, which is the
        // status it must still stand in after it.
        let mut standing: Vec<String> = (0..HELD)
            .map(|_| state::NODE_STATUS_PENDING_VERIFICATION.to_string())
            .collect();

        let (asked, expected_status, expected_code, expected_message) = match refusal {
            Refusal::EmptyList => (
                Vec::new(),
                400,
                "ValidationException",
                "NodeArns must not be null or empty".to_string(),
            ),
            Refusal::UnknownNode => (
                vec![node_arn_of(42)],
                404,
                "ResourceNotFoundException",
                format!("Node {} not found.", node_id(42)),
            ),
            Refusal::PartlyUnknown => (
                vec![node_arn_of(0), node_arn_of(42)],
                404,
                "ResourceNotFoundException",
                format!("Node {} not found.", node_id(42)),
            ),
            Refusal::DeletedAppliance => {
                emulator.delete_appliance(&case, &appliance_arn).await;
                emulator.settle();
                (
                    node_arns(1),
                    409,
                    "ConflictException",
                    format!(
                        "Cannot verify nodes for appliance {}: appliance is in state {}.",
                        resource_id(&appliance_arn),
                        state::STATUS_DELETED
                    ),
                )
            }
            Refusal::DeletingAppliance => {
                emulator.delete_appliance(&case, &appliance_arn).await;
                (
                    node_arns(1),
                    409,
                    "ConflictException",
                    format!(
                        "Cannot verify nodes for appliance {}: appliance is in state {}.",
                        resource_id(&appliance_arn),
                        state::STATUS_DELETING
                    ),
                )
            }
            Refusal::AlreadyVerified => {
                let first = emulator.verify_nodes(&appliance_arn, &node_arns(1)).await;
                first.expect_status(&case, 200);
                standing[0] = state::NODE_STATUS_PENDING_NODE_ADDITION.to_string();
                (
                    node_arns(1),
                    409,
                    "ConflictException",
                    format!(
                        "Cannot verify node {}: node is in state {}; must be {}.",
                        node_id(0),
                        state::NODE_STATUS_PENDING_NODE_ADDITION,
                        state::NODE_STATUS_PENDING_VERIFICATION
                    ),
                )
            }
            Refusal::AvailableNode => {
                let mut up = node(HELD);
                up.management_status = state::NODE_STATUS_AVAILABLE.to_string();
                emulator.register_nodes(&appliance_arn, vec![up]);
                standing.push(state::NODE_STATUS_AVAILABLE.to_string());
                (
                    vec![node_arn_of(HELD)],
                    409,
                    "ConflictException",
                    format!(
                        "Cannot verify node {}: node is in state {}; must be {}.",
                        node_id(HELD),
                        state::NODE_STATUS_AVAILABLE,
                        state::NODE_STATUS_PENDING_VERIFICATION
                    ),
                )
            }
        };

        let answer = emulator.verify_nodes(&appliance_arn, &asked).await;
        answer.expect_status(&case, expected_status);
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case {case:?}: expected the modelled refusal, got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            expected_message,
            "case {case:?}: expected the service's wording for this refusal"
        );

        // NOTHING of the refused call reached the store: every node still stands where it
        // stood, and the appliance still reports the status it reported.
        for (index, expected_status) in standing.iter().enumerate() {
            let node_case = format!("{case}: node {index} after the refusal");
            assert_eq!(
                &emulator
                    .node_status(&node_case, &appliance_arn, &node_arn_of(index))
                    .await,
                expected_status,
                "case {node_case:?}: a refused verification changes no node"
            );
        }
        let appliance = emulator.get_appliance(&appliance_arn).await;
        appliance.expect_status(&case, 200);
        let expected_appliance_status = match refusal {
            Refusal::DeletedAppliance => state::STATUS_DELETED,
            Refusal::DeletingAppliance => state::STATUS_DELETING,
            _ => state::STATUS_PENDING,
        };
        assert_eq!(
            appliance.text(&case, "ApplianceManagementStatus"),
            expected_appliance_status,
            "case {case:?}: a refused verification changes no appliance, got {}",
            appliance.document
        );
    }
}
