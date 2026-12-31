// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for CloudWatchOmni's Experiments surface: `CreateExperiment`,
//! `GetExperiment` and `ListExperiments`.
//!
//! Every call goes through a real operation handler holding the SAME shared engine the
//! router hands every service, so a create is observable by the reader that runs next;
//! the rows that assert a refusal the FRAMEWORK decides — the modelled input constraints,
//! which are applied before any handler runs — are driven over the rpcv2Cbor wire, so what
//! a real client reads is what is asserted.
//!
//! The suite asserts the RULES rather than one recorded exchange:
//!
//! * a create mints an experiment, persists it and answers with the persisted record: the
//!   id in the form the model fixes (`exp-` and 26 characters of `[0-9A-Z]`), its ARN in
//!   this service's namespace, the target and the configuration the request carried, no
//!   runs yet, and one creation instant reported as both `createdAt` and `updatedAt`;
//! * `GetExperiment` answers from that same store, so a read reports the record the create
//!   persisted, and an id the account holds nothing under is a `ResourceNotFoundException`
//!   (404);
//! * a dataset experiment's run results are written by this service's execution role, so
//!   `experimentConfig.dataset.resultsLogGroup` has to sit in the log-group namespace this
//!   service owns: a group outside it is a `ValidationException` (400) naming the member
//!   and the required namespace, and persists nothing;
//! * `ListExperiments` reports the experiments the store holds NEWEST FIRST as summaries,
//!   always carrying `items` (an empty list for an account holding none), restricted to
//!   every filter the request names, and paged at `maxResults` with a `nextToken` that
//!   resumes where the page stopped and is absent on the last page;
//! * `DeleteExperiment` releases the experiment its id identifies, so the id resolves to
//!   nothing and the listing no longer reports it, and a delete of an experiment the
//!   account does not hold succeeds all the same;
//! * the modelled input constraints are refused at the boundary with the counted envelope,
//!   the member path and the requirement — one clause per violated constraint, so an id
//!   that breaks both its `@length` and its `@pattern` is reported with both.
//!
//! Each assertion names its case and the actual value, so a failure identifies the row of
//! the table that broke.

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
use omni::ops::types::{
    AgentCoreRuntimeDefinition, CreateExperimentInput, CreateExperimentOutput,
    DatasetExperimentConfig, DeleteExperimentInput, DeleteExperimentOutput, ExperimentConfig,
    ExperimentSummary, ExperimentTarget, GetExperimentInput, GetExperimentOutput,
    HttpsEndpointDefinition, ListExperimentsInput, ListExperimentsOutput, TargetDefinition,
    TargetUnitValue, CREATE_EXPERIMENT_INPUT_SCHEMA, GET_EXPERIMENT_INPUT_SCHEMA,
    LIST_EXPERIMENTS_INPUT_SCHEMA,
};
use omni::state::{
    EXPERIMENT_ARN_RESOURCE_TYPE, INVALID_NEXT_TOKEN_MESSAGE, RESULTS_LOG_GROUP_PREFIX,
};

use super::validation_message_wording::error_envelope;

/// The region the suite signs for; the handler records the signed region on the
/// experiment, so every ARN below is expected to carry it.
const REGION: &str = "us-west-2";

/// The account every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// The only value `ExperimentType` declares
/// (`smithy_query(query="shape", shape="ExperimentType")`).
fn dataset_type() -> &'static str {
    "DATASET"
}

/// An execution role ARN satisfying `ExecutionRoleArn`'s modelled
/// `^arn:aws[a-z-]*:iam::[0-9]{12}:role/.+$`.
const EXECUTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmniExperimentRunner";

/// A well-formed `experimentId` the account holds nothing under: `exp-` and 26 characters
/// of `[0-9A-Z]`, so it passes the boundary and reaches the handler's lookup.
const UNHELD_EXPERIMENT_ID: &str = "exp-00000000000000000000000000";

/// The WHOLE sentence a refusal of a results log group outside the service's own namespace
/// states, spelled here rather than read from the crate so the wording itself is pinned:
/// recorded behavior is wholly FIXED text — the error code, the member path that was wrong,
/// and the namespace that member has to sit in — carrying nothing of the request.
const RESULTS_LOG_GROUP_REFUSAL: &str = "RESULTS_LOG_GROUP_INVALID: \
     experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, \
     where the execution role writes and creates results log groups";

/// The whole refusal a create whose HTTPS target carries a base URL the service cannot reach
/// the target at earns, retyped here so the suite pins the wording a client reads rather than
/// whatever the source happens to say.
const TARGET_DEFINITION_REFUSAL: &str = "TARGET_DEFINITION_INVALID: \
     target.definition.httpsEndpoint.baseUrl must be an https:// URL with a host and no \
     userinfo, query or fragment";

