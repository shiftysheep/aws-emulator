// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the WRITES to a CloudWatchOmni experiment: `UpdateExperiment`, and
//! the reading of an experiment's runs that `GetExperiment` and `ListExperiments` answer.
//!
//! Every call goes through a real operation handler holding the SAME shared engine the router
//! hands every service, so a write is observable by the reader that runs next; the row that
//! asserts the operation is dispatched at all is driven over the rpcv2Cbor wire, so what a
//! real client reads is what is asserted.
//!
//! The suite asserts the RULES rather than one recorded exchange:
//!
//! * an update applies every member the request carries to the stored experiment, leaves
//!   every member it omits exactly as it was, refreshes `updatedAt` when a member moves, and
//!   answers the experiment's own read projection — so the configuration a caller writes is
//!   the one every later read reports, and the identity members (`experimentId`,
//!   `experimentArn`, `target`, `experimentType`, `createdAt`) come through untouched;
//! * an empty `description` or `baselineRunId` CLEARS that member, as each member documents,
//!   and a request that sets none of the updatable members is refused;
//! * `experimentConfig.dataset.resultsLogGroup` is judged by the same namespace rule on an
//!   update as on a create, and a refused update leaves the stored configuration alone;
//! * `baselineRunId` has to name a COMPLETED target run of THIS experiment — a run in flight,
//!   a live control run, and an id the experiment holds nothing under are each refused with
//!   the run the request named;
//! * a change to `experimentConfig` while one of the experiment's runs is RUNNING or STOPPING
//!   is a conflict and changes nothing, while a change to the name, the description or the
//!   baseline is always allowed;
//! * `runCount`, `targetRunCount` and `latestRun` are READ off the runs the experiment holds,
//!   so they are the same whether a caller reads the experiment, lists experiments or writes
//!   to it.
//!
//! The runs those last rules read are seeded into the store the way the ExperimentRun
//! operations write them, so the projection is asserted over real run records.
//!
//! Each assertion names its case and the actual value, so a failure identifies the row of the
//! table that broke.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::CborCodec;
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_experiment::{CreateExperiment, CreateExperimentError};
use omni::ops::delete_experiment::{DeleteExperiment, DeleteExperimentError};
use omni::ops::get_experiment::{GetExperiment, GetExperimentError};
use omni::ops::list_experiments::{ListExperiments, ListExperimentsError};
use omni::ops::update_experiment::{UpdateExperiment, UpdateExperimentError};
use omni::ops::types::{
    AgentCoreRuntimeDefinition, CreateExperimentInput, CreateExperimentOutput,
    DatasetExperimentConfig, DeleteExperimentInput, DeleteExperimentOutput, ExperimentConfig,
    ExperimentDetails, ExperimentRunSummary, ExperimentTarget, GetExperimentInput,
    GetExperimentOutput, ListExperimentsInput, ListExperimentsOutput, TargetDefinition,
    UpdateExperimentInput, UpdateExperimentOutput, UPDATE_EXPERIMENT_INPUT_SCHEMA,
};
use omni::state::{
    ReportedRun, StoredExperimentRun, RESULTS_LOG_GROUP_PREFIX, RUN_ROLE_CONTROL, RUN_ROLE_TARGET,
    RUN_STATUS_COMPLETED, RUN_STATUS_DID_NOT_FINISH, RUN_STATUS_RUNNING, RUN_STATUS_STOPPING,
};

use super::validation_message_wording::error_envelope;

/// The region the suite signs for.
const REGION: &str = "us-west-2";

/// The account every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// An execution role ARN satisfying `ExecutionRoleArn`'s modelled
/// `^arn:aws[a-z-]*:iam::[0-9]{12}:role/.+$`.
const EXECUTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmniExperimentRunner";

/// A well-formed `experimentId` the account holds nothing under: `exp-` and 26 characters of
/// `[0-9A-Z]`, so it passes the boundary and reaches the handler's lookup.
const UNHELD_EXPERIMENT_ID: &str = "exp-00000000000000000000000000";

/// The WHOLE sentence a refusal of a results log group outside the service's own namespace
/// states, spelled here rather than read from the crate so the wording itself is pinned.
const RESULTS_LOG_GROUP_REFUSAL: &str = "RESULTS_LOG_GROUP_INVALID: \
     experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, \
     where the execution role writes and creates results log groups";

/// The WHOLE sentence a refusal of a configuration change made while one of the experiment's
/// runs is in flight states, spelled here rather than read from the crate: recorded behavior
/// is wholly FIXED text carrying nothing of the request.
const ACTIVE_RUNS_REFUSAL: &str = "EXPERIMENT_HAS_ACTIVE_RUNS: the experiment has a run that \
     is RUNNING or STOPPING. Stop its runs first";

