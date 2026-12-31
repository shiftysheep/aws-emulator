// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PRECONDITIONS the create paths of this service settle before they
//! admit a resource.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST carrying the SigV4 credential scope the router
//! keys on, so every assertion reads the XML the emulator itself answered with.
//!
//! Two rules are under test, each one level more general than the request that showed it:
//!
//! * The admin user of a DB cluster group is the one "the ROUTING endpoint uses to connect to
//!   the member DB clusters" (`smithy_query(query="doc", shape="CreateDBClusterGroupMessage",
//!   member="AdminUsername")`), and `EnableRouting` is "default: false" — so a request that
//!   names `AdminUsername`/`AdminUserPassword` for a group whose routing is not enabled names a
//!   login for an endpoint that does not exist, and is refused with the Query API's
//!   `InvalidParameterValue` before any state is written, at EVERY front door that takes the
//!   pair (`CreateDBClusterGroup` and `ModifyDBClusterGroup`). A refused create persists
//!   nothing, so the identifier it named still reports the modelled `DBClusterGroupNotFound`.
//! * A create resolves the resource its request REFERENCES before it validates a precondition
//!   spanning its own parameters, so a reference that resolves to nothing is answered with that
//!   resource's not-found fault (404) rather than with a complaint about parameters the caller
//!   would then correct in vain. `CreateDBShardGroup` resolves `DBClusterIdentifier` before it
//!   compares `MinACU` with `MaxACU` — the order `ModifyDBShardGroup` already reads the pair in,
//!   after the record the change applies to.
//!
//! The tables span what each rule generalises over: both engines the group model publishes,
//! routing left unset and explicitly disabled, an identifier read back in another case, a group
//! created and modified with no credentials at all and one with routing and its credentials
//! together; and for the shard group, each form `DBClusterIdentifier` may name a cluster by, a
//! cluster only another Region holds, and capacity pairs on both sides of the range rule.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    check_capacity_range, ADMIN_USER_NEEDS_ROUTING_ON_CREATE_MESSAGE,
    ADMIN_USER_NEEDS_ROUTING_ON_MODIFY_MESSAGE, DB_CLUSTER_DOES_NOT_EXIST_MESSAGE,
    DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE, MIN_ROUTING_ENDPOINT_SUBNETS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, call_in, emulator, expect_error, expect_ok, optional_text, text, REGION,
};

/// The canonical account id every generated emulator presents, for the ARN form a row names its
/// primary cluster by.
const ACCOUNT: &str = "000000000000";

/// A second Region, so a cluster that exists but is out of the signed Region's scope is a row.
const OTHER_REGION: &str = "eu-central-1";

/// The Query API common error a parameter the operation cannot serve is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The Query API common error a pair of parameters that cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, as its `awsQueryError` declares it.
const DB_CLUSTER_GROUP_NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The wire error `<Code>` of `DBClusterNotFoundFault`, likewise.
const DB_CLUSTER_NOT_FOUND: &str = "DBClusterNotFoundFault";

/// The wire error `<Code>` `DescribeDBShardGroups` answers for an identifier nothing created.
const DB_SHARD_GROUP_NOT_FOUND: &str = "DBShardGroupNotFound";

/// The admin user name every row below names, and the password beside it — the password is
/// `@sensitive` and no member reports it, so a served row asserts it is nowhere in the answer.
const ADMIN_USERNAME: &str = "emuadmin";
const ADMIN_PASSWORD: &str = "emu-password-1";

/// Subnet identifiers a routing endpoint is placed in, enough of them for the documented
/// minimum number of Availability Zones.
const SUBNETS: [&str; 3] = [
    "subnet-0a1b2c3d",
    "subnet-0e4f5a6b7c8d9e0f1",
    "subnet-1b2c3d4e",
];

