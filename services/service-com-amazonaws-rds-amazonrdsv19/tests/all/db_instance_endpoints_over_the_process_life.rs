// SPDX-License-Identifier: CC0-1.0

//! What a DB instance's ENGINE ENDPOINT costs the emulator over the LIFE of the process that
//! serves it.
//!
//! RULE under test: **the endpoint a DB instance publishes is a resource OF that instance — it
//! is opened when Amazon RDS creates the instance and released when that instance is deleted —
//! so provisioning does not degrade with how much this process has already served: the instance
//! created after many have come and gone, and the one created after a Region has held its whole
//! allowance of them at once and released it, each reach `available` carrying a dialable endpoint
//! of this emulator's own, and a manual snapshot taken of one settles `available`, exactly as the
//! first instance of a fresh process does.**
//!
//! Why it matters: an emulator is started once and then serves everything a client does to it.
//! A control plane that could provision a database only while the process was young would leave
//! every later caller — a CloudFormation deployment waiting for `AWS::RDS::DBInstance` to be
//! reported ready, an SDK waiter polling `DescribeDBInstances`, a snapshot export staged on
//! either — waiting on a resource that never comes up, with nothing in any answer saying why.
//! From outside, a create whose endpoint cannot be opened and a create that is merely slow look
//! the same, and the wait that follows is indistinguishable from a resource that never settles.
//!
//! What the sibling suites pin and this one does not:
//! [`crate::db_instance_engine_endpoint`] asserts what ONE published endpoint serves — the
//! engine's own handshake, its sessions and the parameter that admits a plaintext one — and
//! [`crate::db_instances`] the control-plane envelope of one create. Neither says anything about
//! the NUMBER of instances this process has already opened and closed an endpoint for, which is
//! the only thing that differs between the first caller of a fresh emulator and the thousandth
//! caller of a long-running one.
//!
//! The rows differ along what the rule generalises over: how much this process has already
//! served before the instance under test is created (nothing, many instances created and deleted
//! one after another, the Region's whole allowance held at once and then released), and the
//! engine family the endpoints opened and released speak for (PostgreSQL and MySQL, whose wires
//! are served by different handlers).
//!
//! Every wait here is on the CONDITION the next step needs, through the poll loop this test
//! target shares ([`crate::lifecycle_poll_loops::poll_until`]), whose deadline is generous beside
//! every span this service gives these transitions; nothing asserts on how long the host took.

use service_com_amazonaws_rds_amazonrdsv19::state::DB_INSTANCE_QUOTA_PER_REGION;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, text, texts};
use crate::lifecycle_poll_loops::poll_until;

/// The master user every instance below is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "churnadmin";
const MASTER_PASSWORD: &str = "churn-Secret-99";

/// The smallest burstable class, which is all an endpoint needs.
const INSTANCE_CLASS: &str = "db.t3.micro";

/// `DBInstance$DBInstanceStatus` — what an instance reports once it serves connections.
const INSTANCE_AVAILABLE: &str = "available";
/// `DBSnapshot$Status` — what a manual snapshot reports once it holds a restorable copy.
const SNAPSHOT_AVAILABLE: &str = "available";

/// What this process has already served before the instance under test is created.
#[derive(Debug, Clone, Copy)]
enum Served {
    /// Nothing: the instance under test is the first this emulator ever created.
    Nothing,
    /// `count` instances, each created and then deleted before the next one — the shape a
    /// process that has been serving clients for a while is in.
    OneAfterAnother(usize),
    /// `count` instances held at ONCE and then deleted together, which is how a Region reaches
    /// its whole allowance of them before anything is released.
    HeldAtOnceThenReleased(usize),
}

/// One row: what the process had already served, and the engine the instance under test runs.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    served: Served,
    engine: &'static str,
}