/// The WHOLE sentence a request that asks for no change at all is refused with.
const NOTHING_TO_UPDATE_REFUSAL: &str =
    "A request must set at least one of name, description, experimentConfig, or baselineRunId.";

/// One emulator: one shared engine, the service mounted on a router, and the request metadata
/// a handler reads.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        let (parts, ()) = http::Request::builder()
            .method("POST")
            .uri("/service/CloudWatchOmniFrontend/operation/Unused")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(())
            .expect("a well-formed request")
            .into_parts();
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts,
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    async fn create_experiment(
        &self,
        input: &CreateExperimentInput,
    ) -> Result<CreateExperimentOutput, CreateExperimentError> {
        CreateExperiment::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
    }

    async fn get_experiment(
        &self,
        experiment_id: &str,
    ) -> Result<GetExperimentOutput, GetExperimentError> {
        GetExperiment::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentInput {
                    experiment_id: experiment_id.to_string(),
                },
                &self.ctx(),
            )
            .await
    }

    async fn list_experiments(&self) -> Result<ListExperimentsOutput, ListExperimentsError> {
        ListExperiments::new(Arc::clone(&self.engine))
            .handle(
                ListExperimentsInput {
                    max_results: 50,
                    next_token: None,
                    experiment_type: None,
                    target_service_name: None,
                    created_after: None,
                    created_before: None,
                },
                &self.ctx(),
            )
            .await
    }

    async fn update_experiment(
        &self,
        input: &UpdateExperimentInput,
    ) -> Result<UpdateExperimentOutput, UpdateExperimentError> {
        UpdateExperiment::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
    }

    async fn delete_experiment(
        &self,
        experiment_id: &str,
    ) -> Result<DeleteExperimentOutput, DeleteExperimentError> {
        DeleteExperiment::new(Arc::clone(&self.engine))
            .handle(
                DeleteExperimentInput {
                    experiment_id: experiment_id.to_string(),
                },
                &self.ctx(),
            )
            .await
    }

    /// Move a run of `experiment_id` to `status`, the way the run's own end records it.
    fn end_run(&self, experiment_id: &str, run_id: &str, status: &str) {
        let state = omni::state::service_state(&*self.engine).expect("the store is reachable");
        let mut store = state.lock();
        let stored = store
            .experiments
            .get_mut(experiment_id)
            .expect("the experiment the run belongs to");
        let run = stored.runs.get_mut(run_id).expect("the run the write moves");
        run.summary.status = status.to_string();
    }

    /// Create one experiment whose results go to `log_group`, and answer the record the
    /// create persisted.
    async fn created(&self, service_name: &str, log_group: &str) -> ExperimentDetails {
        self.create_experiment(&create_input(service_name, log_group))
            .await
            .expect("the create is served")
            .experiment
    }

    /// Record one run of `experiment_id` in the store, the way the ExperimentRun operations
    /// record one: the run as every read of it answers, placed in time by `started_at`.
    fn seed_run(&self, experiment_id: &str, run: StoredExperimentRun) {
        let state = omni::state::service_state(&*self.engine).expect("the store is reachable");
        let mut store = state.lock();
        let stored = store
            .experiments
            .get_mut(experiment_id)
            .expect("the experiment the run belongs to");
        stored.runs.insert(run.summary.run_id.clone(), run);
    }

    /// The configuration the store holds for `experiment_id`, read without going through an
    /// operation, so a refusal can be shown to have written nothing.
    fn stored_log_group(&self, experiment_id: &str) -> String {
        let state = omni::state::service_state(&*self.engine).expect("the store is reachable");
        let store = state.lock();
        let stored = store
            .experiments
            .get(experiment_id)
            .expect("the experiment the read addresses");
        results_log_group(&stored.experiment_config).to_string()
    }

    /// Dispatch one rpcv2Cbor request over HTTP and return the status and body.
    async fn over_the_wire<I: SerializableStruct>(
        &self,
        operation: &str,
        input_schema: &Schema,
        input: &I,
    ) -> (u16, bytes::Bytes) {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(input_schema, input)
            .expect("the input shape serializes");
        let mut builder = http::Request::builder()
            .method("POST")
            .uri(format!(
                "/service/CloudWatchOmniFrontend/operation/{operation}"
            ))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor");
        for (name, value) in &self.parts.headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed rpcv2Cbor request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().clone())
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// answer the message it carries.
fn expect_refusal<O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> String {
    match result {
        Ok(output) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})"
        ),
        Err(error) => {
            assert_eq!(
                (error.shape_name(), error.http_status()),
                (expected_code, expected_status),
                "case {case:?}: expected {expected_code} ({expected_status}), got {} ({}): \
                 {error:?}",
                error.shape_name(),
                error.http_status()
            );
            format!("{error:?}")
        }
    }
}