/// One emulator: one shared engine, the service mounted on a router, and the request
/// metadata a handler reads.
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
        // The router's service and the operations constructed below all hold the SAME
        // engine, so both front doors read and write one store.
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

    async fn list_experiments(
        &self,
        input: &ListExperimentsInput,
    ) -> Result<ListExperimentsOutput, ListExperimentsError> {
        ListExperiments::new(Arc::clone(&self.engine))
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

/// Require a modelled failure with the status and error code the model declares for it.
fn expect_modelled_error<O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> E {
    match result {
        Ok(output) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})"
        ),
        Err(error) => {
            assert_eq!(
                error.shape_name(),
                expected_code,
                "case {case:?}: expected error code {expected_code}, got {error:?}"
            );
            assert_eq!(
                error.http_status(),
                expected_status,
                "case {case:?}: expected HTTP {expected_status} for {expected_code}, got {}",
                error.http_status()
            );
            error
        }
    }
}

/// A target reached at an AgentCore runtime.
fn agent_core_target(service_name: &str, environment: &str, name: Option<&str>) -> ExperimentTarget {
    ExperimentTarget {
        name: name.map(str::to_string),
        service_name: service_name.to_string(),
        environment: environment.to_string(),
        definition: TargetDefinition::agentCoreRuntime(AgentCoreRuntimeDefinition {
            runtime_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT_ID}:runtime/{service_name}"
            ),
        }),
    }
}

/// A target reached at an HTTPS endpoint.
fn https_target(service_name: &str, environment: &str, name: Option<&str>) -> ExperimentTarget {
    ExperimentTarget {
        name: name.map(str::to_string),
        service_name: service_name.to_string(),
        environment: environment.to_string(),
        definition: TargetDefinition::httpsEndpoint(HttpsEndpointDefinition {
            base_url: format!("https://{service_name}.example.internal/v1"),
        }),
    }
}

/// A target reached at `base_url` over HTTPS, whatever that URL spells.
fn https_target_at(base_url: &str) -> ExperimentTarget {
    ExperimentTarget {
        name: Some("orders api".to_string()),
        service_name: "checkout".to_string(),
        environment: "beta".to_string(),
        definition: TargetDefinition::httpsEndpoint(HttpsEndpointDefinition {
            base_url: base_url.to_string(),
        }),
    }
}

/// The base URL an experiment's target is reached at, read back off a stored definition.
fn target_base_url(target: &ExperimentTarget) -> Option<&str> {
    match &target.definition {
        TargetDefinition::httpsEndpoint(endpoint) => Some(endpoint.base_url.as_str()),
        TargetDefinition::agentCoreRuntime(_) | TargetDefinition::Custom(_) => None,
    }
}

