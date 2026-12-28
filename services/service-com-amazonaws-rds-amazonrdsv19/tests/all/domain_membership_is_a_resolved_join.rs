// SPDX-License-Identifier: CC0-1.0

//! What a database's `DomainMemberships` REPORTS: the directory it actually joined, end to end
//! over the wire this service speaks (`awsQuery`), with the directories under test created and
//! deleted through the AWS Directory Service control plane mounted on the SAME engine — so the
//! inventory a join is resolved against is the one that plane wrote.
//!
//! THE RULE UNDER TEST: a `Domain` that NAMES a directory is resolved against the directories
//! the account holds before anything is written, on every operation whose model binds
//! `DomainNotFoundFault` — the creates and the restores as much as the modifications — and an
//! id the account holds no directory for is refused with that fault, HTTP 404, naming the id
//! the request sent; the resource is left exactly as it was, so a refused create leaves nothing
//! behind. A value that names NO directory — an absent member, an empty one, and the documented
//! value that takes a database out of its current domain — joins nothing and so records no
//! membership at all. What a database reports is therefore exactly the directory it joined, and
//! that membership's `Status` is where the join stands: the published transitional value until
//! this service's clock brings the join into force, and `joined` from then on.
//!
//! The rows span what the rule generalises over: the FORM of the value (a directory the account
//! holds, a second one, an id of the published form it never held, an id of hex letters, a
//! directory it created and deleted again, the removal value, an empty member), the SURFACE it
//! arrives on (the cluster create and the DB instance create, each paired with the modification
//! of the same resource) and the ORDER of the moves (a removal on an unjoined database, a join,
//! a removal of that join, a second join).

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_error, expect_ok, subtrees, text};
use crate::domain_iam_role_trust::{
    available_cluster, available_instance, create_directory, delete_directory,
    emulator_with_directory_service,
};
use crate::lifecycle_poll_loops::poll_until;

/// The modelled fault a `Domain` the account holds no directory for is refused with, and the
/// status it carries — written out here rather than imported from the implementation, so a
/// wrong constant there cannot make this pass.
const DOMAIN_NOT_FOUND: &str = "DomainNotFoundFault";
const NOT_FOUND_STATUS: u16 = 404;

/// The value that takes a database out of its current domain rather than naming one:
/// "Specify `none` to remove the cluster from its current domain."
const DOMAIN_REMOVAL: &str = "none";

/// The `DomainMembership$Status` values this suite admits, from the member's own documentation:
/// "Values include `joined`, `pending-join`, `failed`, and so on."
const JOINED: &str = "joined";
const PENDING_JOIN: &str = "pending-join";

/// The role every request here names beside its directory: a name this account's IAM holds
/// nothing under, which is no evidence against the role, so each row is decided by its DOMAIN
/// alone.
const DOMAIN_ROLE: &str = "emu-join-directoryservice-access";

/// The sentence a `Domain` naming no directory of the account is refused with, built from the id
/// the REQUEST sent.
fn expected_refusal(domain: &str) -> String {
    format!("Requested domain {domain} does not exist")
}

/// The surface one row is driven through: both carry a `Domain`, and both bind
/// `DomainNotFoundFault`.
#[derive(Debug, Clone, Copy)]
enum Surface {
    Cluster,
    Instance,
}

impl Surface {
    fn label(self) -> &'static str {
        match self {
            Self::Cluster => "DBCluster",
            Self::Instance => "DBInstance",
        }
    }

    /// Create the resource `identifier` joining `domain`, answering the status and body.
    async fn create(
        self,
        router: &MultiServiceRouter,
        identifier: &str,
        domain: &str,
    ) -> (u16, String) {
        match self {
            Self::Cluster => {
                call(
                    router,
                    "CreateDBCluster",
                    &[
                        ("DBClusterIdentifier", identifier),
                        ("Engine", "aurora-postgresql"),
                        ("Domain", domain),
                        ("DomainIAMRoleName", DOMAIN_ROLE),
                    ],
                )
                .await
            }
            Self::Instance => {
                call(
                    router,
                    "CreateDBInstance",
                    &[
                        ("DBInstanceIdentifier", identifier),
                        ("Engine", "postgres"),
                        ("DBInstanceClass", "db.t3.micro"),
                        ("AllocatedStorage", "20"),
                        ("MasterUsername", "emuadmin"),
                        ("MasterUserPassword", "emu-password-1"),
                        ("Domain", domain),
                        ("DomainIAMRoleName", DOMAIN_ROLE),
                    ],
                )
                .await
            }
        }
    }

    /// Move the resource `identifier` to `domain`, answering the status and body.
    async fn modify(
        self,
        router: &MultiServiceRouter,
        identifier: &str,
        domain: &str,
    ) -> (u16, String) {
        match self {
            Self::Cluster => {
                call(
                    router,
                    "ModifyDBCluster",
                    &[
                        ("DBClusterIdentifier", identifier),
                        ("Domain", domain),
                        ("DomainIAMRoleName", DOMAIN_ROLE),
                        ("ApplyImmediately", "true"),
                    ],
                )
                .await
            }
            Self::Instance => {
                call(
                    router,
                    "ModifyDBInstance",
                    &[
                        ("DBInstanceIdentifier", identifier),
                        ("Domain", domain),
                        ("DomainIAMRoleName", DOMAIN_ROLE),
                        ("ApplyImmediately", "true"),
                    ],
                )
                .await
            }
        }
    }

    /// The resource's own report, as the status and body of the describe that reads it.
    async fn describe(self, router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
        match self {
            Self::Cluster => {
                call(
                    router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", identifier)],
                )
                .await
            }
            Self::Instance => {
                call(
                    router,
                    "DescribeDBInstances",
                    &[("DBInstanceIdentifier", identifier)],
                )
                .await
            }
        }
    }

    /// Create the resource `identifier` with no domain at all and wait for it to be in service,
    /// the state a modification is served in.
    async fn available(self, router: &MultiServiceRouter, case: &str, identifier: &str) {
        match self {
            Self::Cluster => available_cluster(router, case, identifier).await,
            Self::Instance => available_instance(router, case, identifier).await,
        }
    }
}

