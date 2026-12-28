// SPDX-License-Identifier: CC0-1.0

//! The `clusterVpcEndpoint` of `GetVpcEndpointServiceName`, end to end over the wire.
//!
//! The RULE under test: the VPC connection endpoint a read reports is a name of THAT CLUSTER's
//! own — its 26-character identifier as the leading DNS label, then the `dsql-` label of its
//! endpoint service and its Region — composed in the zone this emulator answers in, and the
//! cluster's own data plane answers at that name on the database port. The member is an address
//! a client resolves and then DIALS for one cluster: it keys connection configuration by it,
//! presigns an auth token against it and routes by it, so one address shared by every cluster
//! of a deployment tells no two clusters apart. The zone is this deployment's and never one
//! Amazon Web Services serves — a name composed under the zone RFC 6761 reserves for the
//! loopback interface resolves to the interface the core binds every listener on
//! (`service_common::data_plane_addressing::names_the_loopback_interface`), which is what leads
//! a client that resolves the value back to this process.
//!
//! The sibling suite `tests/all/vpc_endpoint_service_name.rs` asserts the operation's whole
//! contract at the one base the harness serves by default. What these cases add is twofold:
//! the reported name is the cluster's own at every base the emulator can be served at, and a
//! client takes the reported name, dials it and runs SQL on the cluster it asked about — the
//! end-to-end proof that the announced address leads to the plane this emulator serves that
//! cluster at, both on the port the core assigned and on the database port a client completes
//! a published hostname with.
//!
//! `ClusterVpcEndpoint` admits a HOSTNAME and nothing else (`^[a-zA-Z0-9.-]+$`), so the
//! member carries no port: the cases below take the cluster's port from the store, which is
//! the only place this emulator can report the port the core assigned, exactly as
//! `cluster_data_plane_session` does.
//!
//! Every control-plane call goes the whole way round — `MultiServiceRouter::dispatch` with a
//! signed-looking restJson1 request — through the `Dsql` harness in `tests/all/harness.rs`,
//! so the route, the `@httpLabel` binding, the boundary constraint check and the handler all
//! run the way a client runs them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_common::data_plane_addressing::{
    names_the_loopback_interface, AWS_ENDPOINT_DNS_SUFFIXES, LOOPBACK_ZONE,
};
use service_common::dialable_data_planes::DialablePlanes;
use service_com_amazonaws_dsql_dsql::state::cluster_data_plane::CLUSTER_DATABASE_PORT;

use crate::cluster_data_plane_session::{
    auth_token, login, login_at, login_over, Cluster, Transport, ADMIN_USER, CLUSTER_DATABASE,
    POLL_INTERVAL, SETTLE_DEADLINE,
};
use crate::harness::{
    is_cluster_id, is_cluster_vpc_endpoint, reported_endpoint_service_suffix, Answer, Dsql,
};