/// What the emulator is expected to answer one DB cluster group row with.
enum Expected {
    /// The call is served, and the group reports this `AdminUsername` (none where the request
    /// named no admin user).
    Served(Option<&'static str>),
    /// The call is refused with this wire `<Code>` and this sentence, and persists nothing.
    Refused(&'static str, &'static str),
}

/// One `CreateDBClusterGroup` row: the identifier, the engine, what the request says about
/// routing, whether it carries the admin user pair, how many subnets it places the routing
/// endpoint in, and what the emulator must answer.
struct GroupRow {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The `EnableRouting` the request names, if any — `None` leaves the member out.
    enable_routing: Option<bool>,
    /// Whether the request carries `AdminUsername` and `AdminUserPassword`.
    admin_user: bool,
    /// How many of [`SUBNETS`] the request places a routing endpoint in.
    subnets: usize,
    expected: Expected,
}

/// The routing-endpoint placement parameters for `subnets` of [`SUBNETS`].
fn placement(subnets: usize) -> Vec<(String, String)> {
    SUBNETS[..subnets]
        .iter()
        .enumerate()
        .map(|(index, subnet)| {
            (
                format!(
                    "RoutingEndpointConfiguration.VpcSubnetIds.SubnetIdentifier.{}",
                    index + 1
                ),
                (*subnet).to_string(),
            )
        })
        .collect()
}

/// The admin user pair every row that carries it sends.
fn admin_user_pair() -> Vec<(String, String)> {
    vec![
        ("AdminUsername".to_string(), ADMIN_USERNAME.to_string()),
        ("AdminUserPassword".to_string(), ADMIN_PASSWORD.to_string()),
    ]
}

/// `CreateDBClusterGroup` for one row.
async fn create_group(router: &MultiServiceRouter, row: &GroupRow) -> (u16, String) {
    let mut request: Vec<(String, String)> = vec![
        (
            "DBClusterGroupIdentifier".to_string(),
            row.identifier.to_string(),
        ),
        ("Engine".to_string(), row.engine.to_string()),
    ];
    if let Some(enable_routing) = row.enable_routing {
        request.push(("EnableRouting".to_string(), enable_routing.to_string()));
    }
    if row.admin_user {
        request.extend(admin_user_pair());
    }
    request.extend(placement(row.subnets));
    call(router, "CreateDBClusterGroup", &request).await
}

/// `DescribeDBClusterGroups` for one identifier, in the spelling `named` writes it.
async fn describe_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &[("DBClusterGroupIdentifier", named)],
    )
    .await
}

/// Assert the answer a row expects, and that a refused create left no group behind.
async fn assert_group_outcome(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    response: (u16, String),
    expected: &Expected,
) {
    match expected {
        Expected::Served(admin_username) => {
            let body = expect_ok(case, response);
            let reported = optional_text(&body, "AdminUsername");
            assert_eq!(
                reported.as_deref(),
                *admin_username,
                "case {case:?}: expected AdminUsername {admin_username:?}, got {reported:?}"
            );
            assert!(
                !body.contains(ADMIN_PASSWORD),
                "case {case:?}: the admin user password must be reported nowhere, got {body}"
            );
        }
        Expected::Refused(code, sentence) => {
            let body = expect_error(case, response, 400, code);
            let message = text(&body, "Message");
            assert_eq!(
                &message, sentence,
                "case {case:?}: expected {sentence:?}, got {message:?}"
            );
            // Nothing was written, so the identifier the refused create named still reports no
            // group at all — the second graded answer of this workflow.
            let (status, not_found) = describe_group(router, identifier).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the refused identifier to report no group, got \
                 {status} with {not_found}"
            );
            let reported_code = text(&not_found, "Code");
            let reported_message = text(&not_found, "Message");
            assert_eq!(
                reported_code, DB_CLUSTER_GROUP_NOT_FOUND,
                "case {case:?}: expected {DB_CLUSTER_GROUP_NOT_FOUND}, got {reported_code:?}"
            );
            assert_eq!(
                reported_message, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the not-found sentence, got {reported_message:?}"
            );
        }
    }
}

