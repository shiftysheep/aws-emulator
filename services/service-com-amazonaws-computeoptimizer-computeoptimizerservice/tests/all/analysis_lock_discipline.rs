// SPDX-License-Identifier: CC0-1.0

//! The lock discipline every read of this service that spans another service's store follows.
//!
//! The RULE under test: a read that needs another service's store copies what it needs out of
//! THIS service's store under this service's lock alone and releases that lock before it locks
//! the other store, so no two stores are ever held at once. It is the rule this crate states for
//! its export (this service's store, then the object store) and for its enrollment reader (the
//! organization roster, then this service's store), and it is what keeps the two locks free of
//! an ordering hazard: nothing can hold one while it waits for the other.
//!
//! Two readings of the rule are asserted here, over the recommendation analyses of this service:
//!
//! * the sweeps themselves hold no lock of this service's store — each one is driven while this
//!   test holds that lock and must answer exactly what it answers with the lock free (a sweep
//!   that locked the store would not answer at all), and
//! * an operation that serves one of those analyses leaves this service's store lock free while
//!   it reads the inventory of the service that owns the resources, which this suite observes by
//!   holding that service's store and taking this service's lock from another caller while the
//!   read is parked — once for the Amazon EC2 instance read, and once for every store the one
//!   analysis that spans three of them reads.
//!
//! The copy a sweep is handed is not a second resolution of anything: the last suite asserts that
//! the preferences it resolves for a resource are, field for field, the ones the store itself
//! resolves.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    self as co_state, service_state, AnalysisInputs,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_engine, instance_arn, make_analysis_due, opt_in, put_preference,
    register_analysed_functions, ACCOUNT, REGION,
};

/// How long a condition is waited for, and how often it is looked at: generous, because what is
/// waited for is a CONDITION and not a span of the clock.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How many times the probe below takes and releases this service's store lock while a read of
/// another service's inventory is parked: enough acquisitions, spaced [`POLL_INTERVAL`] apart,
/// that a read which held the lock for its whole walk would block one of them.
const PROBE_ACQUISITIONS: usize = 20;

/// One analysis of this service, as the identities of the resources it answers for.
///
/// Each row is one inventory sweep: the selection a recommendation reader, an export of the same
/// recommendations and the summary that counts them all read their resources through.
struct Sweep {
    /// What the sweep analyses, for the assertion message.
    case: &'static str,
    /// The sweep, as the identity of every resource it answered for.
    rows: fn(&engine::InMemoryEngine, &AnalysisInputs, &str, f64) -> Vec<String>,
    /// Whether the fixture below seeds resources of this kind, so the comparison is over a
    /// non-empty answer rather than two empty ones.
    seeded: bool,
}

fn instance_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_instances(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(|instance| instance.instance_id.clone())
        .collect()
}

fn volume_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_volumes(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(|volume| volume.volume_id.clone())
        .collect()
}

fn license_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_licenses(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(|license| license.instance_arn(region))
        .collect()
}

fn function_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_functions(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(co_state::ObservedFunction::arn_resource)
        .collect()
}

fn database_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_databases(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(|resource| resource.arn_resource.clone())
        .collect()
}

fn ecs_service_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_ecs_service_resources(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(|resource| resource.arn_resource.clone())
        .collect()
}

fn idle_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_idle_resources(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(co_state::IdleResourceAnalysis::identity)
        .collect()
}

fn auto_scaling_group_rows(
    engine: &engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    co_state::analysed_auto_scaling_groups(engine, inputs, region, ACCOUNT, now)
        .iter()
        .map(co_state::AnalyzedAutoScalingGroup::arn_resource)
        .collect()
}

/// Every inventory sweep of this service, so a sweep added beside them is asserted by the same
/// rule rather than by nothing.
const SWEEPS: &[Sweep] = &[
    Sweep {
        case: "the Amazon EC2 instances the account runs",
        rows: instance_rows,
        seeded: true,
    },
    Sweep {
        case: "the Amazon EC2 Auto Scaling groups the account owns",
        rows: auto_scaling_group_rows,
        seeded: true,
    },
    Sweep {
        case: "the Amazon EBS volumes the account owns",
        rows: volume_rows,
        seeded: true,
    },
    Sweep {
        case: "the commercial software licenses the account runs",
        rows: license_rows,
        seeded: true,
    },
    Sweep {
        case: "the Lambda function versions the account holds",
        rows: function_rows,
        seeded: true,
    },
    Sweep {
        case: "the resources the analysis finds idle",
        rows: idle_rows,
        seeded: true,
    },
    Sweep {
        case: "the Amazon Aurora and RDS databases the account owns",
        rows: database_rows,
        seeded: false,
    },
    Sweep {
        case: "the Amazon ECS services the account runs",
        rows: ecs_service_rows,
        seeded: false,
    },
];

