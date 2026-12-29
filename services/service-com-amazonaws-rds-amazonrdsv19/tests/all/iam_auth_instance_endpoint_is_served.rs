// SPDX-License-Identifier: CC0-1.0

//! The endpoint a DB instance with IAM DATABASE AUTHENTICATION enabled publishes, and the
//! authentication token that is admitted on it.
//!
//! The rule under test: **for a DB instance whose engine wire this emulator serves,
//! `Endpoint$Address` ("Specifies the DNS address of the DB instance") and `Endpoint$Port`
//! ("Specifies the port that the database engine is listening on") name the socket this
//! emulator itself answers that wire on — the listener it opened for that instance — and never
//! a host in a zone AWS serves; so a client holding nothing but the published pair resolves it,
//! dials it, and is admitted there by an `rds-db` `connect` token signed over exactly that
//! pair, while a token signed over the DNS name Amazon RDS would give the endpoint is admitted
//! nowhere.**
//!
//! Why the two halves belong in one suite: a token is signed OVER the published pair, so the
//! published value is both the connect target and part of the credential. An endpoint published
//! as `<identifier>.<label>.<region>.rds.amazonaws.com` resolves to nothing on the machine a
//! client of this emulator runs on — or to Amazon's production endpoint — so a client that reads
//! the endpoint and signs a token for it cannot reach the engine at all, and nothing about IAM
//! database authentication can be exercised from a Lambda function or any other client.
//!
//! The rows span what the rule generalises over: every engine this emulator serves a native wire
//! for that supports IAM database authentication (`SupportsIAMDatabaseAuthentication`: the
//! PostgreSQL, MySQL and MariaDB engines), which is both wires and, on the MySQL wire, both
//! engine families — with the engine half of the decision taken each way that wire takes it
//! (membership of `rds_iam` on PostgreSQL, the account's authentication plugin on MySQL).
//!
//! The siblings hold the halves apart: `iam_auth_token_published_endpoint` pins the identity
//! between the published pair and the token's SCOPE and leaves the FORM of the published address
//! to its own suite, which this one is; `minted_instance_endpoints_are_dialable` and
//! `published_endpoint_against_the_reached_address` pin that form for served engines without a
//! credential in play; and `unserved_instance_endpoint_is_an_own_address` is the contrast for an
//! engine no wire is served for, which keeps the AWS DNS form because there is no local plane to
//! lead a client to. The harness — the awsQuery calls, the wire clients and the token — is this
//! test target's own.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::SystemTime;

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{
    available_instance, endpoint_of, mysql_login, postgres_login, wire_login, Refusal, Session,
    Transport, Wire, DATABASE,
};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text, REGION};
use crate::engine_role_grants::auth_token;

/// The database user every token below is minted for.
const IAM_USER: &str = "iamuser";

/// How long a token states it is usable for, which is the lifetime the SDKs presign one with.
const TOKEN_LIFETIME: u64 = 900;

/// One engine of the table: the wire its instances speak, and the identifier the instance of
/// that engine is created under.
struct EngineRow {
    case: &'static str,
    engine: &'static str,
    wire: Wire,
    identifier: &'static str,
}

/// The engines under test: those this emulator serves a native wire for whose
/// `SupportsIAMDatabaseAuthentication` is true.
const ENGINES: &[EngineRow] = &[
    EngineRow {
        case: "the PostgreSQL wire",
        engine: "postgres",
        wire: Wire::Postgres,
        identifier: "emu-iamserved-postgres",
    },
    EngineRow {
        case: "the MySQL wire",
        engine: "mysql",
        wire: Wire::MySql,
        identifier: "emu-iamserved-mysql",
    },
    EngineRow {
        case: "the MySQL wire of the MariaDB engine",
        engine: "mariadb",
        wire: Wire::MySql,
        identifier: "emu-iamserved-mariadb",
    },
];

/// The host and port of the listener this emulator opened for the DB instance `identifier`,
/// read from this service's own store — the socket the published pair has to name.
fn listener_address(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    identifier: &str,
) -> (String, u16) {
    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    let endpoint = store
        .engine_endpoint(&(REGION.to_string(), identifier.to_string()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the DB instance must have opened an engine endpoint")
        });
    let port = u16::try_from(endpoint.endpoint.port).unwrap_or_else(|_| {
        panic!(
            "case {case:?}: the listener answers on a port number, got {}",
            endpoint.endpoint.port
        )
    });
    (endpoint.endpoint.host.clone(), port)
}

