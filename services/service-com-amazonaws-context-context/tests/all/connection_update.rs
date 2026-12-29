// SPDX-License-Identifier: CC0-1.0

//! What `UpdateConnection` writes, and what it refuses.
//!
//! The rules, each from the operation's own members:
//!
//! * every member of the request replaces its stored value and every member it omits
//!   "leaves the existing … unchanged", so a read of the connection afterwards reports
//!   exactly what the update carried and nothing else moved;
//! * a `scope` is "the part of the data source that a connection ingests", and
//!   `PathSegment.id` is "The ID of the resource at this level" — so a selector of a
//!   `GLUE_DATA_CATALOG` connection naming a resource the account's Data Catalog does not
//!   hold is the modelled `ResourceNotFoundException`, whichever level it names;
//! * `publish` "has no effect on an ACTIVE connection" and "false is not accepted, because
//!   a connection can't be unpublished", while `true` on a connection created unpublished
//!   "configures catalog synchronization" and the connection "moves to ACTIVE when AWS Glue
//!   finishes provisioning the managed crawler";
//! * `syncSchedule` is "Not accepted for GLUE_DATA_CATALOG and BEDROCK_KNOWLEDGE_BASE
//!   connections", and for those two types `accessConfig`'s `iamRole` can be neither added
//!   nor removed.
//!
//! The catalog the scopes resolve in is AWS Glue's own store, built through Glue's own API
//! — Glue is this crate's dependency, so the suite is mounted here rather than in the
//! router.
//!
//! Every wait is a poll for the CONDITION, never for a duration: the suite looks again
//! until the stored status reads ACTIVE or a generous deadline passes, and asserts nothing
//! about how long it took.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::context_wire::{
    connection_input, glue_connection_input, Wire, GLUE_CATALOG_ARN, INGESTION_ROLE_ARN,
};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessConfig, CreateConnectionInput, CreateConnectionOutput, DataSourceScope,
    GetConnectionInput, GetConnectionOutput, GlueConnectionMapping, IamRoleAccess, IngestionConfig,
    PathSegment, ResourceSelector, SyncSchedule, UpdateConnectionInput, UpdateConnectionOutput,
    CREATE_CONNECTION_INPUT_SCHEMA, GET_CONNECTION_INPUT_SCHEMA, UPDATE_CONNECTION_INPUT_SCHEMA,
};

/// How long a poll loop keeps looking before it calls a transition lost. Far above the
/// span the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The Data Catalog databases this suite seeds, through AWS Glue's own API.
const DATABASES: &[&str] = &["sales", "marketing"];

/// A table one of them holds.
const TABLE: &str = "orders";

/// A second ingestion role, for the update that replaces the stored one. Satisfies
/// `RoleArn`'s modelled pattern.
const OTHER_INGESTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ContextIngestionTwo";

/// An AWS Glue connection ARN, which is what a `glueConnectionMapping` binds a scoped
/// resource to.
const GLUE_CONNECTION_ARN: &str = "arn:aws:glue:us-west-2:000000000000:connection/redshift-north";