/// The bases this emulator can be served at, the host it announces a cluster's own data-plane
/// endpoint at when it is served there, and the zone it composes a cluster's VPC connection
/// name in ([`crate::harness::Dsql::served_at`]). Hand-written from
/// `service_common::data_plane_addressing`'s published rules: `announced_dns_host` answers the
/// host of the served authority without its port, with the zone RFC 6761 reserves for the
/// loopback interface (`LOOPBACK_ZONE`) standing in wherever that authority names no host a
/// client can dial a name at; `announced_zone_of_authority` answers that host's own zone, and
/// the loopback zone wherever the host is an address literal, names no labels, or is one Amazon
/// Web Services publishes its own endpoints at.
///
/// The rows span the forms that base takes: a loopback literal with a port (the form a bind
/// address is written in), the loopback NAME with another port, a dotted name with a port, a
/// single-label name with no port, a routable address, a bracketed IPv6 literal, the base of
/// an emulator served on no port at all, and a base in a zone Amazon Web Services serves.
const SERVED_BASES: &[(&str, &str, &str, &str)] = &[
    (
        "a loopback literal",
        "https://127.0.0.1:9297",
        "127.0.0.1",
        LOOPBACK_ZONE,
    ),
    (
        "the loopback name",
        "https://localhost:39355",
        "localhost",
        LOOPBACK_ZONE,
    ),
    (
        "a dotted name",
        "https://emulator.test:39355",
        "emulator.test",
        "emulator.test",
    ),
    (
        "a single-label name",
        "https://emulator-host",
        "emulator-host",
        "emulator-host",
    ),
    (
        "a routable address",
        "https://198.51.100.7:8443",
        "198.51.100.7",
        LOOPBACK_ZONE,
    ),
    (
        "a bracketed IPv6 literal",
        "https://[::1]:8443",
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
    (
        "an emulator served on no port",
        ::smithy_server_runtime::UNSERVED_URL_BASE,
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
    (
        "a base in a zone Amazon Web Services serves",
        "https://dsql.us-west-2.on.aws",
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
];

/// The Regions the rule is exercised in: the ids differ in length, in their number of
/// hyphens and in their prefix, so no case depends on one Region.
const REGIONS: &[&str] = &["us-east-1", "eu-west-1", "ap-southeast-2", "us-gov-west-1"];

/// How long an auth token a case mints is signed for: long enough that no case depends on
/// how fast the host runs.
const TOKEN_LIFETIME: Duration = Duration::from_secs(900);

/// Where the core bound the cluster `identifier`'s own PostgreSQL listener, read out of the
/// store the control plane holds the plane on — the only place this emulator can be asked
/// where it is ACTUALLY answering a cluster.
fn listener_address(engine: &Arc<engine::InMemoryEngine>, identifier: &str) -> (String, u16) {
    let state = service_com_amazonaws_dsql_dsql::state::service_state(&**engine)
        .expect("the shared engine vends this service's store");
    let held = state.lock();
    let plane = held
        .cluster_planes
        .get(identifier)
        .unwrap_or_else(|| panic!("the cluster {identifier:?} must have an open data plane"));
    let served = plane.served_endpoint();
    (
        served.address.clone(),
        u16::try_from(served.port).expect("a listener port fits"),
    )
}

/// `GET /clusters/{identifier}/vpc-endpoint-service-name` for `identifier`, answered whole so
/// a case can read the two members of ONE reply against each other.
async fn vpc_endpoint_reply(dsql: &Dsql, case: &str, identifier: &str) -> Answer {
    let answered = dsql
        .call(
            "GET",
            &format!("/clusters/{identifier}/vpc-endpoint-service-name"),
            None,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: GetVpcEndpointServiceName must answer 200, got {} {:?}",
        answered.status, answered.body
    );
    answered
}

/// The `clusterVpcEndpoint` of that reply.
async fn reported_vpc_endpoint(dsql: &Dsql, case: &str, identifier: &str) -> String {
    vpc_endpoint_reply(dsql, case, identifier)
        .await
        .str("clusterVpcEndpoint")
}

/// RULE: the reported VPC connection endpoint is a name of the CLUSTER's own — its identifier
/// as the leading DNS label, then its endpoint service's `dsql-` label and its Region — in the
/// zone this emulator answers in, whatever base it is served at, so two clusters of one
/// deployment are two addresses and a client that resolves either reaches this process.
#[tokio::test]
async fn the_vpc_endpoint_is_a_name_of_the_cluster() {
    for &(base_case, base, announced, zone) in SERVED_BASES {
        // Two Regions per base: where this process answers is a property of the PROCESS, so
        // the zone follows the base and the Region labels follow the cluster.
        for region in ["us-east-1", "eu-west-1"] {
            let case = format!("{base_case} ({base}) in {region}");
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let dsql = Dsql::sharing_at(&engine, region, base);

            // Two clusters per case: each is reported under a name of its own.
            let mut announced_hosts: Vec<(String, String)> = Vec::new();
            for which in ["the first cluster", "the second cluster"] {
                let case = format!("{case} / {which}");
                let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: CreateCluster must answer 200, got {} {:?}",
                    created.status, created.body
                );
                let identifier = created.str("identifier");
                assert!(
                    is_cluster_id(&identifier),
                    "case {case:?}: CreateCluster must mint a ClusterId, got {identifier:?}"
                );

                let answered = vpc_endpoint_reply(&dsql, &case, &identifier).await;
                let reported = answered.str("clusterVpcEndpoint");
                // The name is composed from the cluster's own identifier, the endpoint
                // service named beside it in this very reply, and the cluster's Region.
                let suffix =
                    reported_endpoint_service_suffix(&answered.str("serviceName"));
                let expected = format!("{identifier}.dsql-{suffix}.{region}.{zone}");
                assert_eq!(
                    reported, expected,
                    "case {case:?}: clusterVpcEndpoint must be this cluster's own name \
                     ({expected:?}), got {reported:?}"
                );
                assert!(
                    reported.starts_with(&format!("{identifier}.")),
                    "case {case:?}: the leading label of clusterVpcEndpoint must be the \
                     cluster's identifier ({identifier:?}), got {reported:?}"
                );
                assert!(
                    is_cluster_vpc_endpoint(&reported),
                    "case {case:?}: clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got \
                     {reported:?}"
                );
                for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
                    assert!(
                        !reported.ends_with(suffix),
                        "case {case:?}: clusterVpcEndpoint must name no endpoint of Amazon \
                         Web Services' own ({suffix}), got {reported:?}"
                    );
                }
                let (bound_host, _) = listener_address(&engine, &identifier);
                if zone == LOOPBACK_ZONE {
                    assert!(
                        names_the_loopback_interface(&reported)
                            && names_the_loopback_interface(&bound_host),
                        "case {case:?}: the announced name {reported:?} must resolve to the \
                         interface the core bound this cluster's listener on ({bound_host:?})"
                    );
                }

                // The round trip: the cluster the reply is about is the one the control
                // plane holds, and its own data-plane endpoint is the host this process is
                // reached at — the host the per-cluster name stands under.
                let read_back = dsql.get(&identifier).await;
                assert_eq!(
                    read_back.str("identifier"),
                    identifier,
                    "case {case:?}: GetCluster must report the cluster the reply is about, \
                     got {:?}",
                    read_back.str("identifier")
                );
                assert_eq!(
                    read_back.str("endpoint"),
                    announced,
                    "case {case:?}: the cluster's data-plane endpoint must be the host this \
                     emulator is served at, got {:?}",
                    read_back.str("endpoint")
                );
                assert!(
                    reported.ends_with(&format!(".{zone}")),
                    "case {case:?}: clusterVpcEndpoint must stand in the zone this emulator \
                     announces names in ({zone}), got {reported:?}"
                );
                announced_hosts.push((identifier, reported));
            }

            for (index, (identifier, host)) in announced_hosts.iter().enumerate() {
                for (other_identifier, other_host) in announced_hosts.iter().skip(index + 1) {
                    assert_ne!(
                        host, other_host,
                        "case {case:?}: the clusters {identifier:?} and {other_identifier:?} \
                         must be announced at two names, got {host:?} twice"
                    );
                }
            }
        }
    }
}

/// RULE (invariant): the announced name is the CLUSTER's own and the zone is where this
/// PROCESS answers, so neither moves with the call — two reads of one cluster report one name,
/// and a read signed for another Region reports that same name, in the cluster's own Region.
#[tokio::test]
async fn two_reads_of_one_cluster_report_one_vpc_endpoint() {
    for region in REGIONS {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let at_home = Dsql::sharing(&engine, region);
        let elsewhere = Dsql::sharing(&engine, "us-west-2");
        for which in ["the first cluster", "the second cluster"] {
            let case = format!("{which} in {region}");
            let identifier = at_home.create_settled().await;
            // The harness serves this emulator on no endpoint of its own, so the zone the
            // cluster's name stands in is the one the loopback interface its listeners are
            // bound on owns, and the labels in front of it are the cluster's own.
            let answered = vpc_endpoint_reply(&at_home, &case, &identifier).await;
            let suffix = reported_endpoint_service_suffix(&answered.str("serviceName"));
            let expected = format!("{identifier}.dsql-{suffix}.{region}.{LOOPBACK_ZONE}");
            let first = answered.str("clusterVpcEndpoint");
            let second = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let read_elsewhere = reported_vpc_endpoint(&elsewhere, &case, &identifier).await;
            for (reading, reported) in [
                ("the first read", &first),
                ("the second read", &second),
                ("a read signed for another Region", &read_elsewhere),
            ] {
                assert_eq!(
                    reported, &expected,
                    "case {case:?}: {reading} must report this cluster's own name \
                     ({expected:?}), got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the announced host leads to the plane this emulator serves that cluster at — a
/// client that takes `clusterVpcEndpoint`, resolves it and connects opens a PostgreSQL
/// session on that cluster and runs statements against that cluster's own storage.
///
/// The rows span how such a client opens the connection — in the clear, and with the wire's
/// own in-band TLS upgrade on the same port, the two a stock libpq client uses — and which of
/// the cluster's two announced hosts it presigned its auth token against, because a client
/// presigns against the host it is about to dial.
#[tokio::test]
async fn a_client_dialling_the_published_vpc_endpoint_reaches_the_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "the published VPC endpoint",
        &cluster.identifier,
    )
    .await;
    assert!(
        is_cluster_vpc_endpoint(&published),
        "clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got {published:?}"
    );
    assert!(
        published.starts_with(&format!("{}.", cluster.identifier))
            && published.ends_with(&format!(".{endpoint}")),
        "clusterVpcEndpoint must be this cluster's own name under the host its endpoint \
         names ({endpoint:?}), got {published:?}"
    );

    for (case, transport, signed_for) in [
        (
            "a session in the clear",
            Transport::Plaintext,
            endpoint.as_str(),
        ),
        ("TLS negotiated in band", Transport::Tls, endpoint.as_str()),
        (
            "a token presigned for the published name",
            Transport::Tls,
            published.as_str(),
        ),
    ] {
        // The credential is the one a client presigns for the host it dials, which is one
        // of the two addresses this cluster is announced at.
        let token = auth_token(
            "DbConnectAdmin",
            signed_for,
            SystemTime::now(),
            TOKEN_LIFETIME,
        );
        let mut session = login_at(
            case,
            &published,
            port,
            transport,
            ADMIN_USER,
            &token,
            Some(CLUSTER_DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {case}: the published endpoint {published} must open a session, got \
                 {refusal:?}"
            )
        });

        for (statement, expected) in [
            ("SELECT current_user", ADMIN_USER),
            ("SELECT current_database()", CLUSTER_DATABASE),
            ("SELECT 1", "1"),
        ] {
            let answered = session.query(statement).await.unwrap_or_else(|refusal| {
                panic!("case {case}: {statement} must run, got {refusal:?}")
            });
            assert_eq!(
                answered.only(),
                Some(expected),
                "case {case}: {statement} must answer {expected:?}, got {:?}",
                answered.only()
            );
        }
    }
}

/// RULE: the published VPC connection endpoint and the cluster's own data-plane endpoint both
/// lead to ONE cluster's plane, so a row written over a session opened on the published VPC
/// endpoint is read back by a session opened on the cluster's own endpoint.
#[tokio::test]
async fn the_published_vpc_endpoint_and_the_clusters_endpoint_reach_one_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "one cluster at two addresses",
        &cluster.identifier,
    )
    .await;

    let token = auth_token(
        "DbConnectAdmin",
        &endpoint,
        SystemTime::now(),
        TOKEN_LIFETIME,
    );
    let mut over_vpc = login_at(
        "the published VPC endpoint",
        &published,
        port,
        Transport::Tls,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the published endpoint {published} must open a session, got {refusal:?}")
    });
    for statement in [
        "CREATE TABLE vpc_arrivals (id INTEGER PRIMARY KEY, note TEXT)",
        "INSERT INTO vpc_arrivals (id, note) VALUES (1, 'over the vpc endpoint')",
    ] {
        over_vpc
            .query(statement)
            .await
            .unwrap_or_else(|refusal| panic!("{statement} must run, got {refusal:?}"));
    }

    let mut over_endpoint = login(
        "the cluster's own endpoint",
        port,
        Transport::Plaintext,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the cluster's own endpoint must open a session, got {refusal:?}")
    });
    let read_back = over_endpoint
        .query("SELECT note FROM vpc_arrivals WHERE id = 1")
        .await
        .unwrap_or_else(|refusal| panic!("the row must read back, got {refusal:?}"));
    assert_eq!(
        read_back.only(),
        Some("over the vpc endpoint"),
        "a row written over the published VPC endpoint must be the same cluster's row, got \
         {:?}",
        read_back.only()
    );
    over_endpoint
        .query("DROP TABLE vpc_arrivals")
        .await
        .unwrap_or_else(|refusal| panic!("DROP TABLE must run, got {refusal:?}"));
}

