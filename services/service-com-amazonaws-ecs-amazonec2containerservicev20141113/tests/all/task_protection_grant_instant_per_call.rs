// SPDX-License-Identifier: CC0-1.0

//! The INSTANT a scale-in protection grant is measured from, across the tasks ONE call names —
//! driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rule under test
//!
//! > A scale-in protection grant is measured from the instant of the CALL that makes it: every
//! > `UpdateTaskProtection` that turns protection on stores, for EVERY task it names, that
//! > call's own instant plus the period the call named (the period the member documents when it
//! > names none), replacing whatever window those tasks already held and leaving the window of
//! > every task it did NOT name exactly where it was. Those stored instants are what the reports
//! > answer — the report naming the tasks and the report naming none, which asks about the whole
//! > cluster — for as long as the protection is held, so a LATER call naming the SAME period
//! > answers windows further on by the time that passed between the two calls, however many
//! > tasks each of the two calls named.
//!
//! The docs the rule is read off, each from this service's own model
//! (`smithy_query(query="doc",shape="UpdateTaskProtectionRequest",member="expiresInMinutes")`,
//! `(shape="UpdateTaskProtectionRequest",member="tasks")` and
//! `(shape="ProtectedTask",member="expirationDate")`):
//!
//! * `UpdateTaskProtectionRequest$expiresInMinutes`: "you can specify the duration for task
//!   protection in minutes. You can specify a value from 1 minute to up to 2,880 minutes (48
//!   hours) ... After this time period lapses, protectionEnabled will be reset to false. If you
//!   don't specify the time, then the task is automatically protected for 120 minutes (2
//!   hours)."
//! * `UpdateTaskProtection`: "The `expiresInMinutes` property is always reset when you invoke
//!   this operation for a task that already has `protectionEnabled` set to true. You can keep
//!   extending the protection expiration period of a task by invoking this operation
//!   repeatedly."
//! * `UpdateTaskProtectionRequest$tasks`: "A list of up to 10 task IDs or full ARN entries."
//! * `ProtectedTask$expirationDate`: "The epoch time when protection for the task will expire."
//! * `GetTaskProtection` is `@readonly`, and its own `tasks` member is optional — a request that
//!   names none asks about the cluster — so neither form of the report is what changes a window.
//!
//! # What the rows span
//!
//! Two dimensions of the same rule, crossed:
//!
//! * the PERIOD the call names — the two bounds `expiresInMinutes` publishes (1 and 2,880
//!   minutes), a value inside them, and the member left out, whose 120 minutes the member
//!   documents as well;
//! * the COUNT of tasks ONE call names — every task of the service in a single call (what the
//!   `tasks` list is for), and one call per task.
//!
//! A window KEPT from an earlier call rather than reset from the later one passes no row, since
//! each row applies its period to tasks a row before it protected for a different period; and a
//! grant that wrote more tasks than it named passes neither the scope suite below nor the
//! cluster-wide report every row reads.
//!
//! Nothing here reaches into the state struct: the cluster, the revision and the service are
//! created through the ECS front door, and every value asserted is read back through
//! `ListTasks`, `DescribeTasks`, `UpdateTaskProtection` and `GetTaskProtection`. Nothing waits
//! out a span either — the hold between two grants is spent READING the protection until the
//! clock has moved on, which is what a client refreshing protection from inside a long-running
//! task does.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, service,
};
use crate::list_service_deployments::epoch_seconds;

/// The cluster the service below runs in. It holds no container instance: a Fargate service
/// places its tasks on capacity nobody registers.
const CLUSTER: &str = "protectbatch";

/// The task-definition family that service runs, and the container of its one revision.
const FAMILY: &str = "protectbatchfamily";
const CONTAINER: &str = "app";

/// The service whose tasks every row protects.
const SERVICE: &str = "protectbatchservice";

/// How many tasks it keeps: more than one, so a call that names SEVERAL tasks is a different
/// call from one that names a single task, and so a grant can leave a task it did not name
/// alone. Well inside the ten `UpdateTaskProtectionRequest$tasks` publishes, which is what keeps
/// the suite's estate small.
const TASKS: usize = 3;

/// The program the container runs: the shape a long-running service container takes, so every
/// task a row protects is up for every read the row makes of it.
const LONG_WAIT: &str = "sleep 3600";