/// One row of the member table below: the case it names, and the request it sends apart
/// from the connection it addresses.
type UpdateRow = (&'static str, fn() -> UpdateConnectionInput);

#[tokio::test]
async fn an_update_writes_the_members_it_carries_and_leaves_the_others_alone() {
    // The rows differ along WHICH members the request carries: the name alone, the scope
    // alone, both at once, the mapping list (replaced, then cleared by an empty list),
    // and the ingestion role. Each row is applied to a connection of its own, so what it
    // leaves unchanged is read against the stored values the create wrote.
    let wire = given_catalog("an update of a scoped connection").await;

    let rows: &[UpdateRow] = &[
        ("the name alone", || UpdateConnectionInput {
            name: Some("renamed-source".to_string()),
            ..update_input()
        }),
        ("the scope alone", || UpdateConnectionInput {
            scope: Some(database_scope("marketing")),
            ..update_input()
        }),
        ("the scope and the name at once", || UpdateConnectionInput {
            name: Some("moved-and-renamed".to_string()),
            scope: Some(database_scope("marketing")),
            ..update_input()
        }),
        ("a replacement mapping list", || UpdateConnectionInput {
            glue_connection_mappings: Some(vec![GlueConnectionMapping {
                path: vec![PathSegment {
                    level: "redshiftNamespace".to_string(),
                    id: "arn:aws:redshift:us-west-2:000000000000:namespace/n1".to_string(),
                }],
                glue_connection_arn: GLUE_CONNECTION_ARN.to_string(),
            }]),
            ..update_input()
        }),
        ("an empty mapping list", || UpdateConnectionInput {
            glue_connection_mappings: Some(Vec::new()),
            ..update_input()
        }),
        ("another ingestion role", || UpdateConnectionInput {
            ingestion_config: IngestionConfig {
                role_arn: OTHER_INGESTION_ROLE_ARN.to_string(),
            },
            ..update_input()
        }),
    ];

    for (case, build) in rows {
        let created = given_scoped_connection(&wire, case).await;
        let request = UpdateConnectionInput {
            connection_id: created.id.clone(),
            ..build()
        };
        let updated: UpdateConnectionOutput = wire
            .served(
                case,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &request,
                200,
            )
            .await;

        // What the request carried, and what it did not.
        let expected_name = request.name.clone().unwrap_or_else(|| created.name.clone());
        let expected_scope = request
            .scope
            .clone()
            .map_or_else(|| scope_levels(created.scope.as_ref()), |scope| {
                scope_levels(Some(&scope))
            });
        let expected_mappings = request
            .glue_connection_mappings
            .clone()
            .map_or_else(|| mapping_paths(created.glue_connection_mappings.as_deref()), |mappings| {
                mapping_paths(Some(mappings.as_slice()))
            });
        assert_eq!(
            (
                updated.id.clone(),
                updated.arn.clone(),
                updated.name.clone(),
                scope_levels(updated.scope.as_ref()),
                mapping_paths(updated.glue_connection_mappings.as_deref()),
                updated
                    .ingestion_config
                    .as_ref()
                    .map(|config| config.role_arn.clone()),
                updated.data_source.location.arn.clone(),
            ),
            (
                created.id.clone(),
                created.arn.clone(),
                expected_name.clone(),
                expected_scope.clone(),
                expected_mappings.clone(),
                Some(request.ingestion_config.role_arn.clone()),
                GLUE_CATALOG_ARN.to_string(),
            ),
            "case {case:?}: the update must write what it carries and leave the rest, \
             got {updated:?}"
        );

        // The write is the STORED record's, which the reader reports once the status
        // transition the update owes has fallen due.
        poll_until_active(&wire, case, &created.id).await;
        let read = get_connection(&wire, case, &created.id).await;
        assert_eq!(
            (
                read.name.clone(),
                scope_levels(read.scope.as_ref()),
                mapping_paths(read.glue_connection_mappings.as_deref()),
                read.ingestion_config.as_ref().map(|c| c.role_arn.clone()),
                read.status.clone(),
                read.sub_status.clone(),
            ),
            (
                expected_name,
                expected_scope,
                expected_mappings,
                Some(request.ingestion_config.role_arn.clone()),
                "ACTIVE".to_string(),
                None,
            ),
            "case {case:?}: GetConnection must report the record the update stored, got {read:?}"
        );
    }
}

#[tokio::test]
async fn a_scope_naming_a_resource_the_data_source_does_not_hold_is_not_found() {
    // The rows span which level of the selector names the missing resource, whether the
    // selector descends from a catalog segment, and a connection type whose scope names
    // no Glue resource at all — the Data Catalog cannot be asked about that one, so it is
    // stored as sent.
    let wire = given_catalog("a scope over the catalog").await;
    let created = given_scoped_connection(&wire, "a scope over the catalog").await;

    let rows: &[(&str, DataSourceScope, Option<&str>)] = &[
        (
            "a database the catalog does not hold",
            database_scope("archive"),
            Some("Glue database archive not found."),
        ),
        (
            "another absent database, named under the catalog segment",
            DataSourceScope {
                selectors: Some(vec![ResourceSelector {
                    path: vec![
                        segment("glueCatalog", GLUE_CATALOG_ARN),
                        segment("glueDatabase", "finance-2026"),
                    ],
                }]),
            },
            Some("Glue database finance-2026 not found."),
        ),
        (
            "a table the stored database does not hold",
            DataSourceScope {
                selectors: Some(vec![ResourceSelector {
                    path: vec![
                        segment("glueCatalog", GLUE_CATALOG_ARN),
                        segment("glueDatabase", "sales"),
                        segment("glueTable", "refunds"),
                    ],
                }]),
            },
            Some("Glue table refunds not found."),
        ),
        (
            "one absent database among several present ones",
            DataSourceScope {
                selectors: Some(vec![
                    ResourceSelector {
                        path: vec![segment("glueDatabase", "sales")],
                    },
                    ResourceSelector {
                        path: vec![segment("glueDatabase", "marketing")],
                    },
                    ResourceSelector {
                        path: vec![segment("glueDatabase", "gone")],
                    },
                ]),
            },
            Some("Glue database gone not found."),
        ),
        (
            "a database and a table the catalog does hold",
            DataSourceScope {
                selectors: Some(vec![ResourceSelector {
                    path: vec![
                        segment("glueCatalog", GLUE_CATALOG_ARN),
                        segment("glueDatabase", "sales"),
                        segment("glueTable", TABLE),
                    ],
                }]),
            },
            None,
        ),
        (
            "the whole data source",
            DataSourceScope {
                selectors: Some(Vec::new()),
            },
            None,
        ),
    ];

    for (case, scope, refusal) in rows {
        let request = UpdateConnectionInput {
            connection_id: created.id.clone(),
            scope: Some(scope.clone()),
            ..update_input()
        };
        match refusal {
            Some(expected) => {
                let (status, code, message) = wire
                    .refused(case, "UpdateConnection", UPDATE_CONNECTION_INPUT_SCHEMA, &request)
                    .await;
                assert_eq!(
                    (status, code, message.as_str()),
                    (404, "ResourceNotFoundException".to_string(), *expected),
                    "case {case:?}: a scope naming an absent resource must be the modelled 404"
                );
                // The refused update wrote nothing.
                let read = get_connection(&wire, case, &created.id).await;
                assert_eq!(
                    scope_levels(read.scope.as_ref()),
                    scope_levels(created.scope.as_ref()),
                    "case {case:?}: a refused update must leave the stored scope alone"
                );
            }
            None => {
                let updated: UpdateConnectionOutput = wire
                    .served(
                        case,
                        "UpdateConnection",
                        UPDATE_CONNECTION_INPUT_SCHEMA,
                        &request,
                        200,
                    )
                    .await;
                assert_eq!(
                    scope_levels(updated.scope.as_ref()),
                    scope_levels(Some(scope)),
                    "case {case:?}: a scope the catalog holds must be stored as sent, \
                     got {updated:?}"
                );
                poll_until_active(&wire, case, &created.id).await;
            }
        }
    }

    // A third-party catalog's resources are not the Data Catalog's: the same absent name
    // on a DATABRICKS connection names a resource this store cannot be asked about.
    let case = "a databricks catalog, which no Data Catalog holds";
    let databricks: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &connection_input("DATABRICKS"),
            200,
        )
        .await;
    let scope = DataSourceScope {
        selectors: Some(vec![ResourceSelector {
            path: vec![segment("databricksCatalog", "archive")],
        }]),
    };
    let updated: UpdateConnectionOutput = wire
        .served(
            case,
            "UpdateConnection",
            UPDATE_CONNECTION_INPUT_SCHEMA,
            &UpdateConnectionInput {
                connection_id: databricks.id.clone(),
                scope: Some(scope.clone()),
                ..update_input()
            },
            200,
        )
        .await;
    assert_eq!(
        scope_levels(updated.scope.as_ref()),
        scope_levels(Some(&scope)),
        "case {case:?}: a scope of another source's resources is stored as sent, got {updated:?}"
    );
}