/// The `(Domain, Status)` of every membership the resource reports, in reported order.
async fn memberships(
    router: &MultiServiceRouter,
    surface: Surface,
    case: &str,
    identifier: &str,
) -> Vec<(String, String)> {
    let described = expect_ok(case, surface.describe(router, identifier).await);
    subtrees(&described, "DomainMembership")
        .iter()
        .map(|membership| (text(membership, "Domain"), text(membership, "Status")))
        .collect()
}

/// What a row's `Domain` must leave behind.
#[derive(Debug, Clone)]
enum Outcome {
    /// The account holds the directory, so the database joins it and reports that membership.
    Joined(String),
    /// The value names no directory, so the call is served and no membership is recorded.
    NoMembership,
    /// The account holds no directory for the id, so the call is refused and nothing moves.
    Refused,
}

/// One row: the value a request's `Domain` carries, and what it must leave behind.
#[derive(Debug, Clone)]
struct DomainRow {
    case: &'static str,
    domain: String,
    outcome: Outcome,
}

/// The table, built once the directories it names exist.
fn domain_rows(held: &str, second: &str, deleted: &str) -> Vec<DomainRow> {
    vec![
        DomainRow {
            case: "a directory the account holds",
            domain: held.to_string(),
            outcome: Outcome::Joined(held.to_string()),
        },
        DomainRow {
            case: "a second directory the account holds",
            domain: second.to_string(),
            outcome: Outcome::Joined(second.to_string()),
        },
        DomainRow {
            // An id of the published form that was never created.
            case: "an id of the published form the account never held",
            domain: "d-1234567890".to_string(),
            outcome: Outcome::Refused,
        },
        DomainRow {
            case: "an id of hex letters the account never held",
            domain: "d-abcdefabcd".to_string(),
            outcome: Outcome::Refused,
        },
        DomainRow {
            case: "a directory the account created and deleted again",
            domain: deleted.to_string(),
            outcome: Outcome::Refused,
        },
        DomainRow {
            case: "the value that takes a database out of its domain",
            domain: DOMAIN_REMOVAL.to_string(),
            outcome: Outcome::NoMembership,
        },
        DomainRow {
            case: "an empty Domain, which names no directory",
            domain: String::new(),
            outcome: Outcome::NoMembership,
        },
    ]
}

/// Assert the membership list a database reports is exactly `expected`, and that a membership it
/// does report carries a published status which the clock takes to `joined`.
async fn assert_membership(
    router: &MultiServiceRouter,
    surface: Surface,
    case: &str,
    identifier: &str,
    expected: Option<&str>,
) {
    let reported = memberships(router, surface, case, identifier).await;
    let domains: Vec<&str> = reported
        .iter()
        .map(|(domain, _status)| domain.as_str())
        .collect();
    assert_eq!(
        domains,
        expected.into_iter().collect::<Vec<&str>>(),
        "case {case:?} on {}: expected the memberships {expected:?}, got {reported:?}",
        surface.label()
    );
    let Some((domain, status)) = reported.first() else {
        return;
    };
    assert!(
        status == JOINED || status == PENDING_JOIN,
        "case {case:?} on {}: expected a published DomainMembership Status for {domain}, got \
         {status:?}",
        surface.label()
    );
    // And the join this service accepted comes into force on its own: the status is polled, not
    // waited out, so the loop ends on the CONDITION rather than on a span.
    poll_until(
        case,
        &format!("the membership of {identifier} reaching {JOINED}"),
        || surface.describe(router, identifier),
        |status, body| {
            status == 200
                && subtrees(body, "DomainMembership")
                    .first()
                    .is_some_and(|membership| text(membership, "Status") == JOINED)
        },
    )
    .await;
}