/// How many instances the churning rows put through this process before the instance under
/// test.
///
/// Chosen well above the Region's own allowance ([`DB_INSTANCE_QUOTA_PER_REGION`]), so the row
/// really exercises a process that has opened and closed more endpoints than it can ever hold at
/// once, and small enough that the suite stays fast.
const CHURNED: usize = 3 * DB_INSTANCE_QUOTA_PER_REGION;

/// How many of those the row puts through before it waits for the Region to be empty again.
///
/// An instance on its way out is still one the Region HOLDS until the clock makes its removal
/// due, so a row that created and deleted without ever looking would be racing that clock against
/// its own allowance — on a host fast enough, the deletes of a whole batch are all still pending
/// when the next create arrives. Half the allowance leaves the other half free whatever the host's
/// speed, and the row then waits for the condition a client waits for before provisioning the
/// next database.
const CHURNED_BEFORE_A_LOOK: usize = DB_INSTANCE_QUOTA_PER_REGION / 2;

const ROWS: &[Row] = &[
    Row {
        case: "the first instance of a fresh emulator",
        served: Served::Nothing,
        engine: "postgres",
    },
    Row {
        case: "an instance created after many have come and gone",
        served: Served::OneAfterAnother(CHURNED),
        engine: "postgres",
    },
    Row {
        case: "a MySQL instance created after many have come and gone",
        served: Served::OneAfterAnother(CHURNED),
        engine: "mysql",
    },
    Row {
        case: "an instance created after the Region held its whole allowance at once",
        served: Served::HeldAtOnceThenReleased(DB_INSTANCE_QUOTA_PER_REGION),
        engine: "postgres",
    },
];

/// `CreateDBInstance` for `identifier` on `engine`, answered with the HTTP status and body.
async fn create(router: &MultiServiceRouter, identifier: &str, engine: &str) -> (u16, String) {
    call(
        router,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", identifier.to_string()),
            ("Engine", engine.to_string()),
            ("DBInstanceClass", INSTANCE_CLASS.to_string()),
            ("AllocatedStorage", "20".to_string()),
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await
}

/// `DeleteDBInstance` for `identifier`, keeping no final snapshot — the instance is released,
/// and with it the endpoint it published.
async fn delete(router: &MultiServiceRouter, case: &str, identifier: &str) {
    let (code, body) = call(
        router,
        "DeleteDBInstance",
        &[
            ("DBInstanceIdentifier", identifier.to_string()),
            ("SkipFinalSnapshot", "true".to_string()),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the delete of {identifier:?} to be accepted, got {code} with \
         {body}"
    );
}

/// Read `action` again until the answer it serves reports `tag` settled at `settled_at`, and
/// answer that body — the positive condition, so a transient status of this service's own cannot
/// end the wait. Driven through the poll loop this test target shares.
async fn read_until(
    router: &MultiServiceRouter,
    case: &str,
    what: &str,
    action: &str,
    params: &[(&str, String)],
    tag: &str,
    settled_at: &str,
) -> String {
    let (body, _polls) = poll_until(
        case,
        what,
        || call(router, action, params),
        |status, body| status == 200 && text(body, tag) == settled_at,
    )
    .await;
    body
}

/// Put through this process whatever `served` says came before the instance under test, on
/// `engine` — the row's own wire, so the listeners the churn opens and releases are the kind the
/// instance under test then asks for.
///
/// Every instance it creates is deleted again, so what the row leaves behind is only what the
/// process has already DONE — never a Region holding records the instance under test would
/// collide with or be refused room beside.
async fn serve_what_came_before(
    router: &MultiServiceRouter,
    case: &str,
    served: Served,
    engine: &str,
) {
    match served {
        Served::Nothing => {}
        Served::OneAfterAnother(count) => {
            for round in 0..count {
                let identifier = format!("churn-past-{round}");
                let (code, body) = create(router, &identifier, engine).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected instance {round} of the churn to be created, got \
                     {code} with {body}"
                );
                delete(router, case, &identifier).await;
                // Never more than half the Region's allowance on its way out at once
                // ([`CHURNED_BEFORE_A_LOOK`]).
                if (round + 1) % CHURNED_BEFORE_A_LOOK == 0 {
                    wait_until_the_region_is_empty(router, case).await;
                }
            }
        }
        Served::HeldAtOnceThenReleased(count) => {
            for round in 0..count {
                let identifier = format!("churn-held-{round}");
                let (code, body) = create(router, &identifier, engine).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected instance {round} of the Region's allowance to be \
                     created, got {code} with {body}"
                );
            }
            for round in 0..count {
                delete(router, case, &format!("churn-held-{round}")).await;
            }
            // An instance on its way out is still one this Region HOLDS — it is released when
            // the clock makes its removal due — so what the row waits for here is the condition a
            // client waits for before it provisions the next database: the Region reporting the
            // released instances gone.
            wait_until_the_region_is_empty(router, case).await;
        }
    }
}