#[tokio::test]
async fn an_update_of_an_active_connection_reports_updating_and_settles() {
    let wire = given_catalog("an update of an ACTIVE connection").await;
    let case = "an update of an ACTIVE connection";
    let created = given_scoped_connection(&wire, case).await;
    assert_eq!(
        created.status, "ACTIVE",
        "case {case:?}: the create answers the published connection, got {created:?}"
    );

    let updated: UpdateConnectionOutput = wire
        .served(
            case,
            "UpdateConnection",
            UPDATE_CONNECTION_INPUT_SCHEMA,
            &UpdateConnectionInput {
                connection_id: created.id.clone(),
                name: Some("still-updating".to_string()),
                ..update_input()
            },
            200,
        )
        .await;
    assert_eq!(
        (updated.status.clone(), updated.sub_status.clone()),
        ("UPDATING".to_string(), None),
        "case {case:?}: an update of an ACTIVE connection reports UPDATING with no milestone"
    );
    // A caller acting straight after the call still sees the transient status.
    assert_eq!(
        get_connection(&wire, case, &created.id).await.status,
        "UPDATING",
        "case {case:?}: the read taken straight away reports the stored transient status"
    );

    let settled = poll_until_active(&wire, case, &created.id).await;
    assert_eq!(
        settled, "ACTIVE",
        "case {case:?}: the transition the update recorded must fall due, got {settled:?}"
    );
    assert_eq!(
        get_connection(&wire, case, &created.id).await.name,
        "still-updating".to_string(),
        "case {case:?}: settling must not undo what the update wrote"
    );
}