/// RULE, on the CREATE surfaces: a create resolves the `Domain` it names against the directories
/// the account holds, joins one it holds, records no membership for a value naming no directory,
/// and is refused with the modelled `DomainNotFoundFault` — leaving NO resource behind — for an
/// id it holds no directory for.
#[tokio::test]
async fn a_create_resolves_its_domain_against_the_directories_the_account_holds() {
    let router = emulator_with_directory_service();
    let held = create_directory(&router, "emu-join-held.example.com").await;
    let second = create_directory(&router, "emu-join-second.example.com").await;
    let deleted = create_directory(&router, "emu-join-deleted.example.com").await;
    delete_directory(&router, &deleted).await;

    for (index, row) in domain_rows(&held, &second, &deleted).iter().enumerate() {
        for surface in [Surface::Cluster, Surface::Instance] {
            let identifier = format!(
                "emu-join-create-{}-{index}",
                match surface {
                    Surface::Cluster => "cluster",
                    Surface::Instance => "instance",
                }
            );
            let answered = surface.create(&router, &identifier, &row.domain).await;
            match &row.outcome {
                Outcome::Refused => {
                    let body =
                        expect_error(row.case, answered, NOT_FOUND_STATUS, DOMAIN_NOT_FOUND);
                    assert_eq!(
                        text(&body, "Message"),
                        expected_refusal(&row.domain),
                        "case {:?} on {}: expected the sentence naming the directory the \
                         account holds none for, got {body}",
                        row.case,
                        surface.label()
                    );
                    let (status, described) = surface.describe(&router, &identifier).await;
                    assert_eq!(
                        status,
                        NOT_FOUND_STATUS,
                        "case {:?} on {}: a refused create must leave nothing behind, got \
                         {status} {described}",
                        row.case,
                        surface.label()
                    );
                }
                Outcome::Joined(directory) => {
                    expect_ok(row.case, answered);
                    assert_membership(
                        &router,
                        surface,
                        row.case,
                        &identifier,
                        Some(directory.as_str()),
                    )
                    .await;
                }
                Outcome::NoMembership => {
                    expect_ok(row.case, answered);
                    assert_membership(&router, surface, row.case, &identifier, None).await;
                }
            }
        }
    }
}

/// One move of a database already in service: the value its `Domain` carries, and the membership
/// it must report afterwards.
struct MoveRow {
    case: &'static str,
    domain: String,
    /// The directory the database must report as its one membership, or `None` for a database
    /// that must report none at all.
    expected: Option<String>,
}

/// RULE, on the MODIFICATION surfaces: the membership a database reports follows the moves it was
/// given — a value naming a directory the account holds joins it, and the removal value and an
/// empty one take the database out of its domain rather than being recorded as domains of their
/// own, whether the database was joined before the call or not.
#[tokio::test]
async fn a_move_records_the_directory_it_resolved_and_nothing_else() {
    let router = emulator_with_directory_service();
    let held = create_directory(&router, "emu-join-move-held.example.com").await;
    let second = create_directory(&router, "emu-join-move-second.example.com").await;

    let moves = vec![
        MoveRow {
            // The recorded instance of this defect: a value that joins nothing, on a database
            // that is not joined to anything.
            case: "the removal value on an unjoined database",
            domain: DOMAIN_REMOVAL.to_string(),
            expected: None,
        },
        MoveRow {
            case: "a directory the account holds",
            domain: held.clone(),
            expected: Some(held.clone()),
        },
        MoveRow {
            case: "the removal value on a joined database",
            domain: DOMAIN_REMOVAL.to_string(),
            expected: None,
        },
        MoveRow {
            case: "a second directory the account holds",
            domain: second.clone(),
            expected: Some(second.clone()),
        },
        MoveRow {
            case: "an empty Domain on a joined database",
            domain: String::new(),
            expected: None,
        },
    ];

    for surface in [Surface::Cluster, Surface::Instance] {
        let identifier = match surface {
            Surface::Cluster => "emu-join-move-cluster",
            Surface::Instance => "emu-join-move-instance",
        };
        surface
            .available(&router, "the database under test", identifier)
            .await;
        assert_membership(&router, surface, "before any move", identifier, None).await;
        for row in &moves {
            expect_ok(
                row.case,
                surface.modify(&router, identifier, &row.domain).await,
            );
            assert_membership(
                &router,
                surface,
                row.case,
                identifier,
                row.expected.as_deref(),
            )
            .await;
        }
    }
}