/// A dataset configuration writing its run results to `results_log_group`.
fn dataset_config(results_log_group: &str) -> ExperimentConfig {
    ExperimentConfig::Dataset(DatasetExperimentConfig {
        execution_role_arn: EXECUTION_ROLE_ARN.to_string(),
        results_log_group: results_log_group.to_string(),
        trace_log_groups: None,
        collect_trace_stats: None,
    })
}

/// The log group a run writes its results to, read back out of a configuration.
fn results_log_group(config: &ExperimentConfig) -> &str {
    let ExperimentConfig::Dataset(dataset) = config;
    &dataset.results_log_group
}

/// A create of a DATASET experiment testing `service_name` and writing to `log_group`.
fn create_input(service_name: &str, log_group: &str) -> CreateExperimentInput {
    CreateExperimentInput {
        client_token: None,
        name: Some(format!("{service_name}-probe")),
        description: Some(format!("probing {service_name}")),
        target: ExperimentTarget {
            name: None,
            service_name: service_name.to_string(),
            environment: "prod".to_string(),
            definition: TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
                runtime_arn: format!(
                    "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT_ID}:runtime/{service_name}"
                ),
            }),
        },
        // The only value `ExperimentType` declares.
        experiment_type: "DATASET".to_string(),
        experiment_config: dataset_config(log_group),
        tags: None,
    }
}

/// A results log group inside the namespace this service writes and creates groups in.
fn held_log_group(leaf: &str) -> String {
    format!("{RESULTS_LOG_GROUP_PREFIX}{leaf}")
}

/// An update addressing `experiment_id` and asking for nothing else.
fn update_of(experiment_id: &str) -> UpdateExperimentInput {
    UpdateExperimentInput {
        experiment_id: experiment_id.to_string(),
        name: None,
        description: None,
        experiment_config: None,
        baseline_run_id: None,
    }
}

/// One run of an experiment, as the ExperimentRun operations record one.
fn run_record(
    run_id: &str,
    status: &str,
    role: &str,
    seq: u64,
    started_at: i64,
) -> StoredExperimentRun {
    StoredExperimentRun {
        seq,
        started_at: aws_smithy_types::DateTime::from_secs(started_at),
        summary: ExperimentRunSummary {
            run_id: run_id.to_string(),
            // `ExperimentRunSource`'s value for a run the caller's own code reports.
            source: "REPORTED".to_string(),
            status: status.to_string(),
            status_reason: (status == RUN_STATUS_DID_NOT_FINISH).then(|| "STOPPED".to_string()),
            producer_kind: Some("SDK".to_string()),
            target_version: None,
            dataset_source: Some("FILE".to_string()),
            dataset_id: None,
            dataset_name: Some("checkout-cases".to_string()),
            dataset_version: Some("v3".to_string()),
            rule_name: None,
            rule_content_hash: None,
            metadata: None,
            description: None,
            trace_stats: None,
            verdict: None,
            verdict_reason_code: None,
            verdict_reason: None,
            pass_rate: None,
            control_pass_rate: None,
            role: role.to_string(),
            control_run_id: None,
            cases_total: Some(12),
            passed: Some(11),
            created_at: aws_smithy_types::DateTime::from_secs(started_at),
            completed_at: (status == RUN_STATUS_COMPLETED)
                .then(|| aws_smithy_types::DateTime::from_secs(started_at + 60)),
        },
        // The half of a run only the run operations read: a run seeded for an experiment-level
        // rule carries no reported definition of its own.
        detail: ReportedRun::default(),
    }
}