/// How far the clock must move between two grants of one row: enough that the instants a
/// response reports, truncated to the millisecond, cannot collapse onto each other, so the
/// forward shift the second grant owes is a shift the reports can show. The hold that spends it
/// is a loop of READS rather than a wait.
const MOVE_ON: f64 = 0.25;

/// How long the reads of that hold are spaced apart, and the fewest it must take: the hold ends
/// on the CLOCK rather than on a count, so the count is only ever asserted to be more than one.
const READ_INTERVAL: Duration = Duration::from_millis(25);
const FEWEST_READS: usize = 2;

/// How far a reported epoch may sit outside the window the call that stored it was bracketed by:
/// the instants a response reports are truncated to the millisecond and the floats cross the
/// wire as decimal text, so one millisecond and the rounding either side of it is allowed for —
/// never a share of the period itself.
const EPOCH_ROUNDING: f64 = 0.002;

/// One row of the period table: the `expiresInMinutes` the call names, and the period that
/// stands for — the member's own value where it names one, and the period the member documents
/// for a call that names none.
struct Period {
    case: &'static str,
    requested: Option<i64>,
    minutes: i64,
}

/// The periods a call may name, from `UpdateTaskProtectionRequest$expiresInMinutes`: the
/// published minimum, a value inside the range, the published maximum, and the absent member,
/// whose 120 minutes that same member documents.
const PERIODS: [Period; 4] = [
    Period {
        case: "the published minimum of one minute",
        requested: Some(1),
        minutes: 1,
    },
    Period {
        case: "a period inside the range",
        requested: Some(10),
        minutes: 10,
    },
    Period {
        case: "the published maximum of 2,880 minutes",
        requested: Some(2_880),
        minutes: 2_880,
    },
    Period {
        case: "no period at all, which is protection for 120 minutes",
        requested: None,
        minutes: 120,
    },
];

/// How the tasks of a row are named: all of them by ONE call, or one call each.
#[derive(Clone, Copy)]
struct Shape {
    case: &'static str,
    batched: bool,
}

const SHAPES: [Shape; 2] = [
    Shape {
        case: "every task of the service named by one call",
        batched: true,
    },
    Shape {
        case: "one call per task",
        batched: false,
    },
];

/// The window each task holds, keyed by the task's ARN so two readings can be compared whatever
/// order the entries arrive in.
type Windows = BTreeMap<String, f64>;

/// The `protectedTasks` of one protection answer as [`Windows`], asserting the call reported no
/// failure and answered about exactly `expected` tasks, every one of them protected.
fn windows_of(body: &Value, expected: usize, case: &str) -> Windows {
    assert!(
        list(body, "failures", case).is_empty(),
        "case {case:?}: expected no failure for a task of a service, got {body}"
    );
    let reported = list(body, "protectedTasks", case);
    assert_eq!(
        reported.len(),
        expected,
        "case {case:?}: expected the answer to cover {expected} task(s), got {body}"
    );
    reported
        .iter()
        .map(|entry| {
            assert_eq!(
                entry["protectionEnabled"].as_bool(),
                Some(true),
                "case {case:?}: expected a protected task, got {entry}"
            );
            let task_arn = entry["taskArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a taskArn, got {entry}"))
                .to_string();
            let expiry = entry["expirationDate"].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}: expected an expirationDate on a protected task, got {entry}")
            });
            (task_arn, expiry)
        })
        .collect()
}

/// Turn protection on for `tasks` for the period `period` names, naming them as `shape` says.
///
/// Answers the epoch read BEFORE the first call, the window stored for every task, and the epoch
/// read AFTER the last one — the bracket every one of those calls was made inside, whatever else
/// the machine was doing.
async fn grant(
    router: &MultiServiceRouter,
    period: &Period,
    shape: Shape,
    tasks: &[String],
    case: &str,
) -> (f64, Windows, f64) {
    let request = |named: &[String]| {
        let mut request = json!({
            "cluster": CLUSTER,
            "tasks": named,
            "protectionEnabled": true,
        });
        if let Some(requested) = period.requested {
            request["expiresInMinutes"] = json!(requested);
        }
        request
    };
    let before = epoch_seconds();
    let stored = if shape.batched {
        let body = ok(router, "UpdateTaskProtection", request(tasks), case).await;
        let stored = windows_of(&body, tasks.len(), case);
        // ONE call is ONE instant: every task it named is protected from the same instant, so
        // the windows it answered are one window.
        let mut distinct: Vec<f64> = stored.values().copied().collect();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            1,
            "case {case:?}: expected one call to store one instant for every task it named, got \
             {stored:?}"
        );
        stored
    } else {
        let mut stored = Windows::new();
        for task in tasks {
            let named = [task.clone()];
            let body = ok(router, "UpdateTaskProtection", request(&named), case).await;
            stored.extend(windows_of(&body, 1, case));
        }
        stored
    };
    let after = epoch_seconds();
    assert_eq!(
        stored.len(),
        tasks.len(),
        "case {case:?}: expected a window for each of the {} tasks, got {stored:?}",
        tasks.len()
    );
    (before, stored, after)
}