/// Read `DescribeDBInstances` again until the Region reports no DB instance at all.
async fn wait_until_the_region_is_empty(router: &MultiServiceRouter, case: &str) {
    poll_until(
        case,
        "the released instances",
        || call(router, "DescribeDBInstances", NO_PARAMS),
        |status, body| status == 200 && texts(body, "DBInstanceIdentifier").is_empty(),
    )
    .await;
}

/// A call that carries no parameters beyond `Action` and `Version`.
const NO_PARAMS: &[(&str, String); 0] = &[];

/// RULE: see the module docs — the endpoint is the instance's, so an instance created after this
/// process has opened and released many of them comes up `available` with a dialable endpoint of
/// its own, and a manual snapshot of it settles `available`.
#[tokio::test]
async fn an_instance_comes_up_with_its_own_endpoint_however_much_this_process_has_served() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        serve_what_came_before(&router, case, row.served, row.engine).await;

        // ---- the instance under test: created, available, and carrying an endpoint ----
        let identifier = "churn-subject";
        let (code, created) = create(&router, identifier, row.engine).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the create to be accepted however much this process has \
             already served, got {code} with {created}"
        );
        let settled = read_until(
            &router,
            case,
            "the DB instance",
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier.to_string())],
            "DBInstanceStatus",
            INSTANCE_AVAILABLE,
        )
        .await;
        let status = text(&settled, "DBInstanceStatus");
        assert_eq!(
            status, INSTANCE_AVAILABLE,
            "case {case:?}: expected the instance to settle {INSTANCE_AVAILABLE:?}, got \
             {status:?} in {settled}"
        );

        // The endpoint is an address of this emulator's own, which is what makes it one a
        // client can open a session on — never a public name nothing here answers on.
        let address = text(&settled, "Address");
        let port = text(&settled, "Port");
        let parsed: std::net::IpAddr = address.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected an address of this emulator's own, got {address:?}")
        });
        assert!(
            parsed.is_loopback(),
            "case {case:?}: expected a loopback address of this emulator's own, got {parsed:?}"
        );
        assert!(
            port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {case:?}: expected the port the engine listener is bound to, got {port:?}"
        );

        // ---- and a manual snapshot of that instance settles, which is what an export reads ----
        let snapshot = format!("{identifier}-snap");
        let (code, taken) = call(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("DBSnapshotIdentifier", snapshot.clone()),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the manual snapshot to be accepted, got {code} with {taken}"
        );
        let reported = read_until(
            &router,
            case,
            "the manual snapshot",
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", snapshot.clone())],
            "Status",
            SNAPSHOT_AVAILABLE,
        )
        .await;
        let status = text(&reported, "Status");
        assert_eq!(
            status, SNAPSHOT_AVAILABLE,
            "case {case:?}: expected the manual snapshot to settle {SNAPSHOT_AVAILABLE:?}, got \
             {status:?} in {reported}"
        );
    }
}