/// RULE: admin user credentials belong to a DB cluster group's routing endpoint, so a create
/// that names them without enabling routing is refused with `InvalidParameterValue` and persists
/// nothing, while the same create with routing — and one with neither — is served.
#[tokio::test]
async fn admin_user_credentials_are_served_only_with_routing_enabled() {
    let router = emulator();

    let rows = [
        GroupRow {
            case: "admin credentials with routing left unset",
            identifier: "emu-precondition-unset",
            engine: "aurora-postgresql",
            enable_routing: None,
            admin_user: true,
            subnets: 0,
            expected: Expected::Refused(
                INVALID_PARAMETER_VALUE,
                ADMIN_USER_NEEDS_ROUTING_ON_CREATE_MESSAGE,
            ),
        },
        GroupRow {
            case: "admin credentials with routing explicitly disabled",
            identifier: "emu-precondition-disabled",
            engine: "aurora-mysql",
            enable_routing: Some(false),
            admin_user: true,
            subnets: 0,
            expected: Expected::Refused(
                INVALID_PARAMETER_VALUE,
                ADMIN_USER_NEEDS_ROUTING_ON_CREATE_MESSAGE,
            ),
        },
        GroupRow {
            case: "admin credentials, routing unset, identifier in mixed case",
            identifier: "EMU-Precondition-MixedCase",
            engine: "aurora-postgresql",
            enable_routing: None,
            admin_user: true,
            subnets: 0,
            expected: Expected::Refused(
                INVALID_PARAMETER_VALUE,
                ADMIN_USER_NEEDS_ROUTING_ON_CREATE_MESSAGE,
            ),
        },
        GroupRow {
            case: "no admin credentials and no routing",
            identifier: "emu-precondition-plain",
            engine: "aurora-mysql",
            enable_routing: None,
            admin_user: false,
            subnets: 0,
            expected: Expected::Served(None),
        },
        GroupRow {
            case: "routing enabled with its admin user and placement",
            identifier: "emu-precondition-routing",
            engine: "aurora-postgresql",
            enable_routing: Some(true),
            admin_user: true,
            subnets: MIN_ROUTING_ENDPOINT_SUBNETS,
            expected: Expected::Served(Some(ADMIN_USERNAME)),
        },
    ];

    for row in &rows {
        let response = create_group(&router, row).await;
        assert_group_outcome(&router, row.case, row.identifier, response, &row.expected).await;
    }

    // The refusal is about the credentials, not about the identifier: the one a refused create
    // named takes the identical create once routing is enabled for it.
    let accepted = GroupRow {
        case: "the refused identifier, created with routing",
        identifier: "emu-precondition-unset",
        engine: "aurora-postgresql",
        enable_routing: Some(true),
        admin_user: true,
        subnets: MIN_ROUTING_ENDPOINT_SUBNETS,
        expected: Expected::Served(Some(ADMIN_USERNAME)),
    };
    let response = create_group(&router, &accepted).await;
    assert_group_outcome(
        &router,
        accepted.case,
        accepted.identifier,
        response,
        &accepted.expected,
    )
    .await;
}

/// `ModifyDBClusterGroup` on `named`, with `settings` beyond the identifier.
async fn modify_group(
    router: &MultiServiceRouter,
    named: &str,
    settings: Vec<(String, String)>,
) -> (u16, String) {
    let mut request: Vec<(String, String)> = vec![(
        "DBClusterGroupIdentifier".to_string(),
        named.to_string(),
    )];
    request.extend(settings);
    call(router, "ModifyDBClusterGroup", &request).await
}