#[tokio::test]
async fn an_update_applies_the_members_it_carries_and_leaves_the_rest() {
    // The rows differ along WHICH members the request carries — one member, several at once,
    // and the empty string each clearable member documents — because the rule is per member:
    // what the request names replaces the stored value and what it omits is untouched.
    let omni = Omni::new();
    let created = omni.created("checkout", &held_log_group("checkout")).await;
    omni.seed_run(
        &created.experiment_id,
        run_record("ci-build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 1_000),
    );

    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, UpdateExperimentInput, Box<dyn Fn(&ExperimentDetails)>)> = vec![
        (
            "a new name alone",
            UpdateExperimentInput {
                name: Some("checkout-probe-v2".to_string()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert_eq!(
                    experiment.name.as_deref(),
                    Some("checkout-probe-v2"),
                    "case \"a new name alone\": expected the written name, got {:?}",
                    experiment.name
                );
                assert_eq!(
                    experiment.description.as_deref(),
                    Some("probing checkout"),
                    "case \"a new name alone\": an omitted description is untouched, got {:?}",
                    experiment.description
                );
            }),
        ),
        (
            "a new description alone",
            UpdateExperimentInput {
                description: Some("probing checkout against the new index".to_string()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert_eq!(
                    experiment.description.as_deref(),
                    Some("probing checkout against the new index"),
                    "case \"a new description alone\": expected the written description, got {:?}",
                    experiment.description
                );
                assert_eq!(
                    experiment.name.as_deref(),
                    Some("checkout-probe-v2"),
                    "case \"a new description alone\": the name written before is untouched, got \
                     {:?}",
                    experiment.name
                );
            }),
        ),
        (
            "a new configuration alone",
            UpdateExperimentInput {
                experiment_config: Some(dataset_config(&held_log_group("checkout/second"))),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert_eq!(
                    results_log_group(&experiment.experiment_config),
                    held_log_group("checkout/second"),
                    "case \"a new configuration alone\": expected the written log group, got {:?}",
                    results_log_group(&experiment.experiment_config)
                );
            }),
        ),
        (
            "a baseline naming a completed target run",
            UpdateExperimentInput {
                baseline_run_id: Some("ci-build-1".to_string()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert_eq!(
                    experiment.baseline_run_id.as_deref(),
                    Some("ci-build-1"),
                    "case \"a baseline naming a completed target run\": expected the chosen run, \
                     got {:?}",
                    experiment.baseline_run_id
                );
            }),
        ),
        (
            "every member at once",
            UpdateExperimentInput {
                name: Some("checkout-probe-v3".to_string()),
                description: Some("probing checkout once more".to_string()),
                experiment_config: Some(dataset_config(&held_log_group("checkout/third"))),
                baseline_run_id: Some("ci-build-1".to_string()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert_eq!(
                    (
                        experiment.name.as_deref(),
                        experiment.description.as_deref(),
                        results_log_group(&experiment.experiment_config),
                        experiment.baseline_run_id.as_deref(),
                    ),
                    (
                        Some("checkout-probe-v3"),
                        Some("probing checkout once more"),
                        held_log_group("checkout/third").as_str(),
                        Some("ci-build-1"),
                    ),
                    "case \"every member at once\": expected every written member, got \
                     {experiment:?}"
                );
            }),
        ),
        (
            "an empty description, which clears it",
            UpdateExperimentInput {
                description: Some(String::new()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert!(
                    experiment.description.is_none(),
                    "case \"an empty description, which clears it\": expected no description, \
                     got {:?}",
                    experiment.description
                );
            }),
        ),
        (
            "an empty baselineRunId, which clears the baseline",
            UpdateExperimentInput {
                baseline_run_id: Some(String::new()),
                ..update_of(&created.experiment_id)
            },
            Box::new(|experiment| {
                assert!(
                    experiment.baseline_run_id.is_none(),
                    "case \"an empty baselineRunId, which clears the baseline\": expected no \
                     baseline, got {:?}",
                    experiment.baseline_run_id
                );
            }),
        ),
    ];

    for (case, input, expected) in rows {
        let updated = omni
            .update_experiment(&input)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the update is served, got {error:?}"))
            .experiment;
        expected(&updated);

        // The answer is the record, so the read that follows reports the same experiment.
        let read = omni
            .get_experiment(&created.experiment_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the read is served, got {error:?}"))
            .experiment;
        expected(&read);
        assert_eq!(
            (
                read.name.as_deref(),
                read.description.as_deref(),
                results_log_group(&read.experiment_config),
                read.baseline_run_id.as_deref(),
            ),
            (
                updated.name.as_deref(),
                updated.description.as_deref(),
                results_log_group(&updated.experiment_config),
                updated.baseline_run_id.as_deref(),
            ),
            "case {case:?}: the read reports what the update answered, got {read:?}"
        );

        // "The target and type cannot be changed", and nothing else of the experiment's
        // identity moves with a patch either.
        assert_eq!(
            (
                updated.experiment_id.as_str(),
                updated.experiment_arn.as_str(),
                updated.experiment_type.as_str(),
                updated.target.service_name.as_str(),
                updated.created_at.secs(),
            ),
            (
                created.experiment_id.as_str(),
                created.experiment_arn.as_str(),
                created.experiment_type.as_str(),
                created.target.service_name.as_str(),
                created.created_at.secs(),
            ),
            "case {case:?}: the identity of the experiment is untouched, got {updated:?}"
        );
        assert!(
            updated.updated_at.secs() >= created.created_at.secs(),
            "case {case:?}: an update never moves updatedAt before the creation instant, got \
             {:?}",
            updated.updated_at
        );
    }
}

