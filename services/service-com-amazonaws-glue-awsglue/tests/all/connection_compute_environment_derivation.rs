// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `Connection$CompatibleComputeEnvironments`, over EVERY connection type
//! the service serves.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: what a stored connection is compatible with is derived from that
//! connection's TYPE — the compute environments the catalog publishes that type's connector for
//! (`Capabilities$SupportedComputeEnvironments`, which `DescribeConnectionType` answers), with
//! the federated-catalog environment dropped where the type is published for another beside it,
//! because a federated catalog reaches such a source through the catalog federation registered
//! for it rather than through the connection, and kept where it is the only environment the
//! type is published for at all. So a connection NEVER reports an environment its own type's
//! connector was not published for, and never a list fixed independently of the type.
//!
//! What this suite adds to `crate::connection_created_state`, which pins the list a handful of
//! hand-written rows must report, is the COVERAGE: the derivation is asserted over the WHOLE
//! key space of `ConnectionInput$ConnectionType` — every value of the modelled `ConnectionType`
//! enum (`smithy_query(query="shape",shape="ConnectionType")`, read here as the generated
//! `CONNECTION_TYPE_VALUES`) and a custom type this account registered beside them, a set the
//! model cannot enumerate. A fixed superset, or any one type's list leaking into another's, is
//! visible nowhere else: it takes the sweep.
//!
//! The rows therefore differ along what the rule generalises over: the connector kind (an
//! Amazon Web Services service, a relational engine, a SaaS source read over REST, a record
//! stream, a VPC path, a table catalog, a view validation, a registered custom connector), how
//! many environments the type is published for, and whether the federated catalog is among
//! them, beside another or alone.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_namespace_absence::{registration, PREFIX};
use crate::wire::{call, emulator, ok, string_list};

/// The compute environment a FEDERATED CATALOG reaches a source from: one value of the modelled
/// `ComputeEnvironment` enum (`smithy_query(query="shape",shape="ComputeEnvironment")`), and
/// the one environment a connection does not carry the reachability of — a federated query
/// reaches the source through the federation registered for it.
const FEDERATED_CATALOG: &str = "ATHENA";

/// The compute environments `DescribeConnectionType` publishes for `connection_type`: the
/// service's own statement of where that type's connector is published.
async fn published_environments(
    router: &MultiServiceRouter,
    connection_type: &str,
) -> Vec<String> {
    let described = ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;
    let capabilities = described
        .get("Capabilities")
        .cloned()
        .unwrap_or_else(|| panic!("a described type publishes its capabilities, got {described}"));
    string_list(&capabilities, "SupportedComputeEnvironments")
}

/// Create one connection of `connection_type`, stating nothing but the type, and answer the
/// stored definition as `GetConnection` reports it — so what the read says about the compute
/// environments comes from the service and not from the create's own properties.
async fn create_and_read_back(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    connection_type: &str,
) -> Value {
    let (status, created) = call(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": connection_type,
                "ConnectionProperties": {},
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: a type the service serves is admitted by a create, got {status} with \
         {created}"
    );
    let answer = ok(router, "GetConnection", &json!({ "Name": name })).await;
    answer
        .get("Connection")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: GetConnection must report a Connection, got {answer}"))
}

/// The `CompatibleComputeEnvironments` a read reports, or `None` where it reports the member
/// not at all — which is what a type published for no environment leaves it with.
fn reported_environments(connection: &Value) -> Option<Vec<String>> {
    connection
        .get("CompatibleComputeEnvironments")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_array()
                .unwrap_or_else(|| {
                    panic!("CompatibleComputeEnvironments is a list, got {connection}")
                })
                .iter()
                .map(|entry| {
                    entry
                        .as_str()
                        .unwrap_or_else(|| panic!("a compute environment is a string, got {entry}"))
                        .to_string()
                })
                .collect()
        })
}

/// The list the rule derives from what the type publishes: those environments, with the
/// federated-catalog one dropped where another is published beside it and kept where it is the
/// only one published at all — and no list at all for a type published for none.
fn derived_from(published: &[String]) -> Option<Vec<String>> {
    if published.is_empty() {
        return None;
    }
    let beside_the_federation: Vec<String> = published
        .iter()
        .filter(|environment| *environment != FEDERATED_CATALOG)
        .cloned()
        .collect();
    match beside_the_federation.is_empty() {
        true => Some(published.to_vec()),
        false => Some(beside_the_federation),
    }
}

/// Assert the derivation for one connection type, and answer what that type publishes so the
/// sweep can check it covered every shape of published set.
async fn assert_derivation(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    connection_type: &str,
) -> Vec<String> {
    let published = published_environments(router, connection_type).await;
    let connection = create_and_read_back(router, case, name, connection_type).await;
    let reported = reported_environments(&connection);

    assert_eq!(
        reported,
        derived_from(&published),
        "case {case}: {connection_type} is published for {published:?}, so the connection must \
         report {:?}, got {reported:?}",
        derived_from(&published)
    );
    // The half of the rule a fixed superset breaks: nothing is reported that the TYPE's own
    // connector was not published for.
    for environment in reported.iter().flatten() {
        assert!(
            published.contains(environment),
            "case {case}: {environment:?} is reported for a {connection_type} connection but \
             {connection_type} is published only for {published:?}"
        );
    }
    published
}