/// A target the caller reaches itself: `custom` targets `smithy.api#Unit`, so it carries no
/// body at all.
fn custom_target(service_name: &str, environment: &str, name: Option<&str>) -> ExperimentTarget {
    ExperimentTarget {
        name: name.map(str::to_string),
        service_name: service_name.to_string(),
        environment: environment.to_string(),
        definition: TargetDefinition::Custom(TargetUnitValue {}),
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

/// A create naming `target` and writing its results to `results_log_group`.
fn create_input(target: ExperimentTarget, log_group: &str) -> CreateExperimentInput {
    CreateExperimentInput {
        client_token: None,
        name: None,
        description: None,
        target,
        experiment_type: dataset_type().to_string(),
        experiment_config: dataset_config(log_group),
        tags: None,
    }
}

/// A results log group inside the namespace this service writes and creates groups in.
fn held_log_group(leaf: &str) -> String {
    format!("{RESULTS_LOG_GROUP_PREFIX}{leaf}")
}

/// The `experimentId` form the model fixes: `exp-` and exactly 26 characters of
/// `[0-9A-Z]` (`ExperimentId`'s `@length(30..30)` and `^exp-[0-9A-Z]{26}$`).
fn assert_well_formed_id(case: &str, experiment_id: &str) {
    let suffix = experiment_id.strip_prefix("exp-").unwrap_or_else(|| {
        panic!("case {case:?}: an experimentId carries the exp- prefix, got {experiment_id:?}")
    });
    assert_eq!(
        suffix.len(),
        26,
        "case {case:?}: an experimentId carries 26 characters after its prefix, got \
         {experiment_id:?}"
    );
    assert!(
        suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase()),
        "case {case:?}: an experimentId's suffix is drawn from [0-9A-Z], got {experiment_id:?}"
    );
}

/// What a row of the create table asks for, and what the reads that follow it must report.
struct CreateCase {
    label: &'static str,
    input: CreateExperimentInput,
}

#[tokio::test]
async fn a_create_persists_the_experiment_every_read_reports() {
    // The rows differ along the target's definition (the two the model declares a
    // reachable target for), along whether the optional members are carried at all, along
    // the depth of the results log group inside the service namespace, and along the
    // optional trace-collection members — not by renaming one experiment.
    let cases = vec![
        CreateCase {
            label: "an AgentCore target, nothing optional carried",
            input: create_input(
                agent_core_target("checkout", "prod", None),
                &held_log_group("checkout"),
            ),
        },
        CreateCase {
            label: "an HTTPS target with a name, a description and tags",
            input: CreateExperimentInput {
                name: Some("weekly regression".to_string()),
                description: Some("the regression suite the release gate runs".to_string()),
                tags: Some(
                    [("team".to_string(), "observability".to_string())]
                        .into_iter()
                        .collect(),
                ),
                ..create_input(
                    https_target("search", "gamma", Some("search frontend")),
                    &held_log_group("search/regression"),
                )
            },
        },
        CreateCase {
            label: "a configuration collecting trace statistics from trace log groups",
            input: CreateExperimentInput {
                client_token: Some("token-collect-traces".to_string()),
                experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                    execution_role_arn: EXECUTION_ROLE_ARN.to_string(),
                    results_log_group: held_log_group("traced"),
                    trace_log_groups: Some(vec!["/aws/spans".to_string()]),
                    collect_trace_stats: Some(true),
                }),
                ..create_input(agent_core_target("payments", "beta", None), "unused")
            },
        },
        CreateCase {
            label: "the service namespace itself as the results log group",
            input: create_input(
                https_target("inventory", "prod", None),
                RESULTS_LOG_GROUP_PREFIX,
            ),
        },
        CreateCase {
            label: "a custom target, whose definition carries no body",
            input: create_input(
                custom_target("legacy", "prod", Some("the legacy runner")),
                &held_log_group("legacy"),
            ),
        },
    ];

    for case in cases {
        let omni = Omni::new();
        let created = omni
            .create_experiment(&case.input)
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: a well-formed create must be served, got {error:?}", case.label)
            })
            .experiment;

        assert_well_formed_id(case.label, &created.experiment_id);
        let expected_arn = format!(
            "arn:aws:cloudwatch:{REGION}:{ACCOUNT_ID}:{EXPERIMENT_ARN_RESOURCE_TYPE}/{}",
            created.experiment_id
        );
        assert_eq!(
            created.experiment_arn, expected_arn,
            "case {:?}: expected the ARN {expected_arn:?}, got {:?}",
            case.label, created.experiment_arn
        );
        assert_eq!(
            (created.name.as_deref(), created.description.as_deref()),
            (
                case.input.name.as_deref(),
                case.input.description.as_deref()
            ),
            "case {:?}: the create echoes the name and description it carried, got {:?}",
            case.label,
            (created.name.as_deref(), created.description.as_deref())
        );
        assert_eq!(
            format!("{:?}", created.target),
            format!("{:?}", case.input.target),
            "case {:?}: the create echoes the target it carried, got {:?}",
            case.label,
            created.target
        );
        assert_eq!(
            format!("{:?}", created.experiment_config),
            format!("{:?}", case.input.experiment_config),
            "case {:?}: the create echoes the configuration it carried, got {:?}",
            case.label,
            created.experiment_config
        );
        assert_eq!(
            (created.run_count, created.target_run_count),
            (0, 0),
            "case {:?}: a created experiment has no runs yet, got {:?}",
            case.label,
            (created.run_count, created.target_run_count)
        );
        assert!(
            created.latest_run.is_none() && created.baseline_run_id.is_none(),
            "case {:?}: a created experiment has neither a latest run nor a baseline, got \
             {:?}",
            case.label,
            (&created.latest_run, &created.baseline_run_id)
        );
        assert_eq!(
            created.created_at, created.updated_at,
            "case {:?}: nothing has updated the experiment yet, got createdAt {:?} and \
             updatedAt {:?}",
            case.label, created.created_at, created.updated_at
        );

        // ROUND TRIP: the read answers from the store the create wrote.
        let read = omni
            .get_experiment(&created.experiment_id)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {:?}: the created experiment must read back, got {error:?}",
                    case.label
                )
            })
            .experiment;
        assert_eq!(
            format!("{read:?}"),
            format!("{created:?}"),
            "case {:?}: the read must report the record the create persisted, got {read:?}",
            case.label
        );

        // ... and so does the listing.
        let listed = omni
            .list_experiments(&page_of(50))
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: the listing must be served, got {error:?}", case.label)
            })
            .items;
        assert_eq!(
            ids_of(&listed),
            vec![created.experiment_id.clone()],
            "case {:?}: the listing must report the created experiment, got {:?}",
            case.label,
            ids_of(&listed)
        );
        let summary = listed.first().expect("the listing reported one experiment");
        assert_eq!(
            (
                summary.experiment_arn.as_str(),
                summary.name.as_deref(),
                summary.run_count,
                summary.created_at
            ),
            (
                created.experiment_arn.as_str(),
                created.name.as_deref(),
                created.run_count,
                created.created_at
            ),
            "case {:?}: a summary projects the record the read reports, got {summary:?}",
            case.label
        );
    }
}

/// A listing asking for a page of `max_results` from the start.
fn page_of(max_results: i32) -> ListExperimentsInput {
    ListExperimentsInput {
        max_results,
        ..Default::default()
    }
}