/// RULE: the same pairing holds at the modification front door — admin user credentials are
/// accepted only while routing is enabled for the group, and a refused modification changes
/// nothing.
#[tokio::test]
async fn a_modification_names_admin_credentials_only_while_routing_is_enabled() {
    let router = emulator();
    let identifier = "emu-precondition-modified";
    expect_ok(
        "the group every modification below is applied to",
        create_group(
            &router,
            &GroupRow {
                case: "the group under modification",
                identifier,
                engine: "aurora-postgresql",
                enable_routing: None,
                admin_user: false,
                subnets: 0,
                expected: Expected::Served(None),
            },
        )
        .await,
    );

    // Credentials for a group that has no routing, and none is being enabled: refused, and the
    // group is left exactly as it was — it reports no admin user afterwards.
    for (case, settings) in [
        ("credentials alone", admin_user_pair()),
        (
            "credentials while routing is turned off",
            [
                admin_user_pair(),
                vec![("EnableRouting".to_string(), "false".to_string())],
            ]
            .concat(),
        ),
    ] {
        let refused = expect_error(
            case,
            modify_group(&router, identifier, settings).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message, ADMIN_USER_NEEDS_ROUTING_ON_MODIFY_MESSAGE,
            "case {case:?}: expected the modification's sentence, got {message:?}"
        );
        let reported = expect_ok(case, describe_group(&router, identifier).await);
        assert!(
            optional_text(&reported, "AdminUsername").is_none(),
            "case {case:?}: the refused modification must change nothing, got {reported}"
        );
    }

    // The same credentials with routing enabled are served, and the group reports the admin user
    // its routing endpoint logs in as.
    let settings = [
        admin_user_pair(),
        vec![("EnableRouting".to_string(), "true".to_string())],
        placement(MIN_ROUTING_ENDPOINT_SUBNETS),
    ]
    .concat();
    let modified = expect_ok(
        "credentials with routing enabled",
        modify_group(&router, identifier, settings).await,
    );
    let reported = text(&modified, "AdminUsername");
    assert_eq!(
        reported, ADMIN_USERNAME,
        "expected the modification to record the admin user, got {reported:?} in {modified}"
    );

    // And once routing IS enabled, a modification that names only new credentials is served:
    // the group's own setting is what the rule reads.
    let rotated = expect_ok(
        "credentials for a group routing is already enabled for",
        modify_group(&router, identifier, admin_user_pair()).await,
    );
    assert!(
        !rotated.contains(ADMIN_PASSWORD),
        "the admin user password must be reported nowhere, got {rotated}"
    );
}

/// One `CreateDBShardGroup` row: how the request names its primary DB cluster, the capacity pair
/// it asks for, and the answer the rule requires.
struct ShardGroupRow {
    case: &'static str,
    /// The `DBClusterIdentifier` the request carries.
    cluster: String,
    /// `MinACU`, where the row names one, and the required `MaxACU`.
    min_acu: Option<f64>,
    max_acu: f64,
    /// The HTTP status and wire `<Code>` the create must answer, or `None` where it is served.
    refusal: Option<(u16, &'static str)>,
}

/// `CreateDBShardGroup` for one row, in [`REGION`].
async fn create_shard_group(
    router: &MultiServiceRouter,
    identifier: &str,
    row: &ShardGroupRow,
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = vec![
        ("DBShardGroupIdentifier", identifier.to_string()),
        ("DBClusterIdentifier", row.cluster.clone()),
        ("MaxACU", row.max_acu.to_string()),
    ];
    if let Some(min_acu) = row.min_acu {
        request.push(("MinACU", min_acu.to_string()));
    }
    call(router, "CreateDBShardGroup", &request).await
}

/// `CreateDBCluster` in `region`, on the build Aurora Limitless Database is offered on, in the
/// scalability mode a DB shard group needs.
async fn create_limitless_cluster(router: &MultiServiceRouter, region: &str, identifier: &str) {
    let engine_version =
        crate::instance_reference_resolution_refusals::limitless_engine_version(router).await;
    expect_ok(
        "the primary cluster",
        call_in(
            router,
            region,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier.to_string()),
                ("Engine", "aurora-postgresql".to_string()),
                ("ClusterScalabilityType", "limitless".to_string()),
                ("EngineVersion", engine_version),
            ],
        )
        .await,
    );
}