#[tokio::test]
async fn publishing_an_unpublished_connection_provisions_and_settles_to_active() {
    // `publish`'s doc: a third-party connection created with `false` "is returned as
    // CREATING with subStatus GLUE_CONNECTION_VALIDATED, and you publish it later by
    // calling UpdateConnection with publish set to true", whereupon "The connection moves
    // to ACTIVE when AWS Glue finishes provisioning the managed crawler."
    let wire = Wire::new();
    for connection_type in ["DATABRICKS", "SNOWFLAKE"] {
        let case = format!("an unpublished {connection_type} connection");
        let created: CreateConnectionOutput = wire
            .served(
                &case,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &CreateConnectionInput {
                    publish: Some(false),
                    ..connection_input(connection_type)
                },
                200,
            )
            .await;
        assert_eq!(
            (created.status.clone(), created.sub_status.clone()),
            (
                "CREATING".to_string(),
                Some("GLUE_CONNECTION_VALIDATED".to_string())
            ),
            "case {case:?}: the create leaves it waiting at the validated milestone"
        );

        let published: UpdateConnectionOutput = wire
            .served(
                &case,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &UpdateConnectionInput {
                    connection_id: created.id.clone(),
                    publish: Some(true),
                    ..update_input()
                },
                200,
            )
            .await;
        assert_eq!(
            (published.status.clone(), published.sub_status.clone()),
            (
                "CREATING".to_string(),
                Some("SYNC_JOB_CREATED".to_string())
            ),
            "case {case:?}: publishing reaches the sync-job milestone and waits for the \
             crawler, got {published:?}"
        );

        let settled = poll_until_active(&wire, &case, &created.id).await;
        let read = get_connection(&wire, &case, &created.id).await;
        assert_eq!(
            (settled, read.sub_status.clone()),
            ("ACTIVE".to_string(), None),
            "case {case:?}: provisioning must finish, and ACTIVE carries no milestone, \
             got {read:?}"
        );

        // `publish` "has no effect on an ACTIVE connection": the update is served, the
        // connection keeps the milestone-free ACTIVE lifecycle it already reached, and
        // only the change the body carries is applied.
        let again: UpdateConnectionOutput = wire
            .served(
                &case,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &UpdateConnectionInput {
                    connection_id: created.id.clone(),
                    publish: Some(true),
                    name: Some("published-once".to_string()),
                    ..update_input()
                },
                200,
            )
            .await;
        assert_eq!(
            (
                again.status.clone(),
                again.sub_status.clone(),
                again.name.clone()
            ),
            (
                "UPDATING".to_string(),
                None,
                "published-once".to_string()
            ),
            "case {case:?}: publishing an ACTIVE connection re-provisions nothing and \
             reaches no milestone, got {again:?}"
        );
        poll_until_active(&wire, &case, &created.id).await;
    }
}

