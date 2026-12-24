// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCE two cluster-scoped collisions of this service carry.
//!
//! The rule under test: a refusal is worded as Amazon RDS words it for that fault on that
//! operation — its fixed text exactly, with only the variable parts the service itself puts
//! in it, taken from the request — rather than the wording of a neighbouring operation or of
//! a neighbouring kind of resource. Over the two collisions this suite spans:
//!
//! * a COPY of a parameter group onto a name the Region already holds answers
//!   `DBParameterGroupAlreadyExists` (400) with the sentence the CONTROL PLANE that owns the
//!   held group words that collision with — which the group's family names. Amazon RDS's own
//!   cluster parameter groups are reported with the KIND of group that is held — a cluster
//!   parameter group — so a client cannot read it as the DB (instance) parameter group
//!   collision; the graph control plane this same front door serves answers the DB-group
//!   sentence, the same text without that leading word, at BOTH of its levels. Both levels
//!   and both wordings are rows of the table, each as the contrast that pins the others;
//! * a RENAME of a DB cluster onto an identifier a live cluster already holds answers
//!   `DBClusterAlreadyExistsFault` (400) with a sentence that names the identifier the
//!   request asked for and the remedy — the caller picks another one — where the CREATE that
//!   names a taken identifier answers a fixed sentence carrying nothing of the request
//!   (`already_exists_refusal_sentences`, which pins that half).
//!
//! The tables span what the rules generalise over: the shape of the name or identifier the
//! request carried (plain, hyphen-bearing, digit-bearing, a single letter, mixed case
//! against the lowercase spelling it is stored under), the family or engine the resource
//! runs — including the families of a sibling control plane served on this same door — and —
//! for the copy — both levels of parameter group. Each row also reads the held resource back,
//! so a refusal that changed something fails the case.
//!
//! Every call goes over the wire through `crate::db_instances::emulator`, so every assertion
//! reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::create_available_cluster;
use crate::db_instances::{call, emulator, expect_error, expect_ok, text};

/// The `awsQueryError` code of `DBParameterGroupAlreadyExistsFault`.
const ALREADY_EXISTS: &str = "DBParameterGroupAlreadyExists";

/// The `awsQueryError` code of `DBClusterAlreadyExistsFault`.
const CLUSTER_ALREADY_EXISTS: &str = "DBClusterAlreadyExistsFault";

/// Which level of parameter group a copy row is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Cluster,
    Instance,
}

impl Level {
    fn create(self) -> &'static str {
        match self {
            Self::Cluster => "CreateDBClusterParameterGroup",
            Self::Instance => "CreateDBParameterGroup",
        }
    }

    fn copy(self) -> &'static str {
        match self {
            Self::Cluster => "CopyDBClusterParameterGroup",
            Self::Instance => "CopyDBParameterGroup",
        }
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Cluster => "DescribeDBClusterParameterGroups",
            Self::Instance => "DescribeDBParameterGroups",
        }
    }

    fn name_member(self) -> &'static str {
        match self {
            Self::Cluster => "DBClusterParameterGroupName",
            Self::Instance => "DBParameterGroupName",
        }
    }

    fn source_member(self) -> &'static str {
        match self {
            Self::Cluster => "SourceDBClusterParameterGroupIdentifier",
            Self::Instance => "SourceDBParameterGroupIdentifier",
        }
    }

    fn target_member(self) -> &'static str {
        match self {
            Self::Cluster => "TargetDBClusterParameterGroupIdentifier",
            Self::Instance => "TargetDBParameterGroupIdentifier",
        }
    }

    fn description_member(self) -> &'static str {
        match self {
            Self::Cluster => "TargetDBClusterParameterGroupDescription",
            Self::Instance => "TargetDBParameterGroupDescription",
        }
    }
}

/// One copy row: the level, the family both groups are of, the two names, and whether the
/// control plane that family belongs to names the kind of group held.
struct CopyRow {
    case: &'static str,
    level: Level,
    family: &'static str,
    source: &'static str,
    /// The name the copy asks for, as the request spells it.
    target: &'static str,
    /// Whether this row's refusal names the KIND of group that is held. Written out per
    /// row rather than derived from the level or the family, so the emulator's own reading
    /// of which control plane owns the family is not also the test's.
    names_the_kind: bool,
}