/// Assert every window of `stored` is the instant of a call bracketed by `before`..=`after` plus
/// `minutes`, which holds however long the machine took over the calls.
fn assert_windows_of_call(case: &str, minutes: i64, before: f64, stored: &Windows, after: f64) {
    let period = (minutes * 60) as f64;
    for (task, expiry) in stored {
        assert!(
            *expiry >= before + period - EPOCH_ROUNDING
                && *expiry <= after + period + EPOCH_ROUNDING,
            "case {case:?}: expected {task}'s window to be {minutes} minute(s) past the instant \
             of its own call ({} to {}), got {expiry}",
            before + period,
            after + period
        );
    }
}

/// What `GetTaskProtection` answers about `tasks` when it NAMES them, and when it names none at
/// all — the two forms of the same report, which have to answer the same windows.
async fn reported(router: &MultiServiceRouter, tasks: &[String], case: &str) -> (Windows, Windows) {
    let named = ok(
        router,
        "GetTaskProtection",
        json!({ "cluster": CLUSTER, "tasks": tasks }),
        case,
    )
    .await;
    let cluster_wide = ok(
        router,
        "GetTaskProtection",
        json!({ "cluster": CLUSTER }),
        case,
    )
    .await;
    (
        windows_of(&named, tasks.len(), case),
        windows_of(&cluster_wide, tasks.len(), case),
    )
}

/// Read the protection over and over until the clock has moved [`MOVE_ON`] past `granted_at`,
/// asserting every read — by name and cluster-wide — keeps answering exactly `stored`, which no
/// read may move, and answering how many reads the hold took.
async fn hold_and_read(
    router: &MultiServiceRouter,
    tasks: &[String],
    stored: &Windows,
    granted_at: f64,
    case: &str,
) -> usize {
    let mut reads = 0;
    loop {
        let (named, cluster_wide) = reported(router, tasks, case).await;
        reads += 1;
        assert_eq!(
            &named, stored,
            "case {case:?}: expected read {reads} of the hold to report the stored windows, got \
             {named:?}"
        );
        assert_eq!(
            &cluster_wide, stored,
            "case {case:?}: expected read {reads} of the cluster's own report to answer the same \
             windows, got {cluster_wide:?}"
        );
        if epoch_seconds() >= granted_at + MOVE_ON && reads >= FEWEST_READS {
            return reads;
        }
        ::tokio::time::sleep(READ_INTERVAL).await;
    }
}

/// Register the one revision the service runs: Fargate-compatible, `awsvpc`, one essential
/// container on a long wait.
async fn register_definition(router: &MultiServiceRouter, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/nginx/nginx:latest",
                "essential": true,
                "command": ["sh", "-c", LONG_WAIT],
            }],
        }),
        case,
    )
    .await;
}

/// A router holding the cluster, the revision and a Fargate service of [`TASKS`] tasks, every
/// one of them `RUNNING` — the transitions a launch takes are the clock's, so the tasks are
/// looked for again rather than slept on.
async fn fixture(case: &str) -> (MultiServiceRouter, Vec<String>) {
    let router = service();
    create_cluster(&router, CLUSTER, case).await;
    register_definition(&router, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": TASKS,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let listed = poll_until(
        case,
        "the service to hold all of its tasks",
        || {
            ok(
                &router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
                case,
            )
        },
        |body| list(body, "taskArns", case).len() == TASKS,
    )
    .await;
    let mut tasks: Vec<String> = list(&listed, "taskArns", case)
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a task ARN, got {listed}"))
                .to_string()
        })
        .collect();
    tasks.sort();
    poll_until(
        case,
        "every task of the service to reach RUNNING",
        || {
            ok(
                &router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": tasks.clone() }),
                case,
            )
        },
        |body| {
            let described = list(body, "tasks", case);
            described.len() == TASKS
                && described
                    .iter()
                    .all(|task| task["lastStatus"] == json!("RUNNING"))
        },
    )
    .await;
    (router, tasks)
}