#[tokio::test]
async fn publishing_a_connection_that_is_not_waiting_for_it_is_a_conflict() {
    // `ResourceSubStatus`' doc names the one state that waits for `publish: true`:
    // "CREATING at GLUE_CONNECTION_VALIDATED on a connection created with publish: false
    // means it is waiting for UpdateConnection publish: true". A FAILED connection is not
    // that state — "Validation or provisioning failed, and the connection can't recover"
    // — so the request conflicts with the resource's current state. FAILED is reached
    // through the store, because no sequence of calls this emulator serves produces it.
    let wire = Wire::new();
    let case = "publishing a FAILED connection";
    let created: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &connection_input("SNOWFLAKE"),
            200,
        )
        .await;
    {
        let store = wire.store();
        let mut held = store.lock();
        let record = held
            .connection_mut(&created.id)
            .expect("the store holds the connection the create answered for");
        record.status = "FAILED".to_string();
        record.sub_status = None;
    }

    let (status, code, message) = wire
        .refused(
            case,
            "UpdateConnection",
            UPDATE_CONNECTION_INPUT_SCHEMA,
            &UpdateConnectionInput {
                connection_id: created.id.clone(),
                publish: Some(true),
                ..update_input()
            },
        )
        .await;
    assert_eq!(
        (status, code, message),
        (
            409,
            "ConflictException".to_string(),
            format!(
                "Connection {} is FAILED and is not waiting to be published.",
                created.arn
            )
        ),
        "case {case:?}: only a connection waiting at the validated milestone can be published"
    );
}