#[tokio::test]
async fn an_update_of_an_experiment_the_account_does_not_hold_resolves_to_nothing() {
    let omni = Omni::new();
    let refused = omni
        .update_experiment(&UpdateExperimentInput {
            name: Some("renamed".to_string()),
            ..update_of(UNHELD_EXPERIMENT_ID)
        })
        .await;
    let reported = expect_refusal(
        "a well-formed id the account holds nothing under",
        refused,
        404,
        "ResourceNotFoundException",
    );
    assert!(
        reported.contains(&format!("Experiment not found: {UNHELD_EXPERIMENT_ID}")),
        "the miss names the id the request addressed, got {reported:?}"
    );
}

#[tokio::test]
async fn an_update_that_sets_no_member_is_refused() {
    // "A request must set at least one of name, description, experimentConfig, or
    // baselineRunId": a request carrying only the id it addresses asks for no change.
    let omni = Omni::new();
    let created = omni.created("search", &held_log_group("search")).await;
    let refused = omni.update_experiment(&update_of(&created.experiment_id)).await;
    let reported = expect_refusal(
        "an update carrying no updatable member",
        refused,
        400,
        "ValidationException",
    );
    assert!(
        reported.contains(NOTHING_TO_UPDATE_REFUSAL),
        "the refusal states the requirement, got {reported:?}"
    );
}

#[tokio::test]
async fn a_results_log_group_outside_the_service_namespace_is_refused_on_an_update_too() {
    // The admitted rows span the depth a group may sit at inside the namespace; the refused
    // rows span the ways a group can sit outside it — another service's namespace, no
    // namespace at all, a near-miss of the prefix and the prefix in another case. The rule is
    // the create's, so the sentence is the create's too.
    let omni = Omni::new();
    let created = omni.created("checkout", &held_log_group("checkout")).await;
    for (case, log_group, admitted) in [
        ("a group directly inside the namespace", held_log_group("one"), true),
        ("a group nested inside the namespace", held_log_group("one/two"), true),
        ("the namespace itself", RESULTS_LOG_GROUP_PREFIX.to_string(), true),
        (
            "another service's namespace",
            "/aws/lambda/checkout".to_string(),
            false,
        ),
        ("no namespace at all", "checkout-results".to_string(), false),
        (
            "a near-miss of the namespace",
            "/aws/cloudwatch/experiment/checkout".to_string(),
            false,
        ),
        (
            "the namespace in another case",
            "/AWS/CLOUDWATCH/EXPERIMENTS/checkout".to_string(),
            false,
        ),
    ] {
        let held_before = omni.stored_log_group(&created.experiment_id);
        let result = omni
            .update_experiment(&UpdateExperimentInput {
                experiment_config: Some(dataset_config(&log_group)),
                ..update_of(&created.experiment_id)
            })
            .await;
        if admitted {
            let updated = result
                .unwrap_or_else(|error| panic!("case {case:?}: the update is served, got {error:?}"))
                .experiment;
            assert_eq!(
                results_log_group(&updated.experiment_config),
                log_group,
                "case {case:?}: expected the written log group, got {:?}",
                results_log_group(&updated.experiment_config)
            );
        } else {
            let reported = expect_refusal(case, result, 400, "ValidationException");
            assert!(
                reported.contains(RESULTS_LOG_GROUP_REFUSAL),
                "case {case:?}: the refusal states the namespace rule, got {reported:?}"
            );
            assert!(
                !reported.contains(&log_group),
                "case {case:?}: the refusal carries nothing of the request, got {reported:?}"
            );
            assert_eq!(
                omni.stored_log_group(&created.experiment_id),
                held_before,
                "case {case:?}: a refused update writes nothing, got {:?}",
                omni.stored_log_group(&created.experiment_id)
            );
        }
    }
}