/// Enable the database user `user` for token authentication, the way the wire under the
/// endpoint takes it: membership of `rds_iam` on the PostgreSQL wire, the IAM authentication
/// plugin on the MySQL one.
async fn enable_for_token_authentication(case: &str, session: &mut Session, wire: Wire) {
    match wire {
        Wire::Postgres => {
            session
                .run(case, &format!("CREATE USER {IAM_USER} WITH LOGIN"))
                .await;
            session
                .run(case, &format!("GRANT rds_iam TO {IAM_USER}"))
                .await;
        }
        Wire::MySql => {
            session
                .run(
                    case,
                    &format!(
                        "CREATE USER '{IAM_USER}'@'%' IDENTIFIED WITH AWSAuthenticationPlugin \
                         AS 'RDS'"
                    ),
                )
                .await;
            session
                .run(case, &format!("GRANT SELECT ON *.* TO '{IAM_USER}'@'%'"))
                .await;
        }
    }
}

/// Open a session on `address:port` presenting `token` as the password for [`IAM_USER`].
///
/// Encrypted on either wire: a connection carrying an authentication token is a TLS connection
/// (Amazon RDS User Guide, IAM database authentication), which on the PostgreSQL wire is what
/// the endpoint requires of every session and on the MySQL one is what the handshake asks for
/// the token inside.
async fn token_login(
    wire: Wire,
    address: &str,
    port: u16,
    token: &str,
) -> Result<Session, Refusal> {
    match wire {
        Wire::Postgres => postgres_login(
            address,
            port,
            Transport::Tls,
            IAM_USER,
            token,
            Some(DATABASE),
        )
        .await
        .map(|session| Session::Postgres(Box::new(session))),
        Wire::MySql => mysql_login(
            address,
            port,
            Transport::Tls,
            IAM_USER,
            token,
            Some(DATABASE),
        )
        .await
        .map(|session| Session::MySql(Box::new(session))),
    }
}

/// The statement each wire answers the session's own identity with, and the spelling that wire
/// writes [`IAM_USER`] in.
fn identity(wire: Wire) -> (&'static str, String) {
    match wire {
        Wire::Postgres => ("SELECT current_user", IAM_USER.to_string()),
        // A MySQL account is a user name and the host pattern it was created with.
        Wire::MySql => ("SELECT CURRENT_USER()", format!("{IAM_USER}@%")),
    }
}

/// The code each wire refuses a login with when the credential presented does not admit the
/// user: PostgreSQL's invalid-authorization class, MySQL's access-denied error.
fn refusal_code(wire: Wire) -> &'static str {
    match wire {
        Wire::Postgres => "28000",
        Wire::MySql => "1045",
    }
}

/// The endpoint `DescribeDBInstances` publishes for `identifier`, with the value of
/// `IAMDatabaseAuthenticationEnabled` beside it — what AWS's documented recipe reads before it
/// mints a token.
async fn published_endpoint(
    router: &MultiServiceRouter,
    identifier: &str,
) -> (String, u16, String) {
    let described = expect_ok(
        identifier,
        call(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier)],
        )
        .await,
    );
    let (address, port) = endpoint_of(&described);
    (
        address,
        port,
        text(&described, "IAMDatabaseAuthenticationEnabled"),
    )
}

