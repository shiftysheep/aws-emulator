// SPDX-License-Identifier: CC0-1.0

//! The pass-per-lock discipline of every inventory sweep that spans TWO other services' stores.
//!
//! The RULE under test: a sweep that reads another service's inventory and the metric store holds
//! exactly ONE of them at a time — it snapshots the per-resource inputs under the inventory's lock,
//! releases that lock, and only then locks the metric store — so no two stores are ever held at
//! once and nothing can hold one while it waits for the other. It is the rule this crate states for
//! every read that spans another service's store, asserted here over the two FOREIGN stores a
//! sweep spans rather than over this service's own.
//!
//! How it is observed, per sweep: another thread holds the metric store, which is the store the
//! sweep's last pass needs, so the sweep reaches it and waits there; while it waits, a probe takes
//! and releases the INVENTORY store's lock again and again. A sweep that held the inventory across
//! its metric pass would block every one of those acquisitions until it answered — which it cannot
//! do while the metric store is held — so the probe would never finish. The sweep then answers
//! exactly the resources it answers with nothing held, the rows being a pure function of the two
//! snapshots.
//!
//! Only the resources each sweep's answer is built from are seeded; the lock order is a fact of the
//! sweep itself, which takes both locks whatever the inventory holds.

use super::*;

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ::service_com_amazonaws_ec2_amazonec2 as ec2;
use ::service_com_amazonaws_rds_amazonrdsv19 as rds;

/// How long a condition is waited for, and how often it is looked at: generous, because what is
/// waited for is a CONDITION and not a span of the clock.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How many times the probe takes and releases the inventory store's lock while a sweep waits for
/// the metric store: enough acquisitions, spaced [`POLL_INTERVAL`] apart, that a sweep which held
/// the inventory for its whole walk would block one of them.
const PROBE_ACQUISITIONS: usize = 20;

/// The endpoint the sweeps below are driven at, and an Availability Zone of its Region.
const REGION: &str = "us-east-1";
/// See [`REGION`].
const ZONE: &str = "us-east-1a";

/// Takes the inventory store's lock once and releases it — the probe's one acquisition, written
/// per store so one table can span the stores the sweeps of this service read.
type TakeInventory = Box<dyn Fn() + Send>;

/// One inventory sweep of this service that spans another service's inventory AND the metric
/// store.
struct Sweep {
    /// What the sweep analyses, for the assertion message.
    case: &'static str,
    /// The inventory store it reads WHICH resources it analyses out of, as one acquisition of that
    /// store's lock.
    inventory: fn(&::engine::InMemoryEngine) -> TakeInventory,
    /// The sweep, as the identity of every resource it answered for.
    rows: fn(&::engine::InMemoryEngine, &AnalysisInputs, &str, f64) -> Vec<String>,
    /// The identities the fixture seeds for this sweep, every one of which its answer must hold:
    /// so a row whose fixture seeds nothing of its kind fails here rather than comparing two thin
    /// answers.
    answers: &'static [&'static str],
}

/// One acquisition of the Amazon EC2 store's lock: the inventory the Amazon EBS volume sweep reads.
fn take_ec2_inventory(engine: &::engine::InMemoryEngine) -> TakeInventory {
    let inventory = ec2::state::service_state(engine).expect("the Amazon EC2 inventory");
    Box::new(move || {
        let _held = inventory.lock();
    })
}

/// One acquisition of the Amazon RDS store's lock: the inventory the database sweep reads.
fn take_rds_inventory(engine: &::engine::InMemoryEngine) -> TakeInventory {
    let inventory = rds::state::service_state(engine).expect("the Amazon RDS inventory");
    Box::new(move || {
        let _held = inventory.lock();
    })
}

/// The Amazon EBS volume sweep, as the volume ids it answered for.
fn volume_rows(
    engine: &::engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    analysed_volumes(engine, inputs, region, ::engine::emulator_account_id(), now)
        .iter()
        .map(|volume| volume.volume_id.clone())
        .collect()
}

/// The Amazon Aurora and RDS database sweep, as the identities it answered for.
fn database_rows(
    engine: &::engine::InMemoryEngine,
    inputs: &AnalysisInputs,
    region: &str,
    now: f64,
) -> Vec<String> {
    analysed_databases(engine, inputs, region, ::engine::emulator_account_id(), now)
        .iter()
        .map(|resource| resource.arn_resource.clone())
        .collect()
}