#[tokio::test]
async fn a_scope_that_widens_past_what_the_source_allows_is_refused() {
    // Two rules the update's own doc adds to the create's: a scope whose stored form
    // "has a selector with a glueService segment" cannot be replaced by an empty one and
    // every selector the new scope ADDS must name `glueService` too, while "You can keep
    // a selector that the stored scope already has, so resending the stored scope
    // unchanged succeeds"; and a DATABRICKS or SNOWFLAKE scope "names at most one
    // databricksCatalog or snowflakeDatabase, unless the existing scope already names
    // each one".
    let wire = given_catalog("a scope that widens").await;
    let case = "a connection scoped by service";
    let by_service = DataSourceScope {
        selectors: Some(vec![ResourceSelector {
            path: vec![
                segment("glueCatalog", GLUE_CATALOG_ARN),
                segment("glueService", "REDSHIFT"),
            ],
        }]),
    };
    let served: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &CreateConnectionInput {
                scope: Some(by_service.clone()),
                ..glue_connection_input("by-service")
            },
            200,
        )
        .await;

    let rows: &[(&str, DataSourceScope, Option<&str>)] = &[
        (
            "the stored scope resent unchanged",
            by_service.clone(),
            None,
        ),
        (
            "an empty scope over a scope that selects by service",
            DataSourceScope {
                selectors: Some(Vec::new()),
            },
            Some("The stored scope selects by service, so the new scope cannot be empty."),
        ),
        (
            "an added selector that names no service",
            DataSourceScope {
                selectors: Some(vec![
                    by_service.selectors.clone().unwrap_or_default()[0].clone(),
                    ResourceSelector {
                        path: vec![segment("glueDatabase", "sales")],
                    },
                ]),
            },
            Some(
                "The stored scope selects by service, so every selector the new scope adds must \
                 also name a glueService segment.",
            ),
        ),
    ];
    for (row, scope, refusal) in rows {
        let request = UpdateConnectionInput {
            connection_id: served.id.clone(),
            scope: Some(scope.clone()),
            ..update_input()
        };
        match refusal {
            Some(expected) => {
                let (status, code, message) = wire
                    .refused(row, "UpdateConnection", UPDATE_CONNECTION_INPUT_SCHEMA, &request)
                    .await;
                assert_eq!(
                    (status, code, message.as_str()),
                    (400, "ValidationException".to_string(), *expected),
                    "case {row:?}: the scope a service-selecting connection may take is refused \
                     as its own doc states"
                );
            }
            None => {
                let updated: UpdateConnectionOutput = wire
                    .served(row, "UpdateConnection", UPDATE_CONNECTION_INPUT_SCHEMA, &request, 200)
                    .await;
                assert_eq!(
                    scope_levels(updated.scope.as_ref()),
                    scope_levels(Some(scope)),
                    "case {row:?}: resending the stored scope unchanged must succeed, \
                     got {updated:?}"
                );
                poll_until_active(&wire, row, &served.id).await;
            }
        }
    }

    // The cardinality cap, on both types that carry one and on the create as well as the
    // update: `databricksCatalog` for DATABRICKS, `snowflakeDatabase` for SNOWFLAKE.
    let caps: &[(&str, &str)] = &[
        ("DATABRICKS", "databricksCatalog"),
        ("SNOWFLAKE", "snowflakeDatabase"),
    ];
    for (connection_type, level) in caps {
        let row = format!("two {level} segments on a {connection_type} connection");
        let two = DataSourceScope {
            selectors: Some(vec![
                ResourceSelector {
                    path: vec![segment(level, "first")],
                },
                ResourceSelector {
                    path: vec![segment(level, "second")],
                },
            ]),
        };
        let expected = format!(
            "A {connection_type} connection's scope names at most one {level}, and this scope \
             names 2."
        );

        // The create refuses it too, which is why the update can keep a stored scope.
        let (status, code, message) = wire
            .refused(
                &row,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &CreateConnectionInput {
                    scope: Some(two.clone()),
                    ..connection_input(connection_type)
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (400, "ValidationException".to_string(), expected.clone()),
            "case {row:?}: the create caps the scope at one catalog or database"
        );

        let third_party: CreateConnectionOutput = wire
            .served(
                &row,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &connection_input(connection_type),
                200,
            )
            .await;
        let (status, code, message) = wire
            .refused(
                &row,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &UpdateConnectionInput {
                    connection_id: third_party.id.clone(),
                    scope: Some(two.clone()),
                    ..update_input()
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (400, "ValidationException".to_string(), expected),
            "case {row:?}: so does the update, while the stored scope names neither"
        );

        // "unless the existing scope already names each one": a connection whose stored
        // scope names both keeps both.
        let one = DataSourceScope {
            selectors: Some(vec![ResourceSelector {
                path: vec![segment(level, "first")],
            }]),
        };
        let narrowed: UpdateConnectionOutput = wire
            .served(
                &row,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &UpdateConnectionInput {
                    connection_id: third_party.id.clone(),
                    scope: Some(one.clone()),
                    ..update_input()
                },
                200,
            )
            .await;
        assert_eq!(
            scope_levels(narrowed.scope.as_ref()),
            scope_levels(Some(&one)),
            "case {row:?}: one segment is always within the cap, got {narrowed:?}"
        );
    }
}

#[tokio::test]
async fn a_created_scope_naming_an_absent_glue_database_is_not_found() {
    // The create resolves a scope through the same reading of the Data Catalog, so a
    // scope it stores is one an update can resend unchanged.
    let wire = given_catalog("a created scope").await;
    let case = "a create whose scope names a database the catalog does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &CreateConnectionInput {
                scope: Some(database_scope("archive")),
                ..glue_connection_input("unscoped-source")
            },
        )
        .await;
    assert_eq!(
        (status, code, message.as_str()),
        (
            404,
            "ResourceNotFoundException".to_string(),
            "Glue database archive not found."
        ),
        "case {case:?}: the create must refuse a scope over a resource the source does not hold"
    );
}