/// The ids a page reported, in the order it reported them.
fn ids_of(items: &[ExperimentSummary]) -> Vec<String> {
    items
        .iter()
        .map(|summary| summary.experiment_id.clone())
        .collect()
}

#[tokio::test]
async fn a_results_log_group_outside_the_service_namespace_is_refused() {
    // The admitted rows span the depth a group may sit at inside the namespace; the
    // refused rows span the ways a group can sit outside it — another service's namespace,
    // no namespace at all, a near-miss of the prefix, the prefix without its leading
    // separator, and the prefix in another case. The required namespace is
    // `crate::state::RESULTS_LOG_GROUP_PREFIX`, read from there rather than retyped.
    for leaf in ["alpha", "alpha/beta", "alpha.beta_gamma-1", "#special"] {
        let omni = Omni::new();
        let log_group = held_log_group(leaf);
        let created = omni
            .create_experiment(&create_input(
                agent_core_target("checkout", "prod", None),
                &log_group,
            ))
            .await
            .unwrap_or_else(|error| {
                panic!("case {log_group:?}: a group in the namespace must be admitted, got {error:?}")
            })
            .experiment;
        assert_eq!(
            results_log_group(&created.experiment_config),
            log_group,
            "case {log_group:?}: the admitted group must be the one persisted, got {:?}",
            results_log_group(&created.experiment_config)
        );
    }

    for log_group in [
        "/aws/lambda/omni-runner",
        "experiment-results",
        "/aws/cloudwatch/experiment/alpha",
        "aws/cloudwatch/experiments/alpha",
        "/AWS/CLOUDWATCH/EXPERIMENTS/alpha",
        "/aws/cloudwatch/alpha",
    ] {
        let omni = Omni::new();
        // Driven over the wire, so the WHOLE message a client reads is what is asserted.
        let (status, body) = omni
            .over_the_wire(
                "CreateExperiment",
                CREATE_EXPERIMENT_INPUT_SCHEMA,
                &create_input(https_target("checkout", "prod", None), log_group),
            )
            .await;
        let (code, message) = error_envelope(log_group, &body);
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {log_group:?}: expected 400 ValidationException, got {status} {code:?}: \
             {message:?}"
        );
        assert_eq!(
            message, RESULTS_LOG_GROUP_REFUSAL,
            "case {log_group:?}: expected {RESULTS_LOG_GROUP_REFUSAL:?}, got {message:?}"
        );
        assert!(
            !message.contains(log_group),
            "case {log_group:?}: the refusal states the required namespace and not the group \
             the request carried, got {message:?}"
        );

        // Nothing is created by the refused call.
        let listed = omni
            .list_experiments(&page_of(50))
            .await
            .expect("the listing is served")
            .items;
        assert!(
            listed.is_empty(),
            "case {log_group:?}: a refused create must persist nothing, got {:?}",
            ids_of(&listed)
        );
    }
}

#[tokio::test]
async fn a_target_base_url_outside_the_form_the_model_fixes_is_refused() {
    // `HttpsEndpointDefinition$baseUrl` is "The base URL of the service. Must use https:// and
    // cannot include userinfo, a query, or a fragment", so the admitted rows span what that
    // form leaves free — the host, an explicit port, the depth of the path, a trailing
    // separator — and each is persisted exactly as it was written.
    for base_url in [
        "https://example.com/orders",
        "https://example.com",
        "https://example.com/",
        "https://orders.example.internal:8443/v1/orders",
        "https://example.com/orders/v2/items",
    ] {
        let omni = Omni::new();
        let created = omni
            .create_experiment(&create_input(
                https_target_at(base_url),
                &held_log_group("alpha"),
            ))
            .await
            .unwrap_or_else(|error| {
                panic!("case {base_url:?}: a bare https URL must be admitted, got {error:?}")
            })
            .experiment;
        // ... and read back unchanged through the operation that reports the experiment.
        let read = omni
            .get_experiment(&created.experiment_id)
            .await
            .unwrap_or_else(|error| panic!("case {base_url:?}: the experiment reads back: {error:?}"))
            .experiment;
        assert_eq!(
            target_base_url(&read.target),
            Some(base_url),
            "case {base_url:?}: expected the base URL to be persisted unchanged, got {:?}",
            target_base_url(&read.target)
        );
    }

    // The other two kinds of definition carry no base URL at all, so nothing about this rule
    // applies to them: each is still admitted.
    for (case, target) in [
        ("an AgentCore runtime", agent_core_target("checkout", "prod", None)),
        ("a target the caller drives itself", custom_target("checkout", "prod", None)),
    ] {
        let omni = Omni::new();
        let created = omni
            .create_experiment(&create_input(target, &held_log_group("alpha")))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: a definition carrying no base URL is admitted: {error:?}")
            });
        assert_well_formed_id(case, &created.experiment.experiment_id);
    }

    // The refused rows span each way a base URL can fall outside that form: another scheme, a
    // query, either half of the userinfo, a fragment, the empty spelling of a query or a
    // fragment, no host to reach at all, and text that is no URL.
    for base_url in [
        "http://example.com/orders",
        "ftp://example.com/orders",
        "https://example.com/orders?stage=beta",
        "https://example.com/orders?",
        "https://reviewer@example.com/orders",
        "https://reviewer:secret@example.com/orders",
        "https://example.com/orders#latest",
        "https://example.com/orders#",
        "https://",
        "example.com/orders",
        "orders",
    ] {
        let omni = Omni::new();
        // Driven over the wire, so the WHOLE message a client reads is what is asserted.
        let (status, body) = omni
            .over_the_wire(
                "CreateExperiment",
                CREATE_EXPERIMENT_INPUT_SCHEMA,
                &create_input(https_target_at(base_url), &held_log_group("alpha")),
            )
            .await;
        let (code, message) = error_envelope(base_url, &body);
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {base_url:?}: expected 400 ValidationException, got {status} {code:?}: \
             {message:?}"
        );
        assert_eq!(
            message, TARGET_DEFINITION_REFUSAL,
            "case {base_url:?}: expected {TARGET_DEFINITION_REFUSAL:?}, got {message:?}"
        );

        // Nothing is created by the refused call.
        let listed = omni
            .list_experiments(&page_of(50))
            .await
            .expect("the listing is served")
            .items;
        assert!(
            listed.is_empty(),
            "case {base_url:?}: a refused create must persist nothing, got {:?}",
            ids_of(&listed)
        );
    }
}