/// Every sweep of this service that reads another service's inventory and then the metric store,
/// so a sweep added beside them is asserted by the same rule rather than by nothing.
const SWEEPS: &[Sweep] = &[
    Sweep {
        case: "the Amazon EBS volumes the account owns",
        inventory: take_ec2_inventory,
        rows: volume_rows,
        answers: &[ANALYSED_VOLUMES[0].0, ANALYSED_VOLUMES[1].0],
    },
    Sweep {
        case: "the Amazon Aurora and RDS databases the account owns",
        inventory: take_rds_inventory,
        rows: database_rows,
        // The database the Amazon RDS inventory holds, which the sweep analyses through the
        // snapshot pass, beside the one the findings catalog already holds a row for.
        answers: &["db:lock-order-ledger", RECORDED_DATABASE],
    },
];

/// Each pass of each sweep holds ONE store's lock: the inventory's lock is free while the sweep
/// waits for the metric store, and the sweep answers the same resources once it is released.
#[test]
fn every_sweep_releases_the_inventory_before_it_locks_the_metric_store() {
    let engine = analysed_emulator();
    for sweep in SWEEPS {
        assert_each_pass_takes_one_lock(&engine, sweep);
    }
}

/// An engine holding what the sweeps above answer from: an account whose analysis is due, two
/// Amazon EBS volumes of this Region with `AWS/EBS` utilization published for them, one DB
/// instance of this Region with `AWS/RDS` utilization published for it, and one recorded analysis
/// of a database in the findings catalog.
fn analysed_emulator() -> Arc<::engine::InMemoryEngine> {
    let engine = Arc::new(::engine::InMemoryEngine::new());
    let store = service_state(&*engine).expect("this service's store");
    {
        let mut store = store.lock();
        // An account opted in far enough back that the analysis its enrollment started is already
        // due — the gate every reader of this service applies — without waiting for that span.
        store.enrollment.record_status(
            STATUS_ACTIVE,
            now_secs() - ANALYSIS_DELAY.as_secs_f64() - 1.0,
        );
        // One recorded analysis of a database, the way this service's own analysis of an observed
        // workload records one: the database sweep answers it beside whatever the live Amazon RDS
        // inventory holds.
        store.analysed_resources.push(AnalysedResource {
            account_id: ::engine::emulator_account_id().to_string(),
            resource_type: SOURCE_TYPE_RDS_DB_INSTANCE.to_string(),
            arn_service: RDS_ARN_NAMESPACE.to_string(),
            arn_resource: RECORDED_DATABASE.to_string(),
            finding: FINDING_OVERPROVISIONED.to_string(),
            finding_reason_codes: Vec::new(),
            current_performance_risk: PERFORMANCE_RISK_LOW.to_string(),
            current_monthly_cost: 200.0,
            recommended_monthly_cost: 150.0,
            inferred_workload_types: Vec::new(),
            rds_database: Some(RdsDatabaseDetail {
                engine: Some("postgres".to_string()),
                current_db_instance_class: Some("db.r6g.2xlarge".to_string()),
                recommended_db_instance_class: Some("db.r6g.xlarge".to_string()),
                ..RdsDatabaseDetail::default()
            }),
        });
    }
    // The volumes the account owns, in the store that owns them, and the utilization published for
    // each: a volume nothing was published for carries no finding at all, so each one is seeded
    // with one interval of one series the analysis reads.
    let published_at = now_secs() - 3_600.0;
    for (volume_id, volume_type, size, read_ops) in ANALYSED_VOLUMES {
        register_volume(&engine, volume_id, volume_type, size);
        publish_volume_series(&engine, volume_id, "VolumeReadOps", read_ops, published_at);
    }
    // The DB instance the account owns, created through Amazon RDS's own wire — the service that
    // OWNS a database — and the CPU utilization published for it, which is the series the database
    // analysis sizes a DB instance class against and so the one it cannot do without. The series
    // is the one Amazon RDS publishes (`ANALYSED_SERIES`'s left column), not the name this API
    // reports it under.
    register_db_instance(&engine, ANALYSED_DB_INSTANCE, "db.m5.large");
    publish_series(
        &engine,
        RDS_METRIC_NAMESPACE,
        published_cpu_series(),
        RDS_DB_INSTANCE_DIMENSION,
        ANALYSED_DB_INSTANCE,
        72.0,
        published_at,
    );
    engine
}

/// The DB instance the fixture above creates, in the Region the sweeps are driven at.
const ANALYSED_DB_INSTANCE: &str = "lock-order-ledger";

