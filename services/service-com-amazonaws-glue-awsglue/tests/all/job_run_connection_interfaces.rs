// SPDX-License-Identifier: CC0-1.0

//! The ELASTIC NETWORK INTERFACE a Glue job run and an interactive session hold in the subnet
//! their connection names, end to end over the wire: the Glue calls go through the shared
//! [`crate::wire`] harness, and the network is read back through Amazon EC2's own API over the
//! emulator's in-process callback, so what is asserted is the account's real inventory and not
//! a copy Glue keeps of it.
//!
//! The rule under test: while a job run or an interactive session backed by a connection whose
//! `PhysicalConnectionRequirements` name a subnet is in flight, the service holds ONE elastic
//! network interface in that subnet — `in-use`, carrying an attachment no instance of the
//! account holds, behind the connection's own `SecurityGroupIdList` — and gives it up once that
//! run or session has ENDED. A connection that names no subnet places nothing.
//!
//! The rows span what the rule generalises over: the kind of holder (a job run, a session), the
//! connection TYPE (the network kind the issue cited, and a JDBC connection in a VPC, which the
//! issue did not), and whether the connection states physical connection requirements at all.
//!
//! Every wait is a poll for the CONDITION it waits on against a generous deadline, and the due
//! instants a run's lifecycle turns on are moved THROUGH THE STORE rather than slept for, so
//! nothing here depends on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{hold_running, run_at_rest, start_run};
use crate::wire::{emulator_on, ok, REGION};

/// The role a job and a session run as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sim2real-glue-vpc-role";

/// The address range the suite's VPC is created with, and the subnet inside it.
const VPC_CIDR: &str = "10.42.0.0/16";
const SUBNET_CIDR: &str = "10.42.1.0/24";

/// How long a poll waits for the condition it waits on. Deliberately generous: what is waited
/// for is a placement the service makes on a task of its own, and nothing is asserted about how
/// long it took.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// The gap between two reads of a poll — the interval of a client that polls, not a span
/// anything is expected to finish inside.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// An emulator with Glue AND Amazon EC2 mounted on one shared engine, plus the engine itself so
/// a test can hold a run in the state it is in while it runs.
///
/// EC2 is mounted because the interfaces a run is placed on are ITS resources: the subnet they
/// sit in and the interfaces themselves are read back through its own API.
fn emulator_with_ec2() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = emulator_on(Arc::clone(&engine));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// An Amazon EC2 client over this emulator's own in-process callback — the seam the account's
/// network is created and read through.
fn ec2(router: &MultiServiceRouter) -> aws_sdk_ec2::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_ec2::Config::builder()
        .behavior_version(aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(aws_sdk_ec2::config::Region::new(REGION))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_ec2::Client::from_conf(config)
}

/// The account's network for one case: a VPC, a subnet inside it and a security group of it.
struct Network {
    subnet_id: String,
    security_group_id: String,
}

/// Create that network through Amazon EC2's own API.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let client = ec2(router);
    let vpc = client
        .create_vpc()
        .cidr_block(VPC_CIDR)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateVpc must succeed, got {error:?}"));
    let vpc_id = vpc
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report a VpcId"));
    let subnet = client
        .create_subnet()
        .vpc_id(&vpc_id)
        .cidr_block(SUBNET_CIDR)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateSubnet must succeed, got {error:?}"));
    let subnet_id = subnet
        .subnet
        .and_then(|subnet| subnet.subnet_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must report a SubnetId"));
    let group = client
        .create_security_group()
        .vpc_id(&vpc_id)
        .group_name(format!("glue-{case}").replace(' ', "-"))
        .description("the group a Glue connection names")
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: CreateSecurityGroup must succeed, got {error:?}")
        });
    let security_group_id = group
        .group_id
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must report a GroupId"));
    Network {
        subnet_id,
        security_group_id,
    }
}