/// RULE: the announced name is the cluster's own and the zone is where this process answers,
/// so it does not depend on the status the clock has the cluster in — a caller that reads it
/// while the cluster is still coming up is handed the name it is handed once the cluster is up.
#[tokio::test]
async fn the_endpoint_is_the_same_host_while_the_cluster_comes_up() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, "us-east-1");
    let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must answer 200, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    let answered = vpc_endpoint_reply(&dsql, "CREATING", &identifier).await;
    let suffix = reported_endpoint_service_suffix(&answered.str("serviceName"));
    let while_creating = answered.str("clusterVpcEndpoint");

    // Wait for the CONDITION — the status the clock owes — rather than for a clock, on the
    // deadline and interval `cluster_data_plane_session` waits for a cluster's status on.
    let deadline = SystemTime::now() + SETTLE_DEADLINE;
    loop {
        let read = dsql.get(&identifier).await;
        if read.status == 200 && read.str("status") == "ACTIVE" {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "the cluster {identifier:?} must reach ACTIVE, last read {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let when_active = reported_vpc_endpoint(&dsql, "ACTIVE", &identifier).await;
    let expected = format!("{identifier}.dsql-{suffix}.us-east-1.{LOOPBACK_ZONE}");
    for (case, reported) in [("CREATING", &while_creating), ("ACTIVE", &when_active)] {
        assert_eq!(
            reported, &expected,
            "case {case:?}: clusterVpcEndpoint must be this cluster's own name \
             ({expected:?}), got {reported:?}"
        );
    }
}

/// RULE: the name the control plane published for a cluster is an address this emulator
/// ANSWERS that cluster's plane at on the database port — a client of this emulator that
/// takes `clusterVpcEndpoint` and opens a connection to it on PostgreSQL's port is served by
/// that cluster's own wire, and by no other cluster's.
///
/// `Endpoint` and `ClusterVpcEndpoint` carry no port (`^[a-zA-Z0-9.-]+$` admits no `:`), so
/// the port a client completes a published hostname with is the engine's own
/// ([`CLUSTER_DATABASE_PORT`]). The rows span two clusters of one deployment, each asked for
/// by its own published name, so an address one cluster answers at is never another's.
#[tokio::test]
async fn the_published_name_answers_the_cluster_on_the_database_port() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, "us-east-1");
    let planes = DialablePlanes::of(&*engine).expect("the shared engine vends the register");

    let mut clusters: Vec<(String, String)> = Vec::new();
    for which in ["the first cluster", "the second cluster"] {
        let identifier = dsql.create_settled().await;
        let published = reported_vpc_endpoint(&dsql, which, &identifier).await;
        clusters.push((identifier, published));
    }

    for (index, (case, (identifier, published))) in ["the first cluster", "the second cluster"]
        .into_iter()
        .zip(clusters.iter())
        .enumerate()
    {
        let dialed = planes
            .dialable(published, CLUSTER_DATABASE_PORT)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: {published}:{CLUSTER_DATABASE_PORT} must be an address this \
                     emulator answers at"
                )
            });
        assert_eq!(
            dialed.authority,
            format!("{published}:{CLUSTER_DATABASE_PORT}"),
            "case {case}: the address answered must be the published name on the database \
             port, got {:?}",
            dialed.authority
        );
        let conn = dialed
            .plane
            .dial(None)
            .await
            .unwrap_or_else(|error| panic!("case {case}: the plane must accept a connection, got {error}"));
        // The credential is the one a client presigns for the cluster's own announced
        // data-plane endpoint, which is what the token names.
        let token = auth_token(
            "DbConnectAdmin",
            &dsql.get(identifier).await.str("endpoint"),
            SystemTime::now(),
            TOKEN_LIFETIME,
        );
        let mut session = login_over(
            case,
            Box::new(conn),
            Transport::Plaintext,
            ADMIN_USER,
            &token,
            Some(CLUSTER_DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case}: {published} must open a session, got {refusal:?}")
        });
        // WHICH cluster answered: a table of this case's own exists on the storage behind this
        // cluster's address and on no other's. The name is the case's index rather than a cut of
        // the identifier, whose leading symbols are a timestamp two clusters minted together
        // share.
        let table = format!("own_cluster_{index}");
        for statement in [
            format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY)"),
            format!("INSERT INTO {table} (id) VALUES (1)"),
        ] {
            session
                .query(&statement)
                .await
                .unwrap_or_else(|refusal| panic!("case {case}: {statement} must run, got {refusal:?}"));
        }
        for (other_identifier, other_published) in clusters.iter() {
            if other_identifier == identifier {
                continue;
            }
            let other = planes
                .dialable(other_published, CLUSTER_DATABASE_PORT)
                .unwrap_or_else(|| panic!("case {case}: {other_published} must answer too"));
            assert_ne!(
                other.authority, dialed.authority,
                "case {case}: two clusters must answer at two addresses, both got {:?}",
                dialed.authority
            );
            let conn = other.plane.dial(None).await.unwrap_or_else(|error| {
                panic!("case {case}: the other plane must accept a connection, got {error}")
            });
            let token = auth_token(
                "DbConnectAdmin",
                &dsql.get(other_identifier).await.str("endpoint"),
                SystemTime::now(),
                TOKEN_LIFETIME,
            );
            let mut elsewhere = login_over(
                case,
                Box::new(conn),
                Transport::Plaintext,
                ADMIN_USER,
                &token,
                Some(CLUSTER_DATABASE),
            )
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case}: {other_published} must open a session, got {refusal:?}")
            });
            let answered = elsewhere.query(&format!("SELECT id FROM {table}")).await;
            assert!(
                answered.is_err(),
                "case {case}: {other_published} must reach another cluster, whose storage \
                 holds no {table}, got {answered:?}"
            );
        }
    }
}