/// The `AWS/RDS` series Amazon RDS publishes a DB instance's processor utilization as: the
/// PUBLISHED name of the row [`ANALYSED_SERIES`] reports as this API's own CPU metric, read from
/// that table rather than restated beside it, so the fixture publishes the series the analysis
/// reads however that table is spelled.
fn published_cpu_series() -> &'static str {
    ANALYSED_SERIES
        .iter()
        .find(|(_, reported)| *reported == RDS_METRIC_CPU)
        .map(|(published, _)| *published)
        .expect("the database analysis reads a processor-utilization series")
}

/// The region-free identity of the database the findings catalog is seeded with a recorded
/// analysis of — the row a sweep answers beside the live inventory's own.
const RECORDED_DATABASE: &str = "db:ledger-primary";

/// The volumes the fixture stores in the Amazon EC2 inventory, as `(volume id, type, size in GiB,
/// the read operations published for it)`: two types and two sizes, so the rows the sweep carries
/// through its two passes differ in what the inventory holds for them.
const ANALYSED_VOLUMES: [(&str, &str, i32, f64); 2] = [
    ("vol-00000000000000001", "gp3", 100, 4_800.0),
    ("vol-00000000000000002", "gp2", 500, 1_200.0),
];

/// Create one DB instance of [`REGION`] over Amazon RDS's own `awsQuery` wire and wait until that
/// service reports it `available` — the status its own clock settles, and the state the analysis
/// has a workload for.
///
/// Through the owning service's front door rather than into its store, so what the sweep reads is a
/// record that service itself minted. Polled for the CONDITION, never for a span of the clock.
fn register_db_instance(engine: &Arc<::engine::InMemoryEngine>, identifier: &str, class: &str) {
    let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
    // Signatures are not what this module is about; the request still carries a SigV4 credential
    // scope, which is what routes it to its service and names its Region.
    router.set_request_authentication(false);
    router.register_service(rds::EmulatedService::new(Arc::clone(engine)));
    let runtime = ::tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime");
    let (status, body) = runtime.block_on(call_rds(
        &router,
        &format!(
            "Action=CreateDBInstance&Version=2014-10-31&DBInstanceIdentifier={identifier}\
             &Engine=postgres&DBInstanceClass={class}&AllocatedStorage=100"
        ),
    ));
    assert_eq!(
        status, 200,
        "creating {identifier}: expected 200, got {status}: {body}"
    );
    let describe = format!(
        "Action=DescribeDBInstances&Version=2014-10-31&DBInstanceIdentifier={identifier}"
    );
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, body) = runtime.block_on(call_rds(&router, &describe));
        assert_eq!(
            status, 200,
            "describing {identifier}: expected 200, got {status}: {body}"
        );
        if body.contains(&format!(
            "<DBInstanceStatus>{}</DBInstanceStatus>",
            rds::state::DB_INSTANCE_STATUS_AVAILABLE
        )) {
            return;
        }
        assert!(
            Instant::now() < until,
            "{identifier} must reach the available status, last read {body}"
        );
        ::std::thread::sleep(POLL_INTERVAL);
    }
}

/// One Amazon RDS call as an SDK sends one: an `awsQuery` `POST /` whose body carries the
/// `Action`, the API `Version` and the request's parameters, signed for [`REGION`].
async fn call_rds(
    router: &::smithy_server_runtime::MultiServiceRouter,
    body: &str,
) -> (u16, String) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://rds.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/rds/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// Store one Amazon EBS volume of this Region in the Amazon EC2 inventory — the service that OWNS
/// a volume, and the store this analysis reads its configuration out of.
fn register_volume(
    engine: &::engine::InMemoryEngine,
    volume_id: &str,
    volume_type: &str,
    size: i32,
) {
    let inventory = ec2::state::service_state(engine).expect("the Amazon EC2 inventory");
    let view = ec2::state::VolumeView {
        volume_id: Some(volume_id.to_string()),
        owner_id: Some(::engine::emulator_account_id().to_string()),
        availability_zone: Some(ZONE.to_string()),
        volume_type: Some(volume_type.to_string()),
        size: Some(size),
        ..Default::default()
    };
    inventory.lock().volumes.insert(
        volume_id.to_string(),
        ec2::state::VolumeRecord::created(view, Instant::now()),
    );
}