#[tokio::test]
async fn an_update_this_connection_cannot_take_is_refused() {
    // Each row is a member whose own doc says what the service does with it, over the
    // connection type that doc names.
    let wire = given_catalog("refused updates").await;
    let glue = given_scoped_connection(&wire, "refused updates").await;
    let snowflake: CreateConnectionOutput = wire
        .served(
            "refused updates",
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &connection_input("SNOWFLAKE"),
            200,
        )
        .await;

    let rows: &[(&str, &str, UpdateConnectionInput, u16, &str, String)] = &[
        (
            "a connection this account does not hold",
            "conn-00000000000000000000000000000000",
            update_input(),
            404,
            "ResourceNotFoundException",
            "Connection not found: conn-00000000000000000000000000000000".to_string(),
        ),
        (
            "publish false",
            glue.id.as_str(),
            UpdateConnectionInput {
                publish: Some(false),
                ..update_input()
            },
            400,
            "ValidationException",
            "A connection cannot be unpublished. Delete the connection instead.".to_string(),
        ),
        (
            "a sync schedule for an event-driven source",
            glue.id.as_str(),
            UpdateConnectionInput {
                sync_schedule: Some(SyncSchedule::Frequency("DAILY".to_string())),
                ..update_input()
            },
            400,
            "ValidationException",
            "A GLUE_DATA_CATALOG connection is event-driven and does not take a sync schedule."
                .to_string(),
        ),
        (
            "an iamRole added to a Data Catalog connection stored without one",
            glue.id.as_str(),
            UpdateConnectionInput {
                access_config: Some(AccessConfig::iamRole(IamRoleAccess {
                    role_arn: "arn:aws:iam::000000000000:role/ContextRead".to_string(),
                })),
                ..update_input()
            },
            400,
            "ValidationException",
            "A GLUE_DATA_CATALOG connection stored without an iamRole cannot have one added. \
             Delete the connection and create it again to change how it reads its data source."
                .to_string(),
        ),
        (
            "a schedule catalog synchronization cannot run",
            snowflake.id.as_str(),
            UpdateConnectionInput {
                sync_schedule: Some(SyncSchedule::Frequency("WEEKLY".to_string())),
                ..update_input()
            },
            400,
            "ValidationException",
            "Catalog synchronization does not support the WEEKLY sync frequency. Specify one of \
             HOURLY, DAILY."
                .to_string(),
        ),
        (
            "a changed mapping list on a SNOWFLAKE connection",
            snowflake.id.as_str(),
            UpdateConnectionInput {
                glue_connection_mappings: Some(vec![GlueConnectionMapping {
                    path: vec![segment("snowflakeDatabase", "sales")],
                    glue_connection_arn: GLUE_CONNECTION_ARN.to_string(),
                }]),
                ..update_input()
            },
            400,
            "ValidationException",
            "A SNOWFLAKE connection's glueConnectionMappings are keyed by snowflakeDatabase and \
             cannot be changed. Omit the member or send the stored list unchanged."
                .to_string(),
        ),
    ];

    for (case, identifier, request, expected_status, expected_code, expected_message) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "UpdateConnection",
                UPDATE_CONNECTION_INPUT_SCHEMA,
                &UpdateConnectionInput {
                    connection_id: (*identifier).to_string(),
                    ..request.clone()
                },
            )
            .await;
        assert_eq!(
            (status, code, message),
            (
                *expected_status,
                (*expected_code).to_string(),
                expected_message.clone()
            ),
            "case {case:?}: the refusal must state what the member's own contract says"
        );
    }
}