#[tokio::test]
async fn a_listing_reports_an_empty_page_for_an_account_holding_none() {
    let omni = Omni::new();
    let listed = omni
        .list_experiments(&page_of(50))
        .await
        .expect("the listing is served");
    assert!(
        listed.items.is_empty() && listed.next_token.is_none(),
        "an account holding no experiment is answered an empty page and no token, got {listed:?}"
    );
}

#[tokio::test]
async fn a_listing_reports_newest_first_and_pages_at_max_results() {
    let omni = Omni::new();
    // Five experiments, created in order, so the listing's order is the reverse of this
    // vector whatever page size the rows below ask for.
    let mut created: Vec<String> = Vec::new();
    for index in 0..5_u32 {
        created.push(
            omni.create_experiment(&create_input(
                agent_core_target(&format!("service-{index}"), "prod", None),
                &held_log_group(&format!("run-{index}")),
            ))
            .await
            .unwrap_or_else(|error| panic!("case {index}: the create must be served, got {error:?}"))
            .experiment
            .experiment_id,
        );
    }
    let newest_first: Vec<String> = created.iter().rev().cloned().collect();

    // The page sizes span one at a time, a size that does not divide the count, one that
    // does, exactly the count and more than the count.
    for page_size in [1, 2, 3, 5, 100] {
        let mut seen: Vec<String> = Vec::new();
        let mut next_token = None;
        let mut pages = 0;
        loop {
            let page = omni
                .list_experiments(&ListExperimentsInput {
                    max_results: page_size,
                    next_token: next_token.clone(),
                    ..Default::default()
                })
                .await
                .unwrap_or_else(|error| {
                    panic!("case {page_size}: the listing must be served, got {error:?}")
                });
            assert!(
                page.items.len() <= usize::try_from(page_size).expect("a positive page size"),
                "case {page_size}: a page holds at most maxResults summaries, got {}",
                page.items.len()
            );
            seen.extend(ids_of(&page.items));
            pages += 1;
            assert!(
                pages <= 6,
                "case {page_size}: the paging must terminate, got {pages} pages"
            );
            match page.next_token {
                Some(token) => next_token = Some(token),
                None => break,
            }
        }
        assert_eq!(
            seen, newest_first,
            "case {page_size}: the pages must partition the experiments newest first, got {seen:?}"
        );
    }

    // A token this service did not mint for an experiment listing names no resume point.
    let refused = omni
        .list_experiments(&ListExperimentsInput {
            max_results: 10,
            next_token: Some("not-a-token".to_string()),
            ..Default::default()
        })
        .await;
    let error = expect_modelled_error("a token this service did not mint", refused, 400, "ValidationException");
    assert!(
        format!("{error:?}").contains(INVALID_NEXT_TOKEN_MESSAGE),
        "a token this service did not mint is refused as one, got {error:?}"
    );
}