#[tokio::test]
async fn a_baseline_names_a_completed_target_run_of_this_experiment() {
    // "The run must be a COMPLETED target run of this experiment. A live control's run is
    // rejected whether or not it has ended" — the rows span a completed target run, a target
    // run still in flight, a stopped target run, a completed live control run, a run id the
    // experiment holds nothing under, and a run that belongs to ANOTHER experiment, and each
    // refusal states the part of that requirement the run it names missed rather than denying
    // that a run the experiment holds exists.
    let omni = Omni::new();
    let subject = omni.created("checkout", &held_log_group("checkout")).await;
    let other = omni.created("search", &held_log_group("search")).await;
    for (run_id, status, role, seq, started_at) in [
        ("ci-build-done", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 1_000),
        ("ci-build-live", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 2, 1_100),
        (
            "ci-build-stopped",
            RUN_STATUS_DID_NOT_FINISH,
            RUN_ROLE_TARGET,
            3,
            1_200,
        ),
        (
            "ci-build-control",
            RUN_STATUS_COMPLETED,
            RUN_ROLE_CONTROL,
            4,
            1_300,
        ),
    ] {
        omni.seed_run(
            &subject.experiment_id,
            run_record(run_id, status, role, seq, started_at),
        );
    }
    omni.seed_run(
        &other.experiment_id,
        run_record(
            "ci-other-done",
            RUN_STATUS_COMPLETED,
            RUN_ROLE_TARGET,
            1,
            1_000,
        ),
    );

    for (case, baseline, expected) in [
        ("a completed target run", "ci-build-done", None),
        (
            "a target run still in flight",
            "ci-build-live",
            Some(
                "BASELINE_RUN_NOT_COMPLETED: baselineRunId names ci-build-live, which is not \
                 COMPLETED; only a COMPLETED run can be the baseline",
            ),
        ),
        (
            "a target run that did not finish",
            "ci-build-stopped",
            Some(
                "BASELINE_RUN_NOT_COMPLETED: baselineRunId names ci-build-stopped, which is not \
                 COMPLETED; only a COMPLETED run can be the baseline",
            ),
        ),
        (
            "a completed live control run",
            "ci-build-control",
            Some(
                "BASELINE_RUN_NOT_TARGET: baselineRunId names ci-build-control, which is a live \
                 control run; only a target run of this experiment can be the baseline",
            ),
        ),
        (
            "a run id the experiment holds nothing under",
            "ci-absent-1",
            Some(
                "BASELINE_RUN_NOT_FOUND: baselineRunId names ci-absent-1, which is not a run of \
                 this experiment",
            ),
        ),
        (
            "a completed run of another experiment",
            "ci-other-done",
            Some(
                "BASELINE_RUN_NOT_FOUND: baselineRunId names ci-other-done, which is not a run \
                 of this experiment",
            ),
        ),
    ] {
        let result = omni
            .update_experiment(&UpdateExperimentInput {
                baseline_run_id: Some(baseline.to_string()),
                ..update_of(&subject.experiment_id)
            })
            .await;
        if let Some(expected) = expected {
            let reported = expect_refusal(case, result, 400, "ValidationException");
            assert!(
                reported.contains(expected),
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            let read = omni
                .get_experiment(&subject.experiment_id)
                .await
                .expect("the read is served")
                .experiment;
            assert_eq!(
                read.baseline_run_id.as_deref(),
                Some("ci-build-done"),
                "case {case:?}: a refused baseline leaves the stored one alone, got {:?}",
                read.baseline_run_id
            );
        } else {
            let updated = result
                .unwrap_or_else(|error| panic!("case {case:?}: the update is served, got {error:?}"))
                .experiment;
            assert_eq!(
                updated.baseline_run_id.as_deref(),
                Some(baseline),
                "case {case:?}: expected the chosen baseline, got {:?}",
                updated.baseline_run_id
            );
        }
    }
}

#[tokio::test]
async fn a_configuration_change_is_refused_while_a_run_is_in_flight() {
    // "Fails with a ConflictException if experimentConfig is changed while a run is RUNNING or
    // STOPPING. Changes to the name, description, or baseline run are always allowed." The
    // rows span every status the model declares for a run, so the guard is asserted to be
    // about a run still in flight rather than about a run existing at all.
    for (case, status, refused) in [
        ("a run that is RUNNING", RUN_STATUS_RUNNING, true),
        ("a run that is STOPPING", RUN_STATUS_STOPPING, true),
        ("a run that has COMPLETED", RUN_STATUS_COMPLETED, false),
        (
            "a run that DID_NOT_FINISH",
            RUN_STATUS_DID_NOT_FINISH,
            false,
        ),
    ] {
        let omni = Omni::new();
        let created = omni.created("checkout", &held_log_group("first")).await;
        omni.seed_run(
            &created.experiment_id,
            run_record("ci-build-1", status, RUN_ROLE_TARGET, 1, 1_000),
        );

        let result = omni
            .update_experiment(&UpdateExperimentInput {
                experiment_config: Some(dataset_config(&held_log_group("second"))),
                ..update_of(&created.experiment_id)
            })
            .await;
        if refused {
            let reported = expect_refusal(case, result, 409, "ConflictException");
            assert!(
                reported.contains(ACTIVE_RUNS_REFUSAL),
                "case {case:?}: the refusal states the state rule, got {reported:?}"
            );
            assert_eq!(
                omni.stored_log_group(&created.experiment_id),
                held_log_group("first"),
                "case {case:?}: the refused change writes nothing, got {:?}",
                omni.stored_log_group(&created.experiment_id)
            );

            // "Changes to the name, description, or baseline run are always allowed", so the
            // same experiment takes a rename while that run is in flight.
            let renamed = omni
                .update_experiment(&UpdateExperimentInput {
                    name: Some("checkout-probe-v2".to_string()),
                    ..update_of(&created.experiment_id)
                })
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: a rename is allowed in flight, got {error:?}")
                })
                .experiment;
            assert_eq!(
                renamed.name.as_deref(),
                Some("checkout-probe-v2"),
                "case {case:?}: expected the written name, got {:?}",
                renamed.name
            );

            // A request carrying the configuration the experiment already holds asks for no
            // change, so there is nothing for the run in flight to conflict with.
            let unchanged = omni
                .update_experiment(&UpdateExperimentInput {
                    experiment_config: Some(dataset_config(&held_log_group("first"))),
                    ..update_of(&created.experiment_id)
                })
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the stored configuration is not a change, got {error:?}")
                })
                .experiment;
            assert_eq!(
                results_log_group(&unchanged.experiment_config),
                held_log_group("first"),
                "case {case:?}: expected the stored log group, got {:?}",
                results_log_group(&unchanged.experiment_config)
            );
        } else {
            let updated = result
                .unwrap_or_else(|error| panic!("case {case:?}: the update is served, got {error:?}"))
                .experiment;
            assert_eq!(
                results_log_group(&updated.experiment_config),
                held_log_group("second"),
                "case {case:?}: expected the written log group, got {:?}",
                results_log_group(&updated.experiment_config)
            );
        }
    }
}

