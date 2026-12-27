// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ModifyInstanceCpuOptions`, driven over the wire the service speaks
//! (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML).
//!
//! THE RULES under test:
//!
//! 1. THE CONFIGURATION IS COMMITTED AND READ BACK. "By default, all vCPUs for the instance type
//!    are active when you launch an instance. When you configure the number of active vCPUs for
//!    the instance …": what the call answers is what the store holds, so
//!    `DescribeInstances` reports the same `cpuOptions` afterwards — the cores, the threads per
//!    core and the nested-virtualization setting — and a member the request left out keeps the
//!    value the instance already had.
//! 2. "THE INSTANCE MUST BE IN A STOPPED STATE BEFORE YOU MAKE CHANGES", so a running instance is
//!    refused for the state it is in and nothing of its configuration moves.
//! 3. THE REQUEST'S OWN MEMBERS ARE READ FIRST: the instance the call is OF is resolved
//!    (malformed before not-found), the two counts are one topology — "the number of active
//!    vCPUs equals the number of threads per CPU core multiplied by the number of cores" — so
//!    one without the other is refused, and a count the instance type cannot be configured with
//!    is refused naming it; a request that configures nothing at all is told which parameters
//!    carry a configuration.
//! 4. A DRY RUN REPORTS THE OUTCOME AND WRITES NOTHING.
//!
//! The counts the rows ask for are read out of the instance type's own published topology
//! (`VCpuInfo$ValidCores`, `VCpuInfo$ValidThreadsPerCore`, through
//! `ec2::state::instance_type_record`) rather than written here, so no row can drift from the
//! catalog the service publishes.
//!
//! The ORDER this operation resolves the instance in relative to the rules the model declares is
//! `tests/all/resource_resolution_before_parameter_constraints.rs`.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::ops::types::NESTED_VIRTUALIZATION_SPECIFICATION_VALUES;

use super::ec2_query::{
    call, element, emulator, error_code, error_message, poll_until_instance_state,
};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The AMI id every launch names: which image an instance came from has no bearing on its CPU
/// options.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The instance type every launch here asks for: one the emulator publishes a topology for, so
/// the counts the rows ask for come off that published topology.
const INSTANCE_TYPE: &str = "m5.large";

/// The instance types the whole-range table configures, each one the emulator publishes a
/// topology for: the type the rest of the suite launches, a size several times its cores, and a
/// burstable type that publishes a single core — so the rows span ladders of different lengths
/// rather than one type's.
const CONFIGURABLE_TYPES: [&str; 3] = [INSTANCE_TYPE, "m5.4xlarge", "t3.micro"];

/// The status every refusal here carries: a fault of the request.
const REFUSAL: u16 = 400;