#[tokio::test]
async fn a_listing_restricts_the_page_to_every_filter_the_request_names() {
    let omni = Omni::new();
    let checkout = omni
        .create_experiment(&create_input(
            agent_core_target("checkout", "prod", None),
            &held_log_group("checkout"),
        ))
        .await
        .expect("the create is served")
        .experiment;
    let search = omni
        .create_experiment(&create_input(
            https_target("search", "gamma", None),
            &held_log_group("search"),
        ))
        .await
        .expect("the create is served")
        .experiment;
    let created_at = search.created_at.secs();

    // Each row names one or more filters and the ids the page must hold, newest first.
    let both = vec![search.experiment_id.clone(), checkout.experiment_id.clone()];
    let cases: Vec<(&str, ListExperimentsInput, Vec<String>)> = vec![
        ("no filter at all", page_of(50), both.clone()),
        (
            "the type every experiment carries",
            ListExperimentsInput {
                experiment_type: Some(dataset_type().to_string()),
                ..page_of(50)
            },
            both.clone(),
        ),
        (
            "one target service name",
            ListExperimentsInput {
                target_service_name: Some("checkout".to_string()),
                ..page_of(50)
            },
            vec![checkout.experiment_id.clone()],
        ),
        (
            "a target service name nothing targets",
            ListExperimentsInput {
                target_service_name: Some("billing".to_string()),
                ..page_of(50)
            },
            Vec::new(),
        ),
        (
            "created after an instant before them",
            ListExperimentsInput {
                created_after: Some(::aws_smithy_types::DateTime::from_secs(created_at - 60)),
                ..page_of(50)
            },
            both.clone(),
        ),
        (
            "created after an instant past them",
            ListExperimentsInput {
                created_after: Some(::aws_smithy_types::DateTime::from_secs(created_at + 60)),
                ..page_of(50)
            },
            Vec::new(),
        ),
        (
            "created before an instant past them",
            ListExperimentsInput {
                created_before: Some(::aws_smithy_types::DateTime::from_secs(created_at + 60)),
                ..page_of(50)
            },
            both.clone(),
        ),
        (
            "created before an instant before them",
            ListExperimentsInput {
                created_before: Some(::aws_smithy_types::DateTime::from_secs(created_at - 60)),
                ..page_of(50)
            },
            Vec::new(),
        ),
        (
            "a window around them",
            ListExperimentsInput {
                created_after: Some(::aws_smithy_types::DateTime::from_secs(created_at - 60)),
                created_before: Some(::aws_smithy_types::DateTime::from_secs(created_at + 60)),
                ..page_of(50)
            },
            both.clone(),
        ),
        (
            "a type that matches and a service name that does not",
            ListExperimentsInput {
                experiment_type: Some(dataset_type().to_string()),
                target_service_name: Some("billing".to_string()),
                ..page_of(50)
            },
            Vec::new(),
        ),
        (
            "a service name that matches and a window that does not",
            ListExperimentsInput {
                target_service_name: Some("search".to_string()),
                created_after: Some(::aws_smithy_types::DateTime::from_secs(created_at + 60)),
                ..page_of(50)
            },
            Vec::new(),
        ),
    ];

    for (label, input, expected) in cases {
        let listed = omni
            .list_experiments(&input)
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: the listing must be served, got {error:?}")
            })
            .items;
        assert_eq!(
            ids_of(&listed),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            ids_of(&listed)
        );
    }
}

#[tokio::test]
async fn an_experiment_the_account_does_not_hold_resolves_to_nothing() {
    let omni = Omni::new();
    let read = omni.get_experiment(UNHELD_EXPERIMENT_ID).await;
    let error = expect_modelled_error(
        "a well-formed id the account holds nothing under",
        read,
        404,
        "ResourceNotFoundException",
    );
    assert!(
        format!("{error:?}").contains(UNHELD_EXPERIMENT_ID),
        "the miss names the id the request addressed, got {error:?}"
    );
}