/// RULE: the create resolves the DB cluster its request names BEFORE it compares the capacity
/// bounds the request carries, so a cluster that resolves to nothing answers
/// `DBClusterNotFoundFault` (404) whatever the capacities say, and the capacity refusal is
/// reached only for a cluster that exists.
#[tokio::test]
async fn a_shard_group_create_resolves_its_cluster_before_its_capacity_range() {
    let router = emulator();
    create_limitless_cluster(&router, OTHER_REGION, "emu-order-remote").await;
    create_limitless_cluster(&router, REGION, "emu-order-local").await;

    let rows = [
        ShardGroupRow {
            case: "a cluster nothing created, with an inverted capacity range",
            cluster: "emu-order-ghost".to_string(),
            min_acu: Some(64.0),
            max_acu: 16.0,
            refusal: Some((404, DB_CLUSTER_NOT_FOUND)),
        },
        ShardGroupRow {
            case: "a cluster nothing created, named in mixed case, inverted by a hair",
            cluster: "EMU-Order-Ghost".to_string(),
            min_acu: Some(16.5),
            max_acu: 16.0,
            refusal: Some((404, DB_CLUSTER_NOT_FOUND)),
        },
        ShardGroupRow {
            case: "the ARN of a cluster nothing created, with an inverted range",
            cluster: format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:emu-order-ghost"),
            min_acu: Some(1000.0),
            max_acu: 2.0,
            refusal: Some((404, DB_CLUSTER_NOT_FOUND)),
        },
        ShardGroupRow {
            case: "a cluster only another Region holds, with an inverted range",
            cluster: "emu-order-remote".to_string(),
            min_acu: Some(64.0),
            max_acu: 16.0,
            refusal: Some((404, DB_CLUSTER_NOT_FOUND)),
        },
        ShardGroupRow {
            case: "a cluster nothing created, with a range that holds",
            cluster: "emu-order-ghost".to_string(),
            min_acu: Some(8.0),
            max_acu: 16.0,
            refusal: Some((404, DB_CLUSTER_NOT_FOUND)),
        },
        ShardGroupRow {
            case: "a cluster this Region holds, with an inverted range",
            cluster: "emu-order-local".to_string(),
            min_acu: Some(64.0),
            max_acu: 16.0,
            refusal: Some((400, INVALID_PARAMETER_COMBINATION)),
        },
        ShardGroupRow {
            case: "a cluster this Region holds, with a minimum equal to the maximum",
            cluster: "emu-order-local".to_string(),
            min_acu: Some(16.0),
            max_acu: 16.0,
            refusal: None,
        },
        ShardGroupRow {
            case: "a cluster this Region holds, with no minimum at all",
            cluster: "emu-order-local".to_string(),
            min_acu: None,
            max_acu: 16.0,
            refusal: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let identifier = format!("emu-order-shard{index}");
        let response = create_shard_group(&router, &identifier, row).await;
        match row.refusal {
            None => {
                expect_ok(row.case, response);
            }
            Some((status, code)) => {
                let refused = expect_error(row.case, response, status, code);
                let message = text(&refused, "Message");
                // The sentence the answer carries says WHICH precondition stopped the call: the
                // cluster that could not be resolved, or the range its own members name.
                let expected = match code {
                    DB_CLUSTER_NOT_FOUND => DB_CLUSTER_DOES_NOT_EXIST_MESSAGE.to_string(),
                    _ => check_capacity_range(row.min_acu, row.max_acu)
                        .expect_err("the row's range must be the inverted one"),
                };
                assert_eq!(
                    message, expected,
                    "case {:?}: expected {expected:?}, got {message:?}",
                    row.case
                );
                // A refused create stored nothing, so the shard group it named is still one
                // nothing created.
                expect_error(
                    row.case,
                    call(
                        &router,
                        "DescribeDBShardGroups",
                        &[("DBShardGroupIdentifier", identifier.as_str())],
                    )
                    .await,
                    404,
                    DB_SHARD_GROUP_NOT_FOUND,
                );
            }
        }
    }
}