#[tokio::test]
async fn the_experiment_reports_the_runs_it_holds() {
    // `runCount` is "The number of runs of the experiment, including live control runs",
    // `targetRunCount` the same count "excluding live control runs", and `latestRun` "The most
    // recently started run" — all three read off the runs the experiment holds, so the rows
    // add runs one at a time and assert the three members after each.
    let omni = Omni::new();
    let created = omni.created("checkout", &held_log_group("checkout")).await;
    assert_eq!(
        (created.run_count, created.target_run_count),
        (0, 0),
        "a fresh experiment counts no runs, got ({}, {})",
        created.run_count,
        created.target_run_count
    );

    for (case, run, expected_total, expected_target, expected_latest) in [
        (
            "one completed target run",
            run_record("ci-build-1", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 1, 1_000),
            1,
            1,
            "ci-build-1",
        ),
        (
            "its live control run, which targetRunCount leaves out",
            run_record(
                "ci-build-1-control",
                RUN_STATUS_COMPLETED,
                RUN_ROLE_CONTROL,
                2,
                1_050,
            ),
            2,
            1,
            "ci-build-1-control",
        ),
        (
            "a later target run, which becomes the latest",
            run_record("ci-build-2", RUN_STATUS_RUNNING, RUN_ROLE_TARGET, 3, 2_000),
            3,
            2,
            "ci-build-2",
        ),
        (
            "a run started before every other one",
            run_record("ci-build-0", RUN_STATUS_COMPLETED, RUN_ROLE_TARGET, 4, 10),
            4,
            3,
            "ci-build-2",
        ),
    ] {
        omni.seed_run(&created.experiment_id, run);
        let read = omni
            .get_experiment(&created.experiment_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the read is served, got {error:?}"))
            .experiment;
        assert_eq!(
            (read.run_count, read.target_run_count),
            (expected_total, expected_target),
            "case {case:?}: expected ({expected_total}, {expected_target}), got ({}, {})",
            read.run_count,
            read.target_run_count
        );
        let latest = read
            .latest_run
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: an experiment with runs reports its latest"));
        assert_eq!(
            latest.run_id, expected_latest,
            "case {case:?}: expected {expected_latest:?} as the latest run, got {:?}",
            latest.run_id
        );
        // "Absent on an experiment's latestRun" (`ExperimentRunSummary$traceStats`).
        assert!(
            latest.trace_stats.is_none(),
            "case {case:?}: an experiment's latestRun carries no traceStats, got {:?}",
            latest.trace_stats
        );

        // A listing reports the same reading of the same runs.
        let listed = omni.list_experiments().await.expect("the listing is served");
        let item = listed
            .items
            .iter()
            .find(|item| item.experiment_id == created.experiment_id)
            .unwrap_or_else(|| panic!("case {case:?}: the listing reports the experiment"));
        assert_eq!(
            (
                item.run_count,
                item.target_run_count,
                item.latest_run.as_ref().map(|run| run.run_id.as_str()),
            ),
            (read.run_count, read.target_run_count, Some(expected_latest)),
            "case {case:?}: a listing reports what the read reports, got {item:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_is_refused_while_a_run_is_in_flight() {
    // `DeleteExperiment`'s own doc: "Deletes an experiment and its runs … Fails with a
    // ConflictException while a run is RUNNING or STOPPING; stop the runs first." The same
    // state rule a configuration change is judged by, read from the same runs, so the rows
    // span every status the model declares for a run.
    for (case, status, refused) in [
        ("a run that is RUNNING", RUN_STATUS_RUNNING, true),
        ("a run that is STOPPING", RUN_STATUS_STOPPING, true),
        ("a run that has COMPLETED", RUN_STATUS_COMPLETED, false),
        (
            "a run that DID_NOT_FINISH",
            RUN_STATUS_DID_NOT_FINISH,
            false,
        ),
    ] {
        let omni = Omni::new();
        let created = omni.created("checkout", &held_log_group("checkout")).await;
        omni.seed_run(
            &created.experiment_id,
            run_record("ci-build-1", status, RUN_ROLE_TARGET, 1, 1_000),
        );

        let result = omni.delete_experiment(&created.experiment_id).await;
        if refused {
            let reported = expect_refusal(case, result, 409, "ConflictException");
            assert!(
                reported.contains(ACTIVE_RUNS_REFUSAL),
                "case {case:?}: the refusal states the state rule, got {reported:?}"
            );
            // The refused delete released nothing, so the experiment is still readable.
            let read = omni
                .get_experiment(&created.experiment_id)
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the refused delete released nothing, got {error:?}")
                })
                .experiment;
            assert_eq!(
                read.experiment_id, created.experiment_id,
                "case {case:?}: expected the experiment still held, got {read:?}"
            );

            // Once that run has ended, the same delete is served and the id resolves to
            // nothing.
            omni.end_run(&created.experiment_id, "ci-build-1", RUN_STATUS_COMPLETED);
            omni.delete_experiment(&created.experiment_id)
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the delete is served once no run is in flight, got \
                            {error:?}")
                });
        } else {
            result.unwrap_or_else(|error| {
                panic!("case {case:?}: the delete is served, got {error:?}")
            });
        }
        let gone = omni.get_experiment(&created.experiment_id).await;
        expect_refusal(case, gone, 404, "ResourceNotFoundException");
    }
}