impl CopyRow {
    /// The sentence this row's collision carries for the held name, written out as a
    /// LITERAL so a drift in the emulator's wording fails this test rather than moving with
    /// it: the fixed text around the one variable part, the held name.
    fn already_exists(&self, named: &str) -> String {
        if self.names_the_kind {
            format!("Cluster Parameter group {named} already exists")
        } else {
            format!("Parameter group {named} already exists")
        }
    }
}

/// The rows the copy rule is asserted over.
const COPY_ROWS: &[CopyRow] = &[
    CopyRow {
        case: "a cluster group, a plain hyphen-bearing target",
        level: Level::Cluster,
        family: "aurora-mysql8.0",
        source: "emu-copy-src-aurora",
        target: "emu-copy-held-aurora",
        names_the_kind: true,
    },
    CopyRow {
        case: "a cluster group of another engine, a digit-bearing target",
        level: Level::Cluster,
        family: "aurora-postgresql16",
        source: "emu-copy-src-pg-2026",
        target: "emu-copy-held-pg-2026",
        names_the_kind: true,
    },
    CopyRow {
        case: "a cluster group of a service-defined family, a single-letter target",
        level: Level::Cluster,
        family: "docdb5.0",
        source: "emu-copy-src-docdb",
        target: "e",
        names_the_kind: true,
    },
    CopyRow {
        case: "a cluster group whose target is asked for in mixed case",
        level: Level::Cluster,
        family: "aurora-mysql8.0",
        source: "emu-copy-src-mixed",
        target: "Emu-Copy-Held-Mixed",
        names_the_kind: true,
    },
    // The graph control plane's own families, served on this same front door: its cluster
    // groups are reported with the DB-group sentence, so a row of each of the families this
    // door publishes for that engine — the versioned ones and the 1.1 family the engine
    // writes without a dotted version.
    CopyRow {
        case: "a graph-engine cluster group, a plain hyphen-bearing target",
        level: Level::Cluster,
        family: "neptune1.4",
        source: "emu-copy-src-graph",
        target: "emu-copy-held-graph",
        names_the_kind: false,
    },
    CopyRow {
        case: "a graph-engine cluster group of an earlier family, a digit-bearing target",
        level: Level::Cluster,
        family: "neptune1.2",
        source: "emu-copy-src-graph-12",
        target: "emu-copy-held-graph-2026",
        names_the_kind: false,
    },
    CopyRow {
        case: "a graph-engine cluster group of the undotted family, a single-letter target",
        level: Level::Cluster,
        family: "neptune1",
        source: "emu-copy-src-graph-11",
        target: "g",
        names_the_kind: false,
    },
    CopyRow {
        case: "a graph-engine cluster group whose target is asked for in mixed case",
        level: Level::Cluster,
        family: "neptune1.3",
        source: "emu-copy-src-graph-mixed",
        target: "Emu-Copy-Held-Graph-Mixed",
        names_the_kind: false,
    },
    CopyRow {
        case: "a DB parameter group, the contrast the cluster sentence is read against",
        level: Level::Instance,
        family: "mysql8.0",
        source: "emu-copy-src-instance",
        target: "emu-copy-held-instance",
        names_the_kind: false,
    },
    CopyRow {
        case: "a DB parameter group of another engine, mixed case",
        level: Level::Instance,
        family: "postgres17",
        source: "emu-copy-src-instance-pg",
        target: "Emu-Copy-Held-Instance-PG",
        names_the_kind: false,
    },
    CopyRow {
        case: "a graph-engine DB parameter group, the level that wording is shared with",
        level: Level::Instance,
        family: "neptune1.4",
        source: "emu-copy-src-graph-instance",
        target: "emu-copy-held-graph-instance",
        names_the_kind: false,
    },
];

/// Create one parameter group of the row's level.
async fn create_group(router: &MultiServiceRouter, row: &CopyRow, name: &str) {
    expect_ok(
        row.case,
        call(
            router,
            row.level.create(),
            &[
                (row.level.name_member(), name),
                ("DBParameterGroupFamily", row.family),
                ("Description", "a group under test"),
            ],
        )
        .await,
    );
}

