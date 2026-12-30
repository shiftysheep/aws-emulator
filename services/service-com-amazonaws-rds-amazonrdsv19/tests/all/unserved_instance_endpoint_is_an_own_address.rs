// SPDX-License-Identifier: CC0-1.0

//! WHAT a DB instance whose engine this emulator serves NO data plane for publishes in
//! `Endpoint`.
//!
//! The RULE under test: **`Endpoint$Address` is "the DNS address of the DB instance" and
//! `Endpoint$Port` "the port that the database engine is listening on" — the one address a
//! client resolves and then DIALS — so what an instance publishes is an address this emulator
//! itself answers at: the socket opened for the instance's own engine where one was opened,
//! and otherwise the host and port the request that created it reached this emulator at. A
//! name under the engine's AWS endpoint domain is published only by an instance created
//! through a call that reached this emulator at no address of its own at all, where there is
//! nothing else to publish; the pair is stored at create, so every later read reports the very
//! same host and port.**
//!
//! Why: a client that resolves `<identifier>.<label>.<region>.rds.amazonaws.com` from its own
//! machine reaches nothing of this emulator — or reaches Amazon's production endpoint — so
//! such a name is no endpoint at all for an emulated instance, exactly as this service's
//! served-engine instances already publish their listener's own address.
//!
//! The rows span what the rule generalises over: the engine families this emulator runs no
//! engine for (both Oracle container-database engines, a single-tenant Oracle engine, SQL
//! Server and Db2 — each with its own documented default port) crossed with the address the
//! create reached this emulator at (a loopback authority with a port, the loopback by name, an
//! authority naming no port, and this service's own AWS host, which is no address of this
//! process). The engines whose wire this emulator DOES serve are the sibling suite
//! `published_endpoint_against_the_reached_address`'s rows and are not restated here.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::endpoint_of;
use crate::db_instances::{call_addressed_to, emulator, expect_ok, text, AWS_ENDPOINT, REGION};

/// The instance class every DB instance below runs on, which no endpoint is read from.
const INSTANCE_CLASS: &str = "db.m5.large";

/// The AWS DNS domain Amazon RDS publishes a DB instance's endpoint name under — the suffix
/// the value under test must NOT carry for an instance this emulator holds an address for.
const AWS_ENDPOINT_DOMAIN: &str = ".rds.amazonaws.com";

/// One engine this emulator runs no engine for, with the port its family is configured on when
/// a create names none (`CreateDBInstance$Port`: Oracle 1521, Db2 50000). The SQL Server
/// engines are not among them: their endpoint is a listener this emulator answers the engine's
/// own protocol on ([`crate::sqlserver_instance_tds_session`]), so such an instance publishes
/// that socket's address rather than the address its create was reached at.
struct UnservedEngine {
    engine: &'static str,
    default_port: u16,
}

/// The engine families under test.
const ENGINES: &[UnservedEngine] = &[
    UnservedEngine { engine: "oracle-ee-cdb", default_port: 1521 },
    UnservedEngine { engine: "oracle-se2-cdb", default_port: 1521 },
    UnservedEngine { engine: "oracle-se2", default_port: 1521 },
    UnservedEngine { engine: "oracle-ee", default_port: 1521 },
    UnservedEngine { engine: "db2-se", default_port: 50_000 },
];

/// One address a create can arrive at: the endpoint the client is configured with, and the
/// `host:port` of this emulator that address names — `None` for an address that is no address
/// of this process, where the instance keeps the DNS form of its endpoint.
struct ReachedAt {
    case: &'static str,
    addressed_to: &'static str,
    published: Option<(&'static str, u16)>,
}

/// The addresses under test.
const REACHED: &[ReachedAt] = &[
    ReachedAt {
        case: "a create that reached a loopback address of this emulator",
        addressed_to: "https://127.0.0.1:9297/",
        published: Some(("127.0.0.1", 9297)),
    },
    ReachedAt {
        case: "a create that reached this emulator by the loopback name",
        addressed_to: "https://localhost:9297/",
        published: Some(("localhost", 9297)),
    },
    ReachedAt {
        // An `https` authority carrying no port is dialled at the default port of its scheme.
        case: "a create reached at an authority naming no port",
        addressed_to: "https://127.0.0.1/",
        published: Some(("127.0.0.1", 443)),
    },
    ReachedAt {
        case: "a create addressed to this service's own AWS host",
        addressed_to: AWS_ENDPOINT,
        published: None,
    },
];

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Create one DB instance of `engine`, addressed where `reached` says, and answer the create's
/// envelope.
async fn create(
    router: &MultiServiceRouter,
    reached: &ReachedAt,
    engine: &str,
    identifier: &str,
) -> String {
    expect_ok(
        reached.case,
        call_addressed_to(
            router,
            reached.addressed_to,
            REGION,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => identifier,
                "Engine" => engine,
                "DBInstanceClass" => INSTANCE_CLASS,
                "AllocatedStorage" => 100,
            ],
        )
        .await,
    )
}

/// RULE: see the module docs — an instance this emulator serves no engine for publishes the
/// address this emulator was reached at, with that address's own port, and the AWS DNS form
/// only where this emulator holds no address of its own; a read reports the stored pair.
#[tokio::test]
async fn an_unserved_instance_publishes_the_address_this_emulator_was_reached_at() {
    let router = emulator();
    for reached in REACHED {
        for engine in ENGINES {
            let case = format!("{} on {}", reached.case, engine.engine);
            let identifier = format!(
                "emu-unserved-{}-{}",
                engine.engine.replace('-', ""),
                reached.addressed_to.replace([':', '/', '.', '[', ']'], "")
            );
            let created = create(&router, reached, engine.engine, &identifier).await;
            let (address, port) = endpoint_of(&created);
            match reached.published {
                Some((host, reached_port)) => {
                    assert_eq!(
                        (address.as_str(), port),
                        (host, reached_port),
                        "case {case:?}: expected the address this emulator was reached at, got \
                         {address:?}:{port}"
                    );
                    assert!(
                        !address.ends_with(AWS_ENDPOINT_DOMAIN),
                        "case {case:?}: a name under {AWS_ENDPOINT_DOMAIN} resolves to nothing \
                         here, got {address:?}"
                    );
                }
                None => {
                    assert!(
                        address.starts_with(&format!("{identifier}."))
                            && address.ends_with(&format!(".{REGION}{AWS_ENDPOINT_DOMAIN}")),
                        "case {case:?}: with no address of this emulator to publish, the DNS \
                         form Amazon RDS gives the endpoint is what is published, got \
                         {address:?}"
                    );
                    assert_eq!(
                        port, engine.default_port,
                        "case {case:?}: such an instance keeps the port its engine family is \
                         configured on, got {address:?}:{port}"
                    );
                }
            }

            // The pair is STORED, not recomposed: a client that reads the instance back is
            // handed what the create published, whatever address that read arrives at.
            for read_at in [reached.addressed_to, AWS_ENDPOINT] {
                let described = expect_ok(
                    &case,
                    call_addressed_to(
                        &router,
                        read_at,
                        REGION,
                        "DescribeDBInstances",
                        &params!["DBInstanceIdentifier" => identifier],
                    )
                    .await,
                );
                assert_eq!(
                    endpoint_of(&described),
                    (address.clone(), port),
                    "case {case:?}: a read addressed to {read_at} must report the pair the \
                     create published, got {}",
                    text(&described, "DBInstanceIdentifier")
                );
            }
        }
    }
}