#[tokio::test]
async fn the_update_operation_is_routed() {
    // The symptom this suite's rules were written against: the operation answered the
    // router's unknown-operation body instead of reaching a handler. The request below is one
    // the model admits, so it must be served.
    let omni = Omni::new();
    let created = omni.created("checkout", &held_log_group("checkout")).await;
    let (status, body) = omni
        .over_the_wire(
            "UpdateExperiment",
            UPDATE_EXPERIMENT_INPUT_SCHEMA,
            &UpdateExperimentInput {
                name: Some("checkout-probe-v2".to_string()),
                ..update_of(&created.experiment_id)
            },
        )
        .await;
    let rendered = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "a request the model admits must be served, got {status}: {rendered:?}"
    );
    assert!(
        !rendered.contains("UnknownOperationError") && !rendered.contains("NotImplemented"),
        "the operation must reach its handler, got {rendered:?}"
    );
    assert!(
        rendered.contains("checkout-probe-v2"),
        "the wire answer carries the updated experiment, got {rendered:?}"
    );

    // A refusal the handler decides is reported as the modelled exception over the wire too.
    let (status, body) = omni
        .over_the_wire(
            "UpdateExperiment",
            UPDATE_EXPERIMENT_INPUT_SCHEMA,
            &UpdateExperimentInput {
                name: Some("renamed".to_string()),
                ..update_of(UNHELD_EXPERIMENT_ID)
            },
        )
        .await;
    let (code, message) = error_envelope("an update of an experiment that is not held", &body);
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "an update of an experiment the account does not hold is a miss, got {status} {code:?}: \
         {message:?}"
    );
    assert_eq!(
        message,
        format!("Experiment not found: {UNHELD_EXPERIMENT_ID}"),
        "the miss names the id the request addressed, got {message:?}"
    );
}