#[tokio::test]
async fn the_experiment_operations_are_routed() {
    // The symptom this suite's rules were written against: the family answered the
    // router's unknown-operation body instead of reaching a handler. Each operation is
    // driven over the wire with a request its own model admits, and none of them may be
    // answered as an operation this service does not have.
    let omni = Omni::new();
    let created = omni
        .create_experiment(&create_input(
            agent_core_target("checkout", "prod", None),
            &held_log_group("checkout"),
        ))
        .await
        .expect("the create is served")
        .experiment;

    let create = omni
        .over_the_wire(
            "CreateExperiment",
            CREATE_EXPERIMENT_INPUT_SCHEMA,
            &create_input(
                https_target("search", "prod", None),
                &held_log_group("search"),
            ),
        )
        .await;
    let get = omni
        .over_the_wire(
            "GetExperiment",
            GET_EXPERIMENT_INPUT_SCHEMA,
            &GetExperimentInput {
                experiment_id: created.experiment_id.clone(),
            },
        )
        .await;
    let list = omni
        .over_the_wire("ListExperiments", LIST_EXPERIMENTS_INPUT_SCHEMA, &page_of(50))
        .await;

    for (operation, (status, body)) in [
        ("CreateExperiment", create),
        ("GetExperiment", get),
        ("ListExperiments", list),
    ] {
        assert_eq!(
            status,
            200,
            "case {operation:?}: a request the model admits must be served, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
        let rendered = String::from_utf8_lossy(&body).to_string();
        assert!(
            !rendered.contains("UnknownOperationError") && !rendered.contains("NotImplemented"),
            "case {operation:?}: the operation must reach its handler, got {rendered:?}"
        );
    }
}

#[tokio::test]
async fn an_id_outside_its_modelled_class_is_refused_with_one_clause_per_violation() {
    // `ExperimentId` is `@length(min: 30, max: 30)` and `^exp-[0-9A-Z]{26}$`
    // (`smithy_query(query="operation", operation="GetExperiment")`), so an id can break
    // one constraint, the other, or both — and the envelope counts the clauses it states.
    // The `@pattern` is quoted without the whole-value anchors the model wraps it in,
    // which is this service's rendering of one.
    const PATTERN: &str =
        "Value at 'experimentId' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: exp-[0-9A-Z]{26}";
    const TOO_SHORT: &str =
        "Value at 'experimentId' failed to satisfy constraint: Member must have length greater \
         than or equal to 30";
    const TOO_LONG: &str =
        "Value at 'experimentId' failed to satisfy constraint: Member must have length less than \
         or equal to 30";

    let omni = Omni::new();
    let cases: Vec<(&str, String, String)> = vec![
        (
            "shorter than the fixed length and outside the pattern",
            "exp-SHORT".to_string(),
            format!("2 validation errors detected: {TOO_SHORT}; {PATTERN}"),
        ),
        (
            "one character short, inside the pattern's class",
            format!("exp-{}", "A".repeat(25)),
            format!("2 validation errors detected: {TOO_SHORT}; {PATTERN}"),
        ),
        (
            "one character long, inside the pattern's class",
            format!("exp-{}", "A".repeat(27)),
            format!("2 validation errors detected: {TOO_LONG}; {PATTERN}"),
        ),
        (
            "the fixed length, outside the pattern's class",
            format!("exp-{}", "a".repeat(26)),
            format!("1 validation error detected: {PATTERN}"),
        ),
        (
            "the fixed length, without the prefix",
            "X".repeat(30),
            format!("1 validation error detected: {PATTERN}"),
        ),
    ];

    for (label, experiment_id, expected) in cases {
        let (status, body) = omni
            .over_the_wire(
                "GetExperiment",
                GET_EXPERIMENT_INPUT_SCHEMA,
                &GetExperimentInput {
                    experiment_id: experiment_id.clone(),
                },
            )
            .await;
        let (code, message) = error_envelope(label, &body);
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected 400 ValidationException, got {status} {code:?}: {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&experiment_id),
            "case {label:?}: the refusal states the requirement and not the id the request \
             carried, got {message:?}"
        );
    }

    // An id that satisfies both constraints reaches the handler, which is the only place
    // that can tell whether the account holds it.
    let (status, body) = omni
        .over_the_wire(
            "GetExperiment",
            GET_EXPERIMENT_INPUT_SCHEMA,
            &GetExperimentInput {
                experiment_id: UNHELD_EXPERIMENT_ID.to_string(),
            },
        )
        .await;
    let (code, message) = error_envelope("a well-formed id", &body);
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "a well-formed id reaches the handler's lookup, got {status} {code:?}: {message:?}"
    );
}

