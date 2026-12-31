// SPDX-License-Identifier: CC0-1.0

//! Every call that MINTS an elastic cluster registers it the same way, driven over HTTP.
//!
//! The rule this suite asserts: a minted cluster occupies three of this service's
//! collections at once — the cluster-name index that makes its name taken, the record map
//! every reader renders from, and the socket map whose entry is the open port its
//! `@required` `clusterEndpoint` publishes — and the one site that writes them writes all
//! three, so the cluster a mint answers with reads back, holds its name against a second
//! mint, and answers at the address it published.
//!
//! The rows span what the rule generalises over: which operation minted the cluster
//! (`CreateCluster`, `RestoreClusterFromSnapshot` — the only two this service binds that
//! answer with a newly minted `Cluster`, per
//! `smithy_query(query="digest")`), and which operation then tries to take the
//! name it holds (either of those two again).
//!
//! Each suite in this crate carries its own request harness (see `all/cluster_lifecycle.rs`):
//! the helpers below are the local copy rather than a second implementation of anything the
//! service owns.

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;
use ::tokio::net::TcpStream;
use std::sync::Arc;

/// The region the suite signs with: the credential scope is what routes the request and
/// what the handlers read the region from.
const REGION: &str = "us-west-2";

/// The transient status a minting call reports, and the settled one the clock owes the
/// cluster from the moment that call answers.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists both among the modelled
/// values.
const CREATING: &str = "CREATING";
const ACTIVE: &str = "ACTIVE";

/// One emulator: the shared engine plus a router carrying only this service.
struct Emulator {
    router: MultiServiceRouter,
    /// The ONE shared engine the service was built on, so the suite can ask the register of
    /// the data planes this emulator serves whether the published address is open.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // This suite exercises handler behaviour, not SigV4 verification.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Send one request and return its status and parsed JSON body (`Value::Null` when the
    /// body is empty).
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map(|body| body.to_string()).unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
            .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = match bytes.is_empty() {
            true => Value::Null,
            false => ::serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: the body must be JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            }),
        };
        (status, parsed)
    }
}

/// Percent-encode one `@httpLabel` value the way an AWS SDK does: a label is a single path
/// segment and an ARN carries both `:` and `/`, so neither may survive raw.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The string member `name` of `value`, or a panic naming the case.
fn member(case: &str, value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no string {name} in {value}"))
        .to_string()
}

/// A `CreateCluster` body with every required member and nothing else.
fn minimal_create(name: &str) -> Value {
    json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    })
}

/// Which operation mints the cluster under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mint {
    /// `CreateCluster` — a cluster built from the request alone.
    Create,
    /// `RestoreClusterFromSnapshot` — a cluster rebuilt from a snapshot.
    Restore,
}

/// Every call this service binds that answers with a newly minted `Cluster`.
const MINTS: &[Mint] = &[Mint::Create, Mint::Restore];

impl Mint {
    /// The operation's name, for the case label of an assertion.
    fn operation(self) -> &'static str {
        match self {
            Mint::Create => "CreateCluster",
            Mint::Restore => "RestoreClusterFromSnapshot",
        }
    }

    /// The HTTP status this operation refuses a name an existing cluster already holds
    /// with: the error each one models for that case, which is `ConflictException` (409) for
    /// a create and `ValidationException` (400) for a restore.
    ///
    /// Source: `smithy_query(query="operation",
    /// operation="CreateCluster,RestoreClusterFromSnapshot")` — the errors each binds, and
    /// the suites `all/duplicate_name_conflict_wording.rs` and
    /// `all/restore_name_taken_wording.rs` which own that wording. Here the status only has
    /// to show the name was taken at all.
    fn name_taken_status(self) -> u16 {
        match self {
            Mint::Create => 409,
            Mint::Restore => 400,
        }
    }
}

/// Mint one cluster named `name` the way `kind` names, and answer the `cluster` that call
/// projected together with the status the request was refused or served with.
///
/// `tag` distinguishes the helper resources a restore needs (its source cluster and the
/// snapshot it is rebuilt from) between calls.
async fn mint(
    emulator: &Emulator,
    case: &str,
    kind: Mint,
    name: &str,
    tag: &str,
) -> (u16, Value) {
    match kind {
        Mint::Create => {
            let (status, body) = emulator
                .call("POST", "/cluster", Some(minimal_create(name)))
                .await;
            (status, body["cluster"].clone())
        }
        Mint::Restore => {
            let snapshot_arn = snapshot_to_restore(emulator, case, tag).await;
            let path = format!("/cluster-snapshot/{}/restore", label(&snapshot_arn));
            let (status, body) = emulator
                .call("POST", &path, Some(json!({"clusterName": name})))
                .await;
            (status, body["cluster"].clone())
        }
    }
}