/// Every inventory sweep answers the same resources while THIS service's store lock is held by
/// another caller as it does with the lock free — so no sweep takes that lock.
#[tokio::test]
async fn no_inventory_sweep_locks_this_services_store() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    register_analysed_functions(&router, &engine).await;
    make_analysis_due(&engine);

    let store = service_state(&*engine).expect("this service's store");
    // What the analyses read out of this service's store, copied under its lock, which is
    // released at the end of this statement — the one read of it a sweep's caller makes.
    let inputs = AnalysisInputs::snapshot(&store.lock());
    let now = co_state::now_secs();

    for sweep in SWEEPS {
        let unlocked = (sweep.rows)(&engine, &inputs, REGION, now);
        if sweep.seeded {
            assert!(
                !unlocked.is_empty(),
                "case {}: the fixture must seed resources for this sweep, got {unlocked:?}",
                sweep.case
            );
        }
        // The same sweep with this service's store held by another caller: a sweep that locked
        // this store would never answer at all, and one that read it through anything but the
        // copy above could answer something else.
        let held = store.lock();
        let locked = (sweep.rows)(&engine, &inputs, REGION, now);
        drop(held);
        assert_eq!(
            locked, unlocked,
            "case {}: a sweep must answer the same resources whether or not this service's \
             store is locked, got {locked:?} with the lock held and {unlocked:?} without",
            sweep.case
        );
    }
}