#[tokio::test]
async fn a_page_size_is_refused_only_outside_the_published_range() {
    // `ListExperimentsInput.maxResults` is modelled `@range(min: 1, max: 100)`: both
    // published bounds are served and one step past each is refused with the requirement
    // and the modelled bound.
    let omni = Omni::new();
    for max_results in [1, 50, 100] {
        let (status, body) = omni
            .over_the_wire(
                "ListExperiments",
                LIST_EXPERIMENTS_INPUT_SCHEMA,
                &page_of(max_results),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {max_results}: a page size inside the modelled range must be served, got \
             {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
    }

    for (max_results, requirement) in [
        (0, "Member must have value greater than or equal to 1"),
        (101, "Member must have value less than or equal to 100"),
        (i32::MAX, "Member must have value less than or equal to 100"),
    ] {
        let label = format!("maxResults {max_results}");
        let (status, body) = omni
            .over_the_wire(
                "ListExperiments",
                LIST_EXPERIMENTS_INPUT_SCHEMA,
                &page_of(max_results),
            )
            .await;
        let (code, message) = error_envelope(&label, &body);
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected 400 ValidationException, got {status} {code:?}: {message:?}"
        );
        let expected = format!(
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             {requirement}"
        );
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_repeated_client_token_returns_the_original_experiment() {
    // "Repeated requests with the same token return the original result instead of
    // creating a second experiment" (`clientToken`). The rows differ along the token's
    // own class (`@length(1..64)`, `^[!-~]+$`): one character, punctuation, and the
    // longest token the model admits.
    for token in ["t", "retry/2026-01-01#1", &"z".repeat(64)] {
        let omni = Omni::new();
        let input = CreateExperimentInput {
            client_token: Some(token.to_string()),
            ..create_input(
                agent_core_target("checkout", "prod", None),
                &held_log_group("checkout"),
            )
        };
        let first = omni
            .create_experiment(&input)
            .await
            .unwrap_or_else(|error| panic!("case {token:?}: the create must be served, got {error:?}"))
            .experiment;
        let second = omni
            .create_experiment(&input)
            .await
            .unwrap_or_else(|error| panic!("case {token:?}: the retry must be served, got {error:?}"))
            .experiment;
        assert_eq!(
            second.experiment_id, first.experiment_id,
            "case {token:?}: a retry reports the original experiment, got {:?}",
            second.experiment_id
        );

        let listed = omni
            .list_experiments(&page_of(50))
            .await
            .expect("the listing is served")
            .items;
        assert_eq!(
            ids_of(&listed),
            vec![first.experiment_id.clone()],
            "case {token:?}: a retry creates no second experiment, got {:?}",
            ids_of(&listed)
        );
    }

    // A create carrying no token is not a retry of anything: two of them are two
    // experiments.
    let omni = Omni::new();
    let input = create_input(
        https_target("search", "prod", None),
        &held_log_group("search"),
    );
    let first = omni.create_experiment(&input).await.expect("served").experiment;
    let second = omni.create_experiment(&input).await.expect("served").experiment;
    assert_ne!(
        first.experiment_id, second.experiment_id,
        "two creates carrying no token are two experiments, got {:?} twice",
        first.experiment_id
    );
    let listed = omni
        .list_experiments(&page_of(50))
        .await
        .expect("the listing is served")
        .items;
    assert_eq!(
        ids_of(&listed),
        vec![second.experiment_id.clone(), first.experiment_id.clone()],
        "both experiments are held, newest first, got {:?}",
        ids_of(&listed)
    );
}

#[tokio::test]
async fn a_delete_releases_the_experiment_every_read_reported() {
    let omni = Omni::new();
    let kept = omni
        .create_experiment(&create_input(
            agent_core_target("checkout", "prod", None),
            &held_log_group("checkout"),
        ))
        .await
        .expect("the create is served")
        .experiment;
    let doomed = omni
        .create_experiment(&CreateExperimentInput {
            client_token: Some("token-doomed".to_string()),
            ..create_input(
                https_target("search", "prod", None),
                &held_log_group("search"),
            )
        })
        .await
        .expect("the create is served")
        .experiment;

    omni.delete_experiment(&doomed.experiment_id)
        .await
        .expect("the delete is served");

    // The id resolves to nothing, and the listing reports only what the store still holds.
    expect_modelled_error(
        "a deleted experiment",
        omni.get_experiment(&doomed.experiment_id).await,
        404,
        "ResourceNotFoundException",
    );
    let listed = omni
        .list_experiments(&page_of(50))
        .await
        .expect("the listing is served")
        .items;
    assert_eq!(
        ids_of(&listed),
        vec![kept.experiment_id.clone()],
        "the delete releases one experiment and leaves the rest, got {:?}",
        ids_of(&listed)
    );

    // The token the released experiment was created under names nothing to replay, so a
    // create carrying it again creates.
    let recreated = omni
        .create_experiment(&CreateExperimentInput {
            client_token: Some("token-doomed".to_string()),
            ..create_input(
                https_target("search", "prod", None),
                &held_log_group("search"),
            )
        })
        .await
        .expect("the create is served")
        .experiment;
    assert_ne!(
        recreated.experiment_id, doomed.experiment_id,
        "a token whose experiment was deleted replays nothing, got {:?}",
        recreated.experiment_id
    );

    // "Deleting an experiment that does not exist or was already deleted succeeds": the
    // rows are a second delete of the same id and an id the account never held.
    for (label, experiment_id) in [
        ("already deleted", doomed.experiment_id.as_str()),
        ("never held", UNHELD_EXPERIMENT_ID),
    ] {
        omni.delete_experiment(experiment_id)
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: the delete must succeed, got {error:?}")
            });
    }
}

#[tokio::test]
async fn a_target_definition_survives_the_wire_whichever_member_it_names() {
    // `TargetDefinition` is a union of three members (`smithy_query(query="shape",
    // shape="TargetDefinition")`), one of which carries no body at all. A create is driven
    // over the wire for each, then read back from the store, so a member the declaration
    // drops shows up as a request that does not deserialize rather than as a passing row.
    for (label, target) in [
        (
            "agentCoreRuntime",
            agent_core_target("checkout", "prod", None),
        ),
        ("httpsEndpoint", https_target("search", "gamma", None)),
        ("custom", custom_target("legacy", "prod", None)),
    ] {
        let omni = Omni::new();
        let (status, body) = omni
            .over_the_wire(
                "CreateExperiment",
                CREATE_EXPERIMENT_INPUT_SCHEMA,
                &create_input(target.clone(), &held_log_group("alpha")),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {label:?}: a target the model declares must be served, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
        let listed = omni
            .list_experiments(&page_of(50))
            .await
            .expect("the listing is served")
            .items;
        assert_eq!(
            listed.len(),
            1,
            "case {label:?}: the create must have persisted one experiment, got {:?}",
            ids_of(&listed)
        );
        let stored = listed.first().expect("the listing reported one experiment");
        assert_eq!(
            format!("{:?}", stored.target),
            format!("{target:?}"),
            "case {label:?}: the target the wire carried must be the one persisted, got {:?}",
            stored.target
        );
    }
}