#[tokio::test]
async fn a_grant_stores_its_own_call_instant_for_every_task_it_names() {
    let (router, tasks) = fixture("setup").await;

    for shape in SHAPES {
        for period in &PERIODS {
            let case = &format!("{}, for {}", shape.case, period.case);

            // The period the calls named, measured off THOSE calls rather than off any instant a
            // row before this one left on the tasks.
            let (before, stored, after) = grant(&router, period, shape, &tasks, case).await;
            assert_windows_of_call(case, period.minutes, before, &stored, after);

            // The hold: the protection is read over and over, by name and cluster-wide, while
            // the clock moves on, and every read answers the instants the grant stored. A read
            // is a report, so none of them moves a window, refreshes it or lets it lapse.
            let reads = hold_and_read(&router, &tasks, &stored, after, case).await;
            assert!(
                reads >= FEWEST_READS,
                "case {case:?}: expected the hold to take at least {FEWEST_READS} reads, got \
                 {reads}"
            );

            // And the SAME period named again is reset from the LATER calls' own instants: each
            // window moves forward by the time that passed between the two grants, which the
            // brackets either grant was read inside bound from both sides.
            let (again_before, again, again_after) =
                grant(&router, period, shape, &tasks, case).await;
            assert_windows_of_call(case, period.minutes, again_before, &again, again_after);
            for (task, moved) in &again {
                let held = stored[task];
                let shift = moved - held;
                assert!(
                    shift >= again_before - after - EPOCH_ROUNDING
                        && shift <= again_after - before + EPOCH_ROUNDING,
                    "case {case:?}: expected {task}'s re-applied period to move its window \
                     forward by the time between the two grants ({} to {} seconds), got {shift}",
                    again_before - after,
                    again_after - before
                );
                assert!(
                    shift > 0.0,
                    "case {case:?}: expected {task}'s window to move forward from {held}, got \
                     {moved}"
                );
            }

            // The new windows are PERSISTED, not merely answered: both forms of the report read
            // them back.
            let (named, cluster_wide) = reported(&router, &tasks, case).await;
            assert_eq!(
                (&named, &cluster_wide),
                (&again, &again),
                "case {case:?}: expected the reports to answer the windows the last grant stored"
            );
        }
    }
}

/// A second suite rather than more rows above: what a grant does to the tasks it did NOT name,
/// which is nothing at all.
#[tokio::test]
async fn a_grant_leaves_the_window_of_every_task_it_does_not_name() {
    let case = "a grant naming one task of several";
    let (router, tasks) = fixture(case).await;

    // Every task of the service protected by one call, for a period inside the range.
    let (_, stored, after) = grant(&router, &PERIODS[1], SHAPES[0], &tasks, case).await;
    hold_and_read(&router, &tasks, &stored, after, case).await;

    // Then ONE of them protected again, for the shortest period the member publishes.
    let (named_task, rest) = tasks.split_first().expect("the service holds its tasks");
    let one = [named_task.clone()];
    let (before, moved, after) = grant(&router, &PERIODS[0], SHAPES[0], &one, case).await;
    assert_windows_of_call(case, PERIODS[0].minutes, before, &moved, after);

    // The report answers the re-granted task's new window and every other task's OLD one: a
    // grant writes the tasks it names and no others.
    let (reported_named, cluster_wide) = reported(&router, &tasks, case).await;
    assert_eq!(
        reported_named, cluster_wide,
        "case {case:?}: expected both forms of the report to answer alike"
    );
    assert_eq!(
        reported_named.get(named_task),
        moved.get(named_task),
        "case {case:?}: expected {named_task}'s window to be the one its own grant stored"
    );
    for task in rest {
        assert_eq!(
            reported_named.get(task),
            stored.get(task),
            "case {case:?}: expected {task}, which the grant did not name, to keep the window it \
             held"
        );
    }
}