/// Publish one interval of one `AWS/EBS` series of one volume, the way Amazon EBS publishes the
/// utilization of a volume attached to a running instance.
fn publish_volume_series(
    engine: &::engine::InMemoryEngine,
    volume_id: &str,
    metric_name: &str,
    value: f64,
    at_secs: f64,
) {
    publish_series(
        engine,
        EBS_METRIC_NAMESPACE,
        metric_name,
        EBS_VOLUME_DIMENSION,
        volume_id,
        value,
        at_secs,
    );
}

/// Publish one interval of one series into the metric store, under the namespace and the one
/// dimension the owning service publishes a resource's utilization under.
fn publish_series(
    engine: &::engine::InMemoryEngine,
    namespace: &str,
    metric_name: &str,
    dimension: &str,
    resource: &str,
    value: f64,
    at_secs: f64,
) {
    let observations = cloudwatch::state::service_state(engine).expect("the metric store");
    let key = cloudwatch::state::MetricKey {
        namespace: namespace.to_string(),
        metric_name: metric_name.to_string(),
        dimensions: [(dimension.to_string(), resource.to_string())]
            .into_iter()
            .collect(),
    };
    let datum = cloudwatch::state::StoredDatum {
        timestamp_secs: at_secs,
        sample_count: 1.0,
        sum: value,
        minimum: value,
        maximum: value,
        unit: None,
        // The span a regular-resolution datapoint stands for.
        storage_resolution: 60,
    };
    observations
        .lock()
        .append_datapoints(key, vec![datum])
        .expect("the metric store has room for the seeded series");
}

/// Drive one sweep with the metric store held by another thread, and assert that the inventory
/// store's lock is free the whole time the sweep waits there — and that the sweep answers the same
/// resources once it is released.
fn assert_each_pass_takes_one_lock(engine: &Arc<::engine::InMemoryEngine>, sweep: &Sweep) {
    let case = sweep.case;
    let store = service_state(&**engine).expect("this service's store");
    // What an analysis reads out of this service's store, copied under its lock, which is released
    // at the end of this statement — the one read of it a sweep's caller makes.
    let inputs = AnalysisInputs::snapshot(&store.lock());
    let now = now_secs();
    let free = (sweep.rows)(engine, &inputs, REGION, now);
    for identity in sweep.answers {
        assert!(
            free.iter().any(|answered| answered == identity),
            "case {case}: the fixture must seed {identity:?} for this sweep, got {free:?}"
        );
    }

    // The metric store, held by another thread until this test releases it: the sweep's metric
    // pass reaches it and waits there. Held on a thread of its own, which is what lets this test
    // observe that it IS held before the sweep starts.
    let observations = cloudwatch::state::service_state(&**engine).expect("the metric store");
    let (held_tx, held_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let holder = thread::spawn(move || {
        let _observations = observations.lock();
        held_tx.send(()).expect("the test must still be waiting");
        let _ = release_rx.recv();
    });
    held_rx
        .recv_timeout(DEADLINE)
        .unwrap_or_else(|error| panic!("case {case}: the metric store must be held before the sweep starts, got {error:?}"));

    let sweeping = thread::spawn({
        let engine = Arc::clone(engine);
        let inputs = inputs.clone();
        let rows = sweep.rows;
        move || rows(&engine, &inputs, REGION, now)
    });

    // Another thread taking and releasing the INVENTORY store's lock while that sweep is in
    // flight. A sweep that held the inventory across its metric pass would block one of these
    // acquisitions until it answered, which it cannot do while the metric store is held, so the
    // probe would never report that it finished.
    let take_inventory = (sweep.inventory)(engine);
    let (probed_tx, probed_rx) = mpsc::channel::<()>();
    let probe = thread::spawn(move || {
        for _ in 0..PROBE_ACQUISITIONS {
            take_inventory();
            thread::sleep(POLL_INTERVAL);
        }
        let _ = probed_tx.send(());
    });
    probed_rx.recv_timeout(DEADLINE).unwrap_or_else(|error| {
        panic!(
            "case {case}: the inventory store's lock was not free while the sweep waited for the \
             metric store: the probe could not take it, got {error:?}"
        )
    });
    probe.join().expect("the probe must not panic");
    assert!(
        !sweeping.is_finished(),
        "case {case}: the sweep must still be waiting for the metric store this test holds"
    );

    // Released: the sweep finishes, and answers the resources it analysed.
    release_tx
        .send(())
        .expect("the holder must still be waiting");
    holder.join().expect("the holder must not panic");
    let answered = sweeping.join().expect("the sweep must not panic");
    assert_eq!(
        answered, free,
        "case {case}: a sweep parked on the metric store must answer the same resources as one \
         that was not, got {answered:?} against {free:?}"
    );
}