/// A read that is inside another service's store leaves THIS service's store lock free: while
/// `GetEC2InstanceRecommendations` is parked on the Amazon EC2 inventory this test holds, another
/// caller takes this service's lock as often as it likes, and the read answers once the inventory
/// is released.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reader_holds_no_lock_of_this_service_while_it_reads_the_ec2_inventory() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);
    let router = Arc::new(router);

    // The instance the read reports, so the answer below is of a real analysis.
    let reported = recommended_instance_arns(&router).await;
    assert!(
        !reported.is_empty(),
        "the fixture must hold an analysed instance, got {reported:?}"
    );

    let inventory = ec2::state::service_state(&*engine).expect("the Amazon EC2 inventory");
    let store = service_state(&*engine).expect("this service's store");

    // The Amazon EC2 inventory, held by another caller until this test releases it: the read
    // below reaches it and waits there. Held on a thread of its own, which is what lets this
    // test observe that it IS held before the read starts.
    let (held_tx, held_rx) = ::std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = ::std::sync::mpsc::channel::<()>();
    let holder = tokio::task::spawn_blocking(move || {
        let _inventory = inventory.lock();
        held_tx.send(()).expect("the test must still be waiting");
        let _ = release_rx.recv();
    });
    let until = Instant::now() + DEADLINE;
    while held_rx.try_recv().is_err() {
        assert!(
            Instant::now() < until,
            "the Amazon EC2 inventory must be held before the read starts"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let reader = tokio::spawn({
        let router = Arc::clone(&router);
        async move { recommended_instance_arns(&router).await }
    });

    // Another caller taking and releasing this service's store lock while that read is in
    // flight. A read that held this service's lock across its inventory pass would block one of
    // these acquisitions until it answered, which it cannot do while the inventory is held, so
    // the probe would never finish.
    let probe = tokio::task::spawn_blocking({
        let store = store.clone();
        move || {
            for _ in 0..PROBE_ACQUISITIONS {
                let _enrollment = store.lock().enrollment.clone();
                ::std::thread::sleep(POLL_INTERVAL);
            }
        }
    });

    let until = Instant::now() + DEADLINE;
    while !probe.is_finished() {
        assert!(
            Instant::now() < until,
            "this service's store lock was not free while a read was inside the Amazon EC2 \
             inventory: the probe could not take it"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    probe.await.expect("the probe must not panic");
    assert!(
        !reader.is_finished(),
        "the read must still be inside the Amazon EC2 inventory this test holds"
    );

    // Released: the read finishes, and reports the analysis it was computing.
    release_tx
        .send(())
        .expect("the holder must still be waiting");
    holder.await.expect("the holder must not panic");
    let answered = reader.await.expect("the read must not panic");
    assert_eq!(
        answered, reported,
        "the read parked on the inventory must answer the same instances as one that was not, \
         got {answered:?}"
    );
}

/// The instance ARNs `GetEC2InstanceRecommendations` reports, in the order it reports them.
async fn recommended_instance_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "GetEC2InstanceRecommendations", json!({})).await;
    assert_eq!(status, 200, "the read must succeed, got {status}: {body}");
    body["instanceRecommendations"]
        .as_array()
        .expect("instanceRecommendations must be a list")
        .iter()
        .map(|recommendation| recommendation["instanceArn"].as_str().unwrap_or("").to_string())
        .collect()
}

/// The Auto Scaling group ARNs `GetAutoScalingGroupRecommendations` reports, in the order it
/// reports them — the read served by the one sweep that spans THREE other services' stores.
async fn recommended_group_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "GetAutoScalingGroupRecommendations", json!({})).await;
    assert_eq!(status, 200, "the read must succeed, got {status}: {body}");
    body["autoScalingGroupRecommendations"]
        .as_array()
        .expect("autoScalingGroupRecommendations must be a list")
        .iter()
        .map(|recommendation| {
            recommendation["autoScalingGroupArn"]
                .as_str()
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

/// One store of ANOTHER service the Auto Scaling group analysis reads, as a hold of it: the
/// function locks that store, reports that it holds it, and keeps holding it until the test
/// releases it.
struct ForeignStore {
    /// Which store is held, for the assertion message.
    case: &'static str,
    /// Lock the store, send on the first channel once it is held, and keep it held until the
    /// second answers.
    hold: fn(Arc<engine::InMemoryEngine>, Sender<()>, Receiver<()>),
}

fn hold_auto_scaling_inventory(
    engine: Arc<engine::InMemoryEngine>,
    held: Sender<()>,
    release: Receiver<()>,
) {
    let store = autoscaling::state::service_state(&*engine).expect("the Auto Scaling inventory");
    let _held = store.lock();
    held.send(()).expect("the test must still be waiting");
    let _ = release.recv();
}

fn hold_ec2_inventory(
    engine: Arc<engine::InMemoryEngine>,
    held: Sender<()>,
    release: Receiver<()>,
) {
    let store = ec2::state::service_state(&*engine).expect("the Amazon EC2 inventory");
    let _held = store.lock();
    held.send(()).expect("the test must still be waiting");
    let _ = release.recv();
}

fn hold_metric_store(
    engine: Arc<engine::InMemoryEngine>,
    held: Sender<()>,
    release: Receiver<()>,
) {
    let store = cloudwatch::state::service_state(&*engine).expect("the metric store");
    let _held = store.lock();
    held.send(()).expect("the test must still be waiting");
    let _ = release.recv();
}

/// Every store of another service the Auto Scaling group sweep reads, in the order it reads
/// them: the groups themselves, what Amazon EC2 holds about the instances they run, and what was
/// published for those instances. The rule holds while the read is inside ANY of them, so each
/// is a case here rather than only the first one a read reaches.
const FOREIGN_STORES: &[ForeignStore] = &[
    ForeignStore {
        case: "the Auto Scaling inventory the analysed groups themselves are read from",
        hold: hold_auto_scaling_inventory,
    },
    ForeignStore {
        case: "the Amazon EC2 inventory the instances those groups run are read from",
        hold: hold_ec2_inventory,
    },
    ForeignStore {
        case: "the metric store the utilization of those instances is read from",
        hold: hold_metric_store,
    },
];

/// The same rule for the read that spans THREE other services' stores: while
/// `GetAutoScalingGroupRecommendations` is parked on any one of the stores this test holds,
/// another caller takes this service's lock as often as it likes, and the read answers the same
/// groups once that store is released.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reader_holds_no_lock_of_this_service_while_it_reads_the_stores_a_group_sweep_spans() {
    for foreign in FOREIGN_STORES {
        let (router, engine) = emulator_with_engine();
        opt_in(&router).await;
        make_analysis_due(&engine);
        let router = Arc::new(router);

        // The groups the read reports, so the answer below is of a real analysis.
        let reported = recommended_group_arns(&router).await;
        assert!(
            !reported.is_empty(),
            "case {}: the fixture must hold an analysed Auto Scaling group, got {reported:?}",
            foreign.case
        );

        let store = service_state(&*engine).expect("this service's store");

        // That other service's store, held by another caller until this test releases it: the
        // read below reaches it and waits there. Held on a thread of its own, which is what
        // lets this test observe that it IS held before the read starts.
        let (held_tx, held_rx) = ::std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = ::std::sync::mpsc::channel::<()>();
        let holder = tokio::task::spawn_blocking({
            let hold = foreign.hold;
            let engine = Arc::clone(&engine);
            move || hold(engine, held_tx, release_rx)
        });
        let until = Instant::now() + DEADLINE;
        while held_rx.try_recv().is_err() {
            assert!(
                Instant::now() < until,
                "case {}: the store must be held before the read starts",
                foreign.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        let reader = tokio::spawn({
            let router = Arc::clone(&router);
            async move { recommended_group_arns(&router).await }
        });

        // Another caller taking and releasing this service's store lock while that read is in
        // flight. A read that held this service's lock across a foreign store's pass would
        // block one of these acquisitions until it answered, which it cannot do while that
        // store is held, so the probe would never finish.
        let probe = tokio::task::spawn_blocking({
            let store = store.clone();
            move || {
                for _ in 0..PROBE_ACQUISITIONS {
                    let _enrollment = store.lock().enrollment.clone();
                    ::std::thread::sleep(POLL_INTERVAL);
                }
            }
        });

        let until = Instant::now() + DEADLINE;
        while !probe.is_finished() {
            assert!(
                Instant::now() < until,
                "case {}: this service's store lock was not free while a read was inside that \
                 store: the probe could not take it",
                foreign.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        probe.await.expect("the probe must not panic");
        assert!(
            !reader.is_finished(),
            "case {}: the read must still be inside the store this test holds",
            foreign.case
        );

        // Released: the read finishes, and reports the analysis it was computing.
        release_tx
            .send(())
            .expect("the holder must still be waiting");
        holder.await.expect("the holder must not panic");
        let answered = reader.await.expect("the read must not panic");
        assert_eq!(
            answered, reported,
            "case {}: the read parked on that store must answer the same groups as one that \
             was not, got {answered:?}",
            foreign.case
        );
    }
}

/// The resources a preference is stored for below, with the resource type it is stored under:
/// one record scoped to a single resource, which only that resource inherits, beside the
/// resource types nothing is stored for.
const PREFERENCE_CASES: &[(&str, &str)] = &[
    ("i-0123456789abcdef0", co_state::RESOURCE_TYPE_EC2_INSTANCE),
    ("i-0abcdef0123456789", co_state::RESOURCE_TYPE_EC2_INSTANCE),
];

/// The copy a sweep resolves its preferences from answers exactly what the store answers — the
/// one resolution of this service, applied to the records copied out of it.
#[tokio::test]
async fn the_copy_resolves_preferences_exactly_as_the_store_does() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);

    // One resource-level record and one account-level record, stored the way a client stores
    // them, so the resolution below has a precedence to walk rather than only defaults.
    put_preference(
        &router,
        &json!({
            "resourceType": co_state::RESOURCE_TYPE_EC2_INSTANCE,
            "scope": {"name": "ResourceArn", "value": instance_arn(PREFERENCE_CASES[0].0)},
            "lookBackPeriod": "DAYS_93",
        }),
    )
    .await;
    put_preference(
        &router,
        &json!({
            "resourceType": co_state::RESOURCE_TYPE_EC2_INSTANCE,
            "savingsEstimationMode": "AfterDiscounts",
        }),
    )
    .await;

    let store = service_state(&*engine).expect("this service's store");
    let inputs = AnalysisInputs::snapshot(&store.lock());
    for (resource, resource_type) in PREFERENCE_CASES {
        let arn = instance_arn(resource);
        let copied = inputs.effective_preferences_for(&arn, resource_type, ACCOUNT);
        let stored = store
            .lock()
            .effective_preferences_for(&arn, resource_type, ACCOUNT);
        assert_eq!(
            format!("{copied:?}"),
            format!("{stored:?}"),
            "case {resource}: the copy must resolve the preferences in force exactly as the \
             store does, got {copied:?} against {stored:?}"
        );
        assert_eq!(
            copied.look_back_period,
            stored.look_back_period,
            "case {resource}: the look-back period in force must be the store's, got {} against \
             {}",
            copied.look_back_period,
            stored.look_back_period
        );
    }
}