/// The interfaces Amazon EC2 holds in `subnet_id`, as `DescribeNetworkInterfaces` reports them.
async fn interfaces_in(
    router: &MultiServiceRouter,
    case: &str,
    subnet_id: &str,
) -> Vec<aws_sdk_ec2::types::NetworkInterface> {
    let described = ec2(router)
        .describe_network_interfaces()
        .filters(
            aws_sdk_ec2::types::Filter::builder()
                .name("subnet-id")
                .values(subnet_id)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: DescribeNetworkInterfaces must answer, got {error:?}")
        });
    described.network_interfaces.unwrap_or_default()
}

/// Poll the subnet until it holds `wanted` interfaces, and answer them.
///
/// The placement is made on a task of the service's own, so the condition is polled for rather
/// than assumed to hold on the first read — the wait is for the CONDITION and not for a span.
async fn interfaces_settle(
    router: &MultiServiceRouter,
    case: &str,
    subnet_id: &str,
    wanted: usize,
) -> Vec<aws_sdk_ec2::types::NetworkInterface> {
    let deadline = SystemTime::now() + POLL_DEADLINE;
    loop {
        let held = interfaces_in(router, case, subnet_id).await;
        if held.len() == wanted {
            return held;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: expected {wanted} interface(s) in {subnet_id}, got {}",
            held.len()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `CreateConnection` of `name`, of `connection_type`, placed in `network` when it is given
/// one.
async fn create_connection(
    router: &MultiServiceRouter,
    name: &str,
    connection_type: &str,
    network: Option<&Network>,
) {
    let mut input = json!({
        "Name": name,
        "ConnectionType": connection_type,
        "ConnectionProperties": {},
    });
    if let Some(network) = network {
        input["PhysicalConnectionRequirements"] = json!({
            "SubnetId": network.subnet_id,
            "SecurityGroupIdList": [network.security_group_id],
        });
    }
    ok(router, "CreateConnection", &json!({ "ConnectionInput": input })).await;
}

/// A `CreateJob` whose `Connections` name `connection`.
async fn create_job(router: &MultiServiceRouter, name: &str, connection: &str) {
    ok(
        router,
        "CreateJob",
        &json!({
            "Name": name,
            "Role": ROLE_ARN,
            "Command": { "Name": "glueetl", "ScriptLocation": "s3://glue-vpc-suite/etl.py" },
            "Connections": { "Connections": [connection] },
        }),
    )
    .await;
}

/// One connection row: the connection the holder is backed by, and how many interfaces it is
/// therefore placed on.
struct Row {
    case: &'static str,
    connection_type: &'static str,
    /// Whether the connection states physical connection requirements at all.
    in_a_vpc: bool,
    /// How many interfaces the subnet holds while the run or session is in flight.
    interfaces: usize,
}

/// The rows, spanning the connection kinds the rule holds for: the NETWORK kind the issue
/// cited, a JDBC connection placed in the same VPC, and a connection outside any VPC.
const ROWS: [Row; 3] = [
    Row {
        case: "a connection of the network kind",
        connection_type: "NETWORK",
        in_a_vpc: true,
        interfaces: 1,
    },
    Row {
        case: "a JDBC connection in the same VPC",
        connection_type: "JDBC",
        in_a_vpc: true,
        interfaces: 1,
    },
    Row {
        case: "a connection outside any VPC",
        connection_type: "JDBC",
        in_a_vpc: false,
        interfaces: 0,
    },
];

/// RULE: a job run backed by a connection that names a subnet holds one `in-use` interface in
/// that subnet, behind the connection's own security groups, while it runs — and none once it
/// has come to rest.
#[tokio::test]
async fn a_job_run_holds_an_interface_in_its_connections_subnet_while_it_runs() {
    for (index, row) in ROWS.iter().enumerate() {
        let (router, engine) = emulator_with_ec2();
        let case = row.case;
        let placed = network(&router, case).await;
        let connection = format!("connection-{index}");
        let job = format!("job-{index}");
        create_connection(
            &router,
            &connection,
            row.connection_type,
            row.in_a_vpc.then_some(&placed),
        )
        .await;
        create_job(&router, &job, &connection).await;

        let run_id = start_run(&router, &json!({ "JobName": job })).await;
        // The run is held in the state it is in WHILE ITS SCRIPT RUNS, so the interface it
        // holds is read while the run is really in flight rather than after the clock has
        // brought it to rest.
        let held = {
            let deadline = SystemTime::now() + POLL_DEADLINE;
            loop {
                hold_running(&engine, &job);
                let held = interfaces_in(&router, case, &placed.subnet_id).await;
                if held.len() == row.interfaces {
                    break held;
                }
                assert!(
                    SystemTime::now() < deadline,
                    "case {case:?}: expected {} interface(s) in the connection's subnet while \
                     the run is in flight, got {}",
                    row.interfaces,
                    held.len()
                );
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        };
        for interface in &held {
            assert_eq!(
                interface.status.as_ref().map(|status| status.as_str()),
                Some("in-use"),
                "case {case:?}: an interface a run holds is in use, got {interface:?}"
            );
            assert!(
                interface.attachment.is_some(),
                "case {case:?}: an interface a run holds carries an attachment, got \
                 {interface:?}"
            );
            let groups: Vec<&str> = interface
                .groups()
                .iter()
                .filter_map(aws_sdk_ec2::types::GroupIdentifier::group_id)
                .collect();
            assert_eq!(
                groups,
                vec![placed.security_group_id.as_str()],
                "case {case:?}: the interface carries the connection's own security groups, got \
                 {groups:?}"
            );
            assert_eq!(
                interface.subnet_id.as_deref(),
                Some(placed.subnet_id.as_str()),
                "case {case:?}: the interface sits in the connection's subnet, got {interface:?}"
            );
        }

        // Once the run has come to REST the interface places nothing, so it is given back.
        run_at_rest(&router, &engine, case, &job, &run_id).await;
        let left = interfaces_settle(&router, case, &placed.subnet_id, 0).await;
        assert!(
            left.is_empty(),
            "case {case:?}: a run that has ended holds no interface, got {left:?}"
        );
    }
}

/// RULE, for the other holder: an interactive session backed by such a connection holds the
/// interface while its runtime is up, and gives it up once a stop has taken that runtime down.
#[tokio::test]
async fn a_session_holds_an_interface_until_it_is_stopped() {
    let (router, _engine) = emulator_with_ec2();
    let case = "a session on a connection of the network kind";
    let placed = network(&router, case).await;
    create_connection(&router, "session-connection", "NETWORK", Some(&placed)).await;

    ok(
        &router,
        "CreateSession",
        &json!({
            "Id": "analytics",
            "Role": ROLE_ARN,
            "Command": { "Name": "glueetl" },
            "Connections": { "Connections": ["session-connection"] },
        }),
    )
    .await;

    let held = interfaces_settle(&router, case, &placed.subnet_id, 1).await;
    let interface = held
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the session must hold an interface"));
    assert_eq!(
        interface.status.as_ref().map(|status| status.as_str()),
        Some("in-use"),
        "case {case:?}: an interface a session holds is in use, got {interface:?}"
    );

    // The session's runtime is still being provisioned when the create answers, so the stop
    // waits for the status the clock owes it — polled for, never slept out.
    let deadline = SystemTime::now() + POLL_DEADLINE;
    loop {
        let status = session_status(&router).await;
        if status == "READY" {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the session must become ready, and it reports {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The session is stopped and read back until the service has taken its runtime down; the
    // interface it held is then given back.
    ok(&router, "StopSession", &json!({ "Id": "analytics" })).await;
    let deadline = SystemTime::now() + POLL_DEADLINE;
    loop {
        let status = session_status(&router).await;
        if status == "STOPPED" {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the session must stop, and it reports {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let left = interfaces_settle(&router, case, &placed.subnet_id, 0).await;
    assert!(
        left.is_empty(),
        "case {case:?}: a stopped session holds no interface, got {left:?}"
    );
}

/// The status `GetSession` reports for the suite's session.
async fn session_status(router: &MultiServiceRouter) -> String {
    let read = ok(router, "GetSession", &json!({ "Id": "analytics" })).await;
    read.get("Session")
        .and_then(|session| session.get("Status"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