/// A `(name, value)` form field.
fn p(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

/// One row of the refusal table: what the row probes, the fields the request carries beside
/// `Action`, and the `<Code>` it earns.
type RefusalRow = (String, Vec<(String, String)>, &'static str);

/// One `ModifyInstanceCpuOptions` call carrying `params`.
async fn modify(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "ModifyInstanceCpuOptions", params).await
}

/// Launch one instance of [`INSTANCE_TYPE`] and answer its id.
async fn launch(router: &MultiServiceRouter) -> String {
    launch_of(router, INSTANCE_TYPE).await
}

/// Launch one instance of `instance_type` and answer its id.
async fn launch_of(router: &MultiServiceRouter, instance_type: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", IMAGE_ID),
            p("InstanceType", instance_type),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "RunInstances must succeed, got {status} with body {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("the launch must report the instance it minted: {body}"))
}

/// Launch one instance of [`INSTANCE_TYPE`] and drive it to `stopped`, the state this operation
/// acts from.
async fn stopped_instance(case: &str, router: &MultiServiceRouter) -> String {
    stopped_instance_of(case, router, INSTANCE_TYPE).await
}

/// Launch one instance of `instance_type` and drive it to `stopped`.
async fn stopped_instance_of(
    case: &str,
    router: &MultiServiceRouter,
    instance_type: &str,
) -> String {
    let instance_id = launch_of(router, instance_type).await;
    let (status, body) = call(
        router,
        REGION,
        "StopInstances",
        &[p("InstanceId.1", instance_id.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopInstances must succeed, got {status} with body {body}"
    );
    poll_until_instance_state(case, router, REGION, &instance_id, "stopped").await;
    instance_id
}

/// The `(cores, threads per core)` the instance type can be configured with, read off its own
/// published topology: the SMALLEST core count it offers beside the default, and the threads per
/// core it offers that is not the default, so each row asks for a topology the launch did not
/// already have.
fn configurable_topology() -> (i32, i32) {
    let record = ec2::state::instance_type_record(INSTANCE_TYPE)
        .unwrap_or_else(|| panic!("the emulator must publish a topology for {INSTANCE_TYPE}"));
    let cores = record
        .valid_cores()
        .into_iter()
        .find(|cores| *cores != record.default_cores)
        .unwrap_or(record.default_cores);
    let threads = record
        .valid_threads_per_core()
        .into_iter()
        .find(|threads| *threads != record.default_threads_per_core)
        .unwrap_or(record.default_threads_per_core);
    (cores, threads)
}

/// A count the instance type does NOT offer: one above every valid core count it publishes.
fn unpublished_core_count() -> i32 {
    let record = ec2::state::instance_type_record(INSTANCE_TYPE)
        .unwrap_or_else(|| panic!("the emulator must publish a topology for {INSTANCE_TYPE}"));
    record.valid_cores().into_iter().max().unwrap_or(1) + 1
}

/// The `cpuOptions` members `DescribeInstances` reports for `instance_id`, as
/// `(coreCount, threadsPerCore, nestedVirtualization)`.
async fn described_cpu_options(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must succeed, got {status} with body {body}"
    );
    (
        element(&body, "coreCount"),
        element(&body, "threadsPerCore"),
        element(&body, "nestedVirtualization"),
    )
}

/// RULE 1: the configuration a modification answers is the configuration the store holds, so a
/// later describe reports the very same CPU options — and a member the request left out keeps
/// the value it had.
#[tokio::test]
async fn a_modification_is_committed_and_reported_by_a_later_describe() {
    let case = "a stopped instance configured with a published topology";
    let (router, _engine) = emulator();
    let instance_id = stopped_instance(case, &router).await;
    let (cores, threads) = configurable_topology();

    let (status, body) = modify(
        &router,
        &[
            p("InstanceId", instance_id.as_str()),
            p("CoreCount", cores.to_string()),
            p("ThreadsPerCore", threads.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "instanceId").as_deref(),
        Some(instance_id.as_str()),
        "case {case:?}: the answer must name the instance it updated, got {body}"
    );
    assert_eq!(
        (
            element(&body, "coreCount"),
            element(&body, "threadsPerCore")
        ),
        (Some(cores.to_string()), Some(threads.to_string())),
        "case {case:?}: the answer must report the topology it was asked for, got {body}"
    );
    let reported = described_cpu_options(case, &router, &instance_id).await;
    assert_eq!(
        (reported.0.clone(), reported.1.clone()),
        (Some(cores.to_string()), Some(threads.to_string())),
        "case {case:?}: the describe must report what the modification committed, got {reported:?}"
    );

    // A second call that configures only the nested-virtualization setting leaves the counts
    // exactly where the first call put them.
    let case = "the same instance, configured for nested virtualization";
    let (status, body) = modify(
        &router,
        &[
            p("InstanceId", instance_id.as_str()),
            p("NestedVirtualization", "enabled"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "nestedVirtualization").as_deref(),
        Some("enabled"),
        "case {case:?}: the answer must report the setting it was asked for, got {body}"
    );
    let reported = described_cpu_options(case, &router, &instance_id).await;
    assert_eq!(
        reported,
        (
            Some(cores.to_string()),
            Some(threads.to_string()),
            Some("enabled".to_string())
        ),
        "case {case:?}: the counts must be untouched beside the new setting, got {reported:?}"
    );
}

/// RULE 2: "the instance must be in a Stopped state before you make changes", so a running
/// instance is refused for its state and keeps the configuration it had.
#[tokio::test]
async fn an_instance_that_is_not_stopped_is_refused_for_its_state() {
    let case = "a running instance";
    let (router, _engine) = emulator();
    let instance_id = launch(&router).await;
    poll_until_instance_state(case, &router, REGION, &instance_id, "running").await;
    let (cores, threads) = configurable_topology();
    let before = described_cpu_options(case, &router, &instance_id).await;

    let (status, body) = modify(
        &router,
        &[
            p("InstanceId", instance_id.as_str()),
            p("CoreCount", cores.to_string()),
            p("ThreadsPerCore", threads.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, REFUSAL,
        "case {case:?}: expected HTTP {REFUSAL}, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "InvalidState",
        "case {case:?}: expected InvalidState, got {code:?} in {body}"
    );
    let message = error_message(&body);
    let expected = format!("The instance '{instance_id}' is not in an allowed state: stopped");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let after = described_cpu_options(case, &router, &instance_id).await;
    assert_eq!(
        after, before,
        "case {case:?}: a refused modification must leave the instance exactly as it was, got \
         {after:?}"
    );
}

/// RULE 3: the request's own members are read before anything is configured — the instance it
/// names, the pair of counts, and whether it configures anything at all.
#[tokio::test]
async fn the_requests_own_members_are_read_before_anything_is_configured() {
    let case = "a stopped instance";
    let (router, _engine) = emulator();
    let instance_id = stopped_instance(case, &router).await;
    let (cores, threads) = configurable_topology();
    let unpublished = unpublished_core_count();

    // (case, the fields beside `Action`, the code expected)
    let rows: Vec<RefusalRow> = vec![
        (
            "a value that is no instance id at all".to_string(),
            vec![
                p("InstanceId", "not-an-id"),
                p("CoreCount", cores.to_string()),
                p("ThreadsPerCore", threads.to_string()),
            ],
            "InvalidInstanceID.Malformed",
        ),
        (
            "an instance id of the issued form naming nothing".to_string(),
            vec![
                p("InstanceId", "i-0fedcba987654321f"),
                p("CoreCount", cores.to_string()),
                p("ThreadsPerCore", threads.to_string()),
            ],
            "InvalidInstanceID.NotFound",
        ),
        (
            "a core count with no threads per core beside it".to_string(),
            vec![
                p("InstanceId", instance_id.as_str()),
                p("CoreCount", cores.to_string()),
            ],
            "InvalidParameterValue",
        ),
        (
            "threads per core with no core count beside them".to_string(),
            vec![
                p("InstanceId", instance_id.as_str()),
                p("ThreadsPerCore", threads.to_string()),
            ],
            "InvalidParameterValue",
        ),
        (
            format!("a core count of {unpublished}, which the type does not offer"),
            vec![
                p("InstanceId", instance_id.as_str()),
                p("CoreCount", unpublished.to_string()),
                p("ThreadsPerCore", threads.to_string()),
            ],
            "InvalidParameterValue",
        ),
        (
            "a request that configures nothing at all".to_string(),
            vec![p("InstanceId", instance_id.as_str())],
            "MissingParameter",
        ),
    ];

    for (row, params, code) in rows {
        let (status, body) = modify(&router, &params).await;
        assert_eq!(
            status, REFUSAL,
            "case {row:?}: expected HTTP {REFUSAL}, got {status} with body {body}"
        );
        let answered = error_code(&body);
        assert_eq!(
            answered, code,
            "case {row:?}: expected the code {code:?}, got {answered:?} in {body}"
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {row:?}: the refusal must say what was wrong, got {body}"
        );
    }

    // And the request those rows got wrong is served, so each refusal was about the member the
    // row got wrong rather than about asking at all.
    let (status, body) = modify(
        &router,
        &[
            p("InstanceId", instance_id.as_str()),
            p("CoreCount", cores.to_string()),
            p("ThreadsPerCore", threads.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the complete request must be served, got {status} with body {body}"
    );
}

/// RULE 4: a dry run reports that the request would have succeeded and configures nothing.
#[tokio::test]
async fn a_dry_run_reports_the_outcome_and_writes_nothing() {
    let case = "a dry run of a modification that would have succeeded";
    let (router, _engine) = emulator();
    let instance_id = stopped_instance(case, &router).await;
    let (cores, threads) = configurable_topology();
    let before = described_cpu_options(case, &router, &instance_id).await;

    let (status, body) = modify(
        &router,
        &[
            p("InstanceId", instance_id.as_str()),
            p("CoreCount", cores.to_string()),
            p("ThreadsPerCore", threads.to_string()),
            p("DryRun", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {code:?} in {body}"
    );
    let after = described_cpu_options(case, &router, &instance_id).await;
    assert_eq!(
        after, before,
        "case {case:?}: a dry run must leave the instance exactly as it was, got {after:?}"
    );
}

/// RULE 1 over the WHOLE RANGE it generalises over, rather than over one topology: for each of
/// several instance types, every core count and every threads-per-core count the type publishes
/// (`VCpuInfo$ValidCores` × `VCpuInfo$ValidThreadsPerCore`, read through
/// `ec2::state::instance_type_record`) is accepted, committed and reported by a later describe,
/// each row carrying a word of the nested-virtualization catalog the model declares
/// (`ec2::ops::types::NESTED_VIRTUALIZATION_SPECIFICATION_VALUES`, every member of it used) — and
/// one count past the top of the published ladder is refused, so the ladder has a top.
#[tokio::test]
async fn every_published_topology_and_catalog_word_is_committed() {
    let (router, _engine) = emulator();
    let catalog = NESTED_VIRTUALIZATION_SPECIFICATION_VALUES;
    assert!(
        catalog.len() >= 2,
        "the nested-virtualization catalog must publish both settings, got {catalog:?}"
    );
    let mut words_used: Vec<&str> = Vec::new();

    for instance_type in CONFIGURABLE_TYPES {
        let record = ec2::state::instance_type_record(instance_type).unwrap_or_else(|| {
            panic!("the emulator must publish a topology for {instance_type}")
        });
        let valid_cores = record.valid_cores();
        let valid_threads = record.valid_threads_per_core();
        assert!(
            !valid_cores.is_empty() && !valid_threads.is_empty(),
            "case {instance_type:?}: the type must publish a topology, got {valid_cores:?} cores \
             and {valid_threads:?} threads per core"
        );
        let instance_id = stopped_instance_of(instance_type, &router, instance_type).await;

        let mut row = 0usize;
        for cores in &valid_cores {
            for threads in &valid_threads {
                let word = catalog[row % catalog.len()];
                row += 1;
                if !words_used.contains(&word) {
                    words_used.push(word);
                }
                let case = format!(
                    "{instance_type} configured with {cores} core(s), {threads} thread(s) per \
                     core and nested virtualization {word:?}"
                );
                let (status, body) = modify(
                    &router,
                    &[
                        p("InstanceId", instance_id.as_str()),
                        p("CoreCount", cores.to_string()),
                        p("ThreadsPerCore", threads.to_string()),
                        p("NestedVirtualization", word),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with body {body}"
                );
                let answered = (
                    element(&body, "coreCount"),
                    element(&body, "threadsPerCore"),
                    element(&body, "nestedVirtualization"),
                );
                let expected = (
                    Some(cores.to_string()),
                    Some(threads.to_string()),
                    Some(word.to_string()),
                );
                assert_eq!(
                    answered, expected,
                    "case {case:?}: expected the answer {expected:?}, got {answered:?} in {body}"
                );
                let reported = described_cpu_options(&case, &router, &instance_id).await;
                assert_eq!(
                    reported, expected,
                    "case {case:?}: the describe must report what was committed, expected \
                     {expected:?}, got {reported:?}"
                );
            }
        }

        // One core count past the top of the published ladder is outside what the type can be
        // configured with, so it is refused and the instance keeps the topology the last row
        // committed.
        let past_the_top = valid_cores.iter().copied().max().unwrap_or(1) + 1;
        let case = format!("{instance_type} asked for {past_the_top} cores, past its ladder");
        let before = described_cpu_options(&case, &router, &instance_id).await;
        let (status, body) = modify(
            &router,
            &[
                p("InstanceId", instance_id.as_str()),
                p("CoreCount", past_the_top.to_string()),
                p("ThreadsPerCore", valid_threads[0].to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, REFUSAL,
            "case {case:?}: expected HTTP {REFUSAL}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got {code:?} in {body}"
        );
        let after = described_cpu_options(&case, &router, &instance_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused modification must leave the instance as it was, got \
             {after:?}"
        );
    }

    let mut used = words_used.clone();
    used.sort_unstable();
    let mut published = catalog.to_vec();
    published.sort_unstable();
    assert_eq!(
        used, published,
        "the rows must span the whole catalog, expected {published:?}, got {used:?}"
    );
}