/// One snapshot a restore can be driven from: a cluster of its own, snapshotted.
async fn snapshot_to_restore(emulator: &Emulator, case: &str, tag: &str) -> String {
    let source_name = format!("restoresource{tag}");
    let (status, body) = emulator
        .call("POST", "/cluster", Some(minimal_create(&source_name)))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the restore's source cluster must be created, got {status} with {body}"
    );
    let source_arn = member(case, &body["cluster"], "clusterArn");
    let snapshot_body = json!({"clusterArn": source_arn, "snapshotName": format!("snap{tag}")});
    let (status, body) = emulator
        .call("POST", "/cluster-snapshot", Some(snapshot_body))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the restore's source snapshot must be created, got {status} with {body}"
    );
    member(case, &body["snapshot"], "snapshotArn")
}

/// Assert the cluster `cluster_arn` reads back through `GetCluster`, and answer what the
/// read reported.
async fn get_cluster(emulator: &Emulator, case: &str, cluster_arn: &str) -> Value {
    let path = format!("/cluster/{}", label(cluster_arn));
    let (status, body) = emulator.call("GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCluster must answer 200, got {status} with {body}"
    );
    body["cluster"].clone()
}

/// Assert that `endpoint` is an address this emulator holds a socket open at for a cluster
/// of this service, reached both through the register of served planes and over a real
/// connection to the port it names.
async fn assert_endpoint_is_open(emulator: &Emulator, case: &str, endpoint: &str) {
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(&*emulator.engine)
        .expect("the engine vends the register of served data planes");
    let served = planes.served_by(endpoint);
    assert_eq!(
        served.as_deref(),
        Some("docdb-elastic"),
        "case {case:?}: the published endpoint {endpoint} must be open as an address this \
         service serves a cluster at, got {served:?}"
    );
    let (host, port) = endpoint
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint must name a port, got {endpoint:?}"));
    let port: u16 = port
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the endpoint must name a port, got {endpoint:?}"));
    let published: std::net::IpAddr = host
        .trim_matches(['[', ']'])
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the host must be an address, got {host:?}"));
    assert!(
        published.is_loopback(),
        "case {case:?}: the published host must be this machine's loopback address, got {host:?}"
    );
    let connected = match published {
        std::net::IpAddr::V4(_) => TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await,
        std::net::IpAddr::V6(_) => TcpStream::connect((std::net::Ipv6Addr::LOCALHOST, port)).await,
    };
    assert!(
        connected.is_ok(),
        "case {case:?}: {endpoint} must accept a connection, got {:?}",
        connected.err()
    );
}