/// RULE: see the module docs — the endpoint an IAM-authenticated DB instance publishes is the
/// socket this emulator answers its engine wire on, and the token signed over that published
/// pair is what is admitted there.
#[tokio::test]
async fn an_iam_auth_instance_publishes_the_socket_its_engine_wire_is_served_on() {
    let (router, engine) = emulator_with_engine();
    for row in ENGINES {
        let case = row.case;
        let (address, port) = available_instance(
            &router,
            row.identifier,
            row.engine,
            &[("EnableIAMDatabaseAuthentication", "true".to_string())],
        )
        .await;

        // AWS's documented sequence starts here: read the endpoint and the IAM-auth flag out of
        // a describe, and mint a token for exactly that pair.
        let (described_address, described_port, iam_enabled) =
            published_endpoint(&router, row.identifier).await;
        assert_eq!(
            (described_address.as_str(), described_port),
            (address.as_str(), port),
            "case {case:?}: every read must publish the one endpoint of the instance, got \
             {described_address:?}:{described_port}"
        );
        assert_eq!(
            iam_enabled, "true",
            "case {case:?}: the instance must report IAM database authentication on, got \
             {iam_enabled:?}"
        );

        // The published host names the interface the core bound its listeners on, and no host
        // in a zone AWS serves — which resolves nowhere near this process.
        assert!(
            service_common::data_plane_addressing::names_the_loopback_interface(&address),
            "case {case:?}: <Endpoint$Address> must name the interface the core bound its \
             listeners on, got {address:?}"
        );
        for aws_zone in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
            assert!(
                !address.ends_with(aws_zone),
                "case {case:?}: <Endpoint$Address> names no host in a zone AWS serves \
                 ({aws_zone}), got {address:?}"
            );
        }

        // And the pair names THIS instance's own listener: the published port is the one that
        // listener was assigned, and the published host resolves to the address it is bound on.
        let (listener_host, listener_port) = listener_address(&engine, case, row.identifier);
        assert_eq!(
            port, listener_port,
            "case {case:?}: <Endpoint$Port> must be the port the instance's own listener \
             answers on ({listener_port}), got {port}"
        );
        let bound: IpAddr = listener_host
            .trim_matches(['[', ']'])
            .parse()
            .unwrap_or_else(|_| {
                panic!("case {case:?}: the listener is bound on an address, got {listener_host:?}")
            });
        let resolved: Vec<SocketAddr> = tokio::net::lookup_host((address.as_str(), port))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: <Endpoint$Address> {address:?} must resolve, got {error}")
            })
            .collect();
        assert!(
            resolved.contains(&SocketAddr::new(bound, port)),
            "case {case:?}: <Endpoint$Address> must lead to the address this instance's own \
             listener is bound on ({bound}), got {resolved:?} for {address:?}"
        );

        // The engine half of the decision, taken through a session on the published pair.
        let mut master = wire_login(case, row.wire, &address, port, DATABASE).await;
        enable_for_token_authentication(case, &mut master, row.wire).await;

        // The token a client mints is scoped to the pair the describe published.
        let now = SystemTime::now();
        let token = auth_token(&address, port, IAM_USER, REGION, now, TOKEN_LIFETIME);
        let prefix = format!("{address}:{port}/");
        assert!(
            token.starts_with(&prefix),
            "case {case:?}: the token must be scoped to the published endpoint {prefix:?}, it \
             begins {:?}",
            &token[..prefix.len().min(token.len())]
        );

        // And that token authenticates on the very endpoint it names, dialled as a client
        // dials it.
        let mut session = token_login(row.wire, &address, port, &token)
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: a token minted for the published endpoint must authenticate \
                     on it, got {refusal:?}"
                )
            });
        let (statement, expected) = identity(row.wire);
        let held = session.value(case, statement).await;
        assert_eq!(
            held, expected,
            "case {case:?}: the session must hold the identity the token named, got {held:?}"
        );

        // What no endpoint of this emulator admits: a token scoped to the DNS name Amazon RDS
        // gives this instance's endpoint — the name a client cannot reach the engine at, and so
        // no scope any session of it was opened under.
        let aws_dns_form = format!("{}.abcdefghijkl.{REGION}.rds.amazonaws.com", row.identifier);
        let elsewhere = auth_token(&aws_dns_form, port, IAM_USER, REGION, now, TOKEN_LIFETIME);
        let refusal = token_login(row.wire, &address, port, &elsewhere)
            .await
            .err()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a token scoped to {aws_dns_form:?} must be refused on the \
                     endpoint it was presented to"
                )
            });
        assert_eq!(
            refusal.code,
            refusal_code(row.wire),
            "case {case:?}: expected the refusal of the authentication method this database \
             user logs in by, got {refusal:?}"
        );
    }
}