/// The whole key space of `ConnectionInput$ConnectionType` is swept: every modelled type's
/// connection reports exactly the environments the rule derives from what that type publishes.
///
/// The sweep is checked to have exercised each shape of published set — the federated catalog
/// beside another environment (where it is dropped), the federated catalog alone (where it is
/// kept), and a single environment that is not the federated catalog — so no row of it can pass
/// vacuously.
#[tokio::test]
async fn every_connection_type_derives_its_own_compatible_compute_environments() {
    let router = emulator();

    let mut dropped_the_federation = 0usize;
    let mut kept_the_federation = 0usize;
    let mut single_runtime = 0usize;
    let mut distinct_lists: BTreeSet<Vec<String>> = BTreeSet::new();

    for connection_type in CONNECTION_TYPE_VALUES {
        let published = assert_derivation(
            &router,
            connection_type,
            &format!("cce-{connection_type}"),
            connection_type,
        )
        .await;

        let carries_the_federation = published.iter().any(|e| e == FEDERATED_CATALOG);
        if carries_the_federation && published.len() > 1 {
            dropped_the_federation += 1;
        }
        if carries_the_federation && published.len() == 1 {
            kept_the_federation += 1;
        }
        if !carries_the_federation && published.len() == 1 {
            single_runtime += 1;
        }
        if let Some(list) = derived_from(&published) {
            distinct_lists.insert(list);
        }
    }

    assert!(
        dropped_the_federation > 0,
        "the sweep must cover a type published for the federated catalog beside another \
         environment, got {dropped_the_federation} such types"
    );
    assert!(
        kept_the_federation > 0,
        "the sweep must cover a type published for the federated catalog alone, got \
         {kept_the_federation} such types"
    );
    assert!(
        single_runtime > 0,
        "the sweep must cover a type published for one environment that is not the federated \
         catalog, got {single_runtime} such types"
    );
    assert!(
        distinct_lists.len() > 1,
        "a connection's list follows its type, so the sweep must see more than one list, got \
         {distinct_lists:?}"
    );
}

/// One anchor row: a connection type and the list a connection of it must report, written out
/// rather than read back from the catalog, so these rows pin absolute values where the sweep
/// above pins the derivation.
///
/// The values come from the compute environments each type's entry publishes in this service's
/// connection-type catalog (`Capabilities$SupportedComputeEnvironments`, read through
/// `DescribeConnectionType`).
struct AnchorRow {
    case: &'static str,
    connection_type: &'static str,
    /// The list a connection of the type must report, or `None` where the type is published
    /// for no Glue compute environment and the member is reported not at all.
    environments: Option<&'static [&'static str]>,
}

/// The anchors: an Amazon Web Services service reached from the Spark runtime, a relational
/// engine a federated catalog can also query (so the federated environment is dropped), a view
/// validation published for the federated catalog ALONE (so it is kept), and a view validation
/// the catalog publishes no Glue compute environment for at all (so the member is absent, a
/// Redshift view being validated by Redshift itself). The first is the kind the recorded walk
/// read; the others are types that walk never touched.
const ANCHOR_ROWS: &[AnchorRow] = &[
    AnchorRow {
        case: "an Amazon Web Services service",
        connection_type: "DYNAMODB",
        environments: Some(&["SPARK"]),
    },
    AnchorRow {
        case: "a relational engine a federated catalog can also query",
        connection_type: "MYSQL",
        environments: Some(&["SPARK"]),
    },
    AnchorRow {
        case: "a view validation published for the federated catalog alone",
        connection_type: "VIEW_VALIDATION_ATHENA",
        environments: Some(&["ATHENA"]),
    },
    AnchorRow {
        case: "a view validation no Glue compute environment runs",
        connection_type: "VIEW_VALIDATION_REDSHIFT",
        environments: None,
    },
    AnchorRow {
        case: "an engine published for both Glue runtimes and the federated catalog",
        connection_type: "REDIS",
        environments: Some(&["SPARK", "PYTHON"]),
    },
];

/// The anchors: each type's connection reports exactly the written-out list, so the derivation
/// is pinned to values and not only to the catalog it reads.
#[tokio::test]
async fn an_anchored_type_reports_the_list_its_catalog_entry_publishes() {
    let router = emulator();

    for row in ANCHOR_ROWS {
        let connection = create_and_read_back(
            &router,
            row.case,
            &format!("anchor-{}", row.connection_type),
            row.connection_type,
        )
        .await;
        let expected: Option<Vec<String>> = row.environments.map(|environments| {
            environments
                .iter()
                .map(|environment| (*environment).to_string())
                .collect()
        });
        assert_eq!(
            reported_environments(&connection),
            expected,
            "case {}: expected {expected:?} for {}, got {connection}",
            row.case,
            row.connection_type
        );
    }
}

/// The rule holds over the half of the advertised set the model cannot enumerate: a connection
/// of a type this ACCOUNT registered reports the environments that registration's own catalog
/// entry publishes, derived the same way.
#[tokio::test]
async fn a_registered_types_connection_derives_its_environments_the_same_way() {
    let router = emulator();
    let registered = format!("{PREFIX}compute-environments");
    ok(&router, "RegisterConnectionType", &registration(&registered)).await;

    let published = assert_derivation(
        &router,
        "a registered custom connector",
        "registered-connection",
        &registered,
    )
    .await;
    assert!(
        !published.is_empty(),
        "case a registered custom connector: a registered connector is published for some \
         compute environment, got {published:?}"
    );
}