#[tokio::test]
async fn a_minted_cluster_is_registered_in_every_collection_it_occupies() {
    // The record map, the socket map and the transition a mint starts, for each call that
    // mints a cluster: the cluster the mint reports CREATING reads back under its own ARN
    // settled, with the same published endpoint, and that endpoint is a port this emulator
    // holds open for it.
    let emulator = Emulator::new();
    for (index, kind) in MINTS.iter().enumerate() {
        let case = format!("{} mints the cluster", kind.operation());
        let name = format!("minted{index}");
        let (status, minted) = mint(&emulator, &case, *kind, &name, &format!("m{index}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the mint must answer 200, got {status} with {minted}"
        );
        assert_eq!(
            minted["status"].as_str(),
            Some(CREATING),
            "case {case:?}: expected the mint to report {CREATING}, got {minted}"
        );
        let cluster_arn = member(&case, &minted, "clusterArn");
        let endpoint = member(&case, &minted, "clusterEndpoint");

        let read = get_cluster(&emulator, &case, &cluster_arn).await;
        assert_eq!(
            read["clusterArn"].as_str(),
            Some(cluster_arn.as_str()),
            "case {case:?}: expected GetCluster to answer the minted cluster {cluster_arn}, \
             got {read}"
        );
        assert_eq!(
            read["clusterName"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected the stored cluster to carry the requested name {name:?}, \
             got {read}"
        );
        assert_eq!(
            read["clusterEndpoint"].as_str(),
            Some(endpoint.as_str()),
            "case {case:?}: expected the stored endpoint to be the published one {endpoint:?}, \
             got {read}"
        );
        assert_eq!(
            read["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the first read to report {ACTIVE}, got {read}"
        );

        assert_endpoint_is_open(&emulator, &case, &endpoint).await;
    }
}

#[tokio::test]
async fn the_name_a_minted_cluster_holds_is_taken_against_either_mint() {
    // The name index, for every pairing of the two mints: whichever call took the name,
    // whichever call asks for it next meets the refusal that operation models for a name in
    // use, and the cluster holding it is left where it is.
    let emulator = Emulator::new();
    for (first_index, first) in MINTS.iter().enumerate() {
        for (second_index, second) in MINTS.iter().enumerate() {
            let case = format!(
                "{} takes the name, {} asks for it",
                first.operation(),
                second.operation()
            );
            let tag = format!("n{first_index}{second_index}");
            let name = format!("taken{tag}");
            let (status, minted) = mint(&emulator, &case, *first, &name, &format!("a{tag}")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first mint must answer 200, got {status} with {minted}"
            );
            let cluster_arn = member(&case, &minted, "clusterArn");

            let (status, refused) =
                mint(&emulator, &case, *second, &name, &format!("b{tag}")).await;
            let expected = second.name_taken_status();
            assert_eq!(
                status, expected,
                "case {case:?}: a second mint under a name in use must be refused {expected}, \
                 got {status} with {refused}"
            );

            // The refused mint left the cluster holding the name exactly where it was.
            let read = get_cluster(&emulator, &case, &cluster_arn).await;
            assert_eq!(
                read["clusterName"].as_str(),
                Some(name.as_str()),
                "case {case:?}: expected {cluster_arn} to still hold {name:?}, got {read}"
            );
        }
    }
}

#[tokio::test]
async fn deleting_a_minted_cluster_frees_every_collection_it_occupied() {
    // The undo side of the same set, for each call that minted the cluster: the record is
    // gone, so a read is answered 404, and the name is free again for a mint of either kind
    // — which is then registered just as the first one was, with a socket of its own.
    let emulator = Emulator::new();
    // A cluster that stays LIVE for the whole test, as the witness every re-mint's socket is
    // told apart from. A socket of its own is asserted against a port that is still OPEN,
    // never against the freed port of a cluster this test deleted: a deleted cluster's
    // listener is closed and its ephemeral port goes back to the host, which is free to hand
    // the very same number to the next bind, so comparing against it would assert on the
    // host's port allocation rather than on this service's socket map.
    let witness_case = "the cluster that stays live".to_string();
    let (status, witness) = mint(
        &emulator,
        &witness_case,
        Mint::Create,
        "livewitness",
        "w",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {witness_case:?}: the witness cluster must be created, got {status} with {witness}"
    );
    let witness_endpoint = member(&witness_case, &witness, "clusterEndpoint");

    for (index, kind) in MINTS.iter().enumerate() {
        let case = format!("{} minted the deleted cluster", kind.operation());
        let name = format!("recycled{index}");
        let (status, minted) = mint(&emulator, &case, *kind, &name, &format!("d{index}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the mint must answer 200, got {status} with {minted}"
        );
        let cluster_arn = member(&case, &minted, "clusterArn");

        let path = format!("/cluster/{}", label(&cluster_arn));
        let (status, body) = emulator.call("DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCluster must answer 200, got {status} with {body}"
        );
        let (status, body) = emulator.call("GET", &path, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted cluster must be gone, got {status} with {body}"
        );

        let (status, reminted) = mint(&emulator, &case, *kind, &name, &format!("r{index}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the freed name must be available again, got {status} with {reminted}"
        );
        let reminted_endpoint = member(&case, &reminted, "clusterEndpoint");
        // A socket of its OWN: no two clusters this emulator holds open at once answer at one
        // address, so the re-mint's endpoint is not the live witness's.
        assert_ne!(
            reminted_endpoint, witness_endpoint,
            "case {case:?}: expected the new cluster to publish an endpoint of its own, got the \
             live witness's {witness_endpoint} again"
        );
        assert_endpoint_is_open(&emulator, &case, &reminted_endpoint).await;
        // And that address belongs to the NEW record: its own reader publishes it, so the
        // socket map entry was written for the cluster the re-mint minted.
        let read = get_cluster(&emulator, &case, &member(&case, &reminted, "clusterArn")).await;
        assert_eq!(
            read["clusterEndpoint"].as_str(),
            Some(reminted_endpoint.as_str()),
            "case {case:?}: expected the re-minted cluster to read back at {reminted_endpoint}, \
             got {read}"
        );
        // The witness is untouched by either the delete or the re-mint, so one cluster's
        // lifecycle frees and takes only its own entries.
        assert_endpoint_is_open(&emulator, &witness_case, &witness_endpoint).await;
    }
}