/// An emulator whose Data Catalog holds [`DATABASES`], each built through AWS Glue's own
/// API, with one table under the first.
async fn given_catalog(case: &str) -> Wire {
    let wire = Wire::with_data_catalog();
    for database in DATABASES {
        wire.glue(
            case,
            "CreateDatabase",
            &json!({ "DatabaseInput": { "Name": database } }),
        )
        .await;
    }
    wire.glue(
        case,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASES[0],
            "TableInput": {
                "Name": TABLE,
                "StorageDescriptor": { "Columns": [{ "Name": "order_id", "Type": "int" }] },
            },
        }),
    )
    .await;
    wire
}

/// A `GLUE_DATA_CATALOG` connection scoped to the first seeded database.
async fn given_scoped_connection(wire: &Wire, case: &str) -> CreateConnectionOutput {
    wire.served(
        case,
        "CreateConnection",
        CREATE_CONNECTION_INPUT_SCHEMA,
        &CreateConnectionInput {
            scope: Some(database_scope(DATABASES[0])),
            ..glue_connection_input("catalog-source")
        },
        200,
    )
    .await
}

/// `GetConnection` on `identifier`, which must be served.
async fn get_connection(wire: &Wire, case: &str, identifier: &str) -> GetConnectionOutput {
    wire.served(
        case,
        "GetConnection",
        GET_CONNECTION_INPUT_SCHEMA,
        &GetConnectionInput {
            connection_id: identifier.to_string(),
        },
        200,
    )
    .await
}

/// Read the connection until its stored status reads ACTIVE, or the deadline passes.
/// Returns the last status seen.
async fn poll_until_active(wire: &Wire, case: &str, identifier: &str) -> String {
    let started = Instant::now();
    let mut status = String::new();
    while started.elapsed() < DEADLINE {
        status = get_connection(wire, case, identifier).await.status;
        if status == "ACTIVE" {
            return status;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    status
}

/// The members every row of this suite sends beside the one it is about:
/// `ingestionConfig` is "Required on every update".
fn update_input() -> UpdateConnectionInput {
    UpdateConnectionInput {
        ingestion_config: IngestionConfig {
            role_arn: INGESTION_ROLE_ARN.to_string(),
        },
        ..Default::default()
    }
}

/// A scope naming one AWS Glue database of the connection's Data Catalog, in the form the
/// hierarchy writes it: the catalog, then the database under it.
fn database_scope(database: &str) -> DataSourceScope {
    DataSourceScope {
        selectors: Some(vec![ResourceSelector {
            path: vec![
                segment("glueCatalog", GLUE_CATALOG_ARN),
                segment("glueDatabase", database),
            ],
        }]),
    }
}

/// One `{level, id}` path segment.
fn segment(level: &str, id: &str) -> PathSegment {
    PathSegment {
        level: level.to_string(),
        id: id.to_string(),
    }
}

/// A scope as its selectors' path segments, which is what makes two scopes comparable
/// without depending on how the shapes derive equality.
fn scope_levels(scope: Option<&DataSourceScope>) -> Vec<Vec<(String, String)>> {
    scope
        .and_then(|scope| scope.selectors.clone())
        .unwrap_or_default()
        .iter()
        .map(|selector| {
            selector
                .path
                .iter()
                .map(|segment| (segment.level.clone(), segment.id.clone()))
                .collect()
        })
        .collect()
}

/// The same reading of a mapping list: each entry's path and the AWS Glue connection it
/// binds.
fn mapping_paths(mappings: Option<&[GlueConnectionMapping]>) -> Vec<(Vec<String>, String)> {
    mappings
        .unwrap_or_default()
        .iter()
        .map(|mapping| {
            (
                mapping
                    .path
                    .iter()
                    .map(|segment| format!("{}={}", segment.level, segment.id))
                    .collect(),
                mapping.glue_connection_arn.clone(),
            )
        })
        .collect()
}