#[tokio::test]
async fn a_parameter_group_copy_onto_a_taken_name_is_worded_by_the_plane_that_owns_it() {
    let router = emulator();

    for row in COPY_ROWS {
        let case = row.case;
        create_group(&router, row, row.source).await;
        create_group(&router, row, row.target).await;

        let refused = expect_error(
            case,
            call(
                &router,
                row.level.copy(),
                &[
                    (row.level.source_member(), row.source),
                    (row.level.target_member(), row.target),
                    (row.level.description_member(), "a copy under test"),
                ],
            )
            .await,
            400,
            ALREADY_EXISTS,
        );
        let held_as = row.target.to_ascii_lowercase();
        assert_eq!(
            text(&refused, "Message"),
            row.already_exists(&held_as),
            "case {case:?}: expected the sentence the control plane that owns this group \
             words the collision with, got {refused}"
        );

        // The refused copy left the group that holds the name as it was.
        let described = expect_ok(
            case,
            call(
                &router,
                row.level.describe(),
                &[(row.level.name_member(), held_as.as_str())],
            )
            .await,
        );
        assert_eq!(
            (
                text(&described, row.level.name_member()),
                text(&described, "DBParameterGroupFamily"),
            ),
            (held_as.clone(), row.family.to_string()),
            "case {case:?}: a refused copy must leave the held group as it was, got \
             {described}"
        );
    }
}

/// One rename row: the engine both clusters run and the two identifiers.
struct RenameRow {
    case: &'static str,
    engine: &'static str,
    /// The cluster the rename is asked of.
    from: &'static str,
    /// The identifier a live cluster already holds, as the request spells it.
    onto: &'static str,
}

/// The rows the rename rule is asserted over.
const RENAME_ROWS: &[RenameRow] = &[
    RenameRow {
        case: "an Aurora MySQL cluster, a plain hyphen-bearing identifier",
        engine: "aurora-mysql",
        from: "emu-rename-a",
        onto: "emu-rename-b",
    },
    RenameRow {
        case: "an Aurora PostgreSQL cluster, a digit-bearing identifier",
        engine: "aurora-postgresql",
        from: "emu-rename-pg-a-2026",
        onto: "emu-rename-pg-b-2026",
    },
    RenameRow {
        case: "a rename onto a single-letter identifier",
        engine: "aurora-mysql",
        from: "emu-rename-single-a",
        onto: "e",
    },
    RenameRow {
        case: "a rename asked for in mixed case",
        engine: "aurora-mysql",
        from: "emu-rename-mixed-a",
        onto: "Emu-Rename-Mixed-B",
    },
];

#[tokio::test]
async fn a_cluster_rename_onto_a_held_identifier_names_it_and_the_remedy() {
    let router = emulator();

    for row in RENAME_ROWS {
        let case = row.case;
        let held_as = row.onto.to_ascii_lowercase();
        create_available_cluster(&router, row.from, row.engine, &[]).await;
        create_available_cluster(&router, &held_as, row.engine, &[]).await;

        let refused = expect_error(
            case,
            call(
                &router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", row.from),
                    ("NewDBClusterIdentifier", row.onto),
                    ("ApplyImmediately", "true"),
                ],
            )
            .await,
            400,
            CLUSTER_ALREADY_EXISTS,
        );
        assert_eq!(
            text(&refused, "Message"),
            // The sentence as a LITERAL: fixed text around the one variable part, which is
            // the identifier the request asked for.
            format!(
                "DB Cluster with identifier {held_as} already exists, please pick another \
                 identifier."
            ),
            "case {case:?}: expected the rename sentence naming {held_as}, got {refused}"
        );

        // The refusal is about the identifier, not about renaming: a rename onto a FREE
        // identifier is served, and the cluster answers to it afterwards.
        let free = format!("{}-moved", row.from);
        expect_ok(
            case,
            call(
                &router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", row.from),
                    ("NewDBClusterIdentifier", free.as_str()),
                    ("ApplyImmediately", "true"),
                ],
            )
            .await,
        );
        let described = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", free.as_str())],
            )
            .await,
        );
        assert_eq!(
            text(&described, "DBClusterIdentifier"),
            free,
            "case {case:?}: the served rename must leave the cluster under its new \
             identifier, got {described}"
        );
        // …and the cluster that held the identifier is still there, under it.
        let holder = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", held_as.as_str())],
            )
            .await,
        );
        assert_eq!(
            text(&holder, "DBClusterIdentifier"),
            held_as,
            "case {case:?}: the refused rename must leave the holding cluster as it was, got \
             {holder}"
        );
    }
}
