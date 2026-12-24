// SPDX-License-Identifier: CC0-1.0

//! The BATCH JOB QUEUE target stage: what a pipe does with the events it is delivering when
//! its `Target` names an AWS Batch job queue.
//!
//! "The parameters for using an Batch job as a target" (`PipeTargetBatchJobParameters`) are
//! the SUBMISSION itself rather than members of a payload: its `JobDefinition` is "the job
//! definition used by this job", its `JobName` is "the name of the job", and the rest are the
//! overrides a submit carries — `ArrayProperties` ("the array properties for the submitted
//! job"), `RetryStrategy` ("the retry strategy to use for failed jobs. When a retry strategy
//! is specified here, it overrides the retry strategy defined in the job definition"),
//! `ContainerOverrides` ("the overrides that are sent to a container"), `DependsOn` ("a list
//! of dependencies for the job") and `Parameters` ("additional parameters passed to the job
//! that replace parameter substitution placeholders that are set in the job definition").
//!
//! So this target takes each event the stage was handed as ONE `SubmitJob` onto the queue the
//! `Target` names: `SubmitJob` submits one job per call, so a batch of N events becomes N
//! submitted jobs and never one job carrying the array. What the job then DOES is Batch's own
//! — the definition says that, and the overrides this pipe carries are applied over it by the
//! service that holds the job, which is why the pipe's `RetryStrategy` governs the job while
//! the job definition keeps its own.
//!
//! A submit the queue did not take is the target stage FAILING, exactly as a refused
//! `SendMessage` is: the records stay on their source and the pipe hands them over again. A
//! batch is submitted job by job, so a submit that was refused leaves the jobs before it
//! submitted — delivery is at-least-once, as it is for every other target, and never atomic
//! per batch.
//!
//! The submit is made over the in-process callback into THIS emulator ([`super::Clients`]), so
//! the only queue a pipe can reach is one this emulator itself holds: no socket is opened and
//! no name is resolved for the ARN a pipe carries.

use super::{CallFailure, Clients, Delivery};
use crate::ops::types::PipeTargetBatchJobParameters;

/// The resource type a Batch job queue's ARN names:
/// `arn:…:batch:…:job-queue/<name>`.
pub(super) const JOB_QUEUE_RESOURCE: &str = "job-queue";

/// The IAM action the delivery to a job queue is authorized under: the API call that SUBMITS
/// the job onto it, in Batch's own namespace.
pub(super) const SUBMIT_JOB_ACTION: &str = "batch:SubmitJob";

/// The job a pipe submits for each event: the queue it goes onto, and the submission the
/// pipe's `BatchJobParameters` spell out.
///
/// Every member is held AS THE PIPE CONFIGURED IT, because what a submit carries is the pipe's
/// configuration and not the event: `PipeTargetBatchJobParameters` carries no member the model
/// writes as a path into the event, so nothing here is resolved per record.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Job {
    /// The job queue's ARN as the pipe configured it: what the submits name their queue by,
    /// and the resource the submission is authorized on.
    arn: String,
    /// The Region the ARN names — a job is submitted onto the queue in its own Region.
    region: String,
    /// `JobDefinition` (`@required`): "this value can be one of `name`, `name:revision`, or
    /// the Amazon Resource Name (ARN) for the job definition".
    job_definition: String,
    /// `JobName` (`@required`): "the name of the job".
    job_name: String,
    /// The overrides the submission carries, as the pipe configured them.
    parameters: PipeTargetBatchJobParameters,
}

impl Job {
    /// The ARN the pipe named this queue by: the resource the submission is authorized on, and
    /// what the submits name their queue by.
    pub(super) fn arn(&self) -> &str {
        &self.arn
    }
}

/// The job queue the `Target` ARN `arn` names, carrying the submission `parameters` spell out,
/// or why this data plane does not deliver to it.
///
/// `JobDefinition` and `JobName` are both `@required`, so a configuration carrying the member
/// carries them; one carrying NO `BatchJobParameters` at all names no job to submit — which is
/// why the writes that configure a pipe refuse such a configuration
/// ([`crate::state::cross_resource_violation`]) and why a record that reached this data plane
/// carrying none polls nothing rather than submitting a job the pipe never described.
pub(super) fn resolve(
    arn: &str,
    region: &str,
    parameters: Option<&PipeTargetBatchJobParameters>,
) -> Result<Job, String> {
    let parameters = parameters.cloned().ok_or_else(|| {
        "it carries no BatchJobParameters, so there is no job for it to submit".to_string()
    })?;
    Ok(Job {
        arn: arn.to_string(),
        region: region.to_string(),
        job_definition: parameters.job_definition.clone(),
        job_name: parameters.job_name.clone(),
        parameters,
    })
}

/// Submit one job per event of the batch onto the queue, or why the queue did not take them.
///
/// Each submit carries the job the pipe described, so a batch of N events comes to N jobs. A
/// submit the queue refused is the whole attempt failing: nothing of the batch is finished with
/// its source, so the records are handed over again.
pub(super) async fn submit(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    job: &Job,
    payloads: &[Delivery<'_>],
) -> Result<(), CallFailure> {
    // Cloned once: the client is reached through the store of clients, and each submit is built
    // while the request that carries it is held.
    let client = clients.batch(callback, &job.region).clone();
    for _ in payloads {
        submission(&client, job).send().await.map_err(|error| {
            super::called_service::call_failure(
                format!(
                    "the target job queue {} did not take the job ({})",
                    job.arn,
                    ::aws_smithy_types::error::display::DisplayErrorContext(&error)
                ),
                super::called_service::BATCH,
                job.arn(),
                &error,
            )
        })?;
    }
    Ok(())
}

/// ONE event as the submit that puts its job on the queue: the job definition and name the
/// pipe configured, under every override its `BatchJobParameters` carry.
fn submission(
    client: &::aws_sdk_batch::Client,
    job: &Job,
) -> ::aws_sdk_batch::operation::submit_job::builders::SubmitJobFluentBuilder {
    let parameters = &job.parameters;
    let mut request = client
        .submit_job()
        .job_name(&job.job_name)
        .job_queue(job.arn())
        .job_definition(&job.job_definition);
    if let Some(array) = parameters.array_properties.as_ref() {
        request = request.array_properties(
            ::aws_sdk_batch::types::ArrayProperties::builder()
                .set_size(array.size)
                .build(),
        );
    }
    // "When a retry strategy is specified here, it overrides the retry strategy defined in the
    // job definition": the override travels on the submit, so the job the queue holds carries
    // it while the definition itself keeps the strategy it was registered with.
    if let Some(retry) = parameters.retry_strategy.as_ref() {
        request = request.retry_strategy(
            ::aws_sdk_batch::types::RetryStrategy::builder()
                .set_attempts(retry.attempts)
                .build(),
        );
    }
    if let Some(overrides) = parameters.container_overrides.as_ref() {
        request = request.container_overrides(container_overrides(overrides));
    }
    for dependency in parameters.depends_on.iter().flatten() {
        let mut built = ::aws_sdk_batch::types::JobDependency::builder();
        if let Some(id) = dependency.job_id.as_ref() {
            built = built.job_id(id);
        }
        if let Some(kind) = dependency.r#type.as_ref() {
            built = built.r#type(::aws_sdk_batch::types::ArrayJobDependency::from(
                kind.as_str(),
            ));
        }
        request = request.depends_on(built.build());
    }
    if let Some(substitutions) = parameters.parameters.as_ref() {
        request = request.set_parameters(Some(substitutions.clone()));
    }
    request
}

/// `ContainerOverrides` as the submit carries them: "the overrides that are sent to a
/// container".
fn container_overrides(
    overrides: &crate::ops::types::BatchContainerOverrides,
) -> ::aws_sdk_batch::types::ContainerOverrides {
    let mut built = ::aws_sdk_batch::types::ContainerOverrides::builder()
        .set_command(overrides.command.clone())
        .set_instance_type(overrides.instance_type.clone());
    for variable in overrides.environment.iter().flatten() {
        let mut pair = ::aws_sdk_batch::types::KeyValuePair::builder();
        if let Some(name) = variable.name.as_ref() {
            pair = pair.name(name);
        }
        if let Some(value) = variable.value.as_ref() {
            pair = pair.value(value);
        }
        built = built.environment(pair.build());
    }
    for requirement in overrides.resource_requirements.iter().flatten() {
        built = built.resource_requirements(
            ::aws_sdk_batch::types::ResourceRequirement::builder()
                .value(&requirement.value)
                .r#type(::aws_sdk_batch::types::ResourceType::from(
                    requirement.r#type.as_str(),
                ))
                .build(),
        );
    }
    built.build()
}

#[cfg(test)]
mod tests {
    use super::{resolve, Job, JOB_QUEUE_RESOURCE};
    use crate::ops::types::{
        BatchContainerOverrides, BatchEnvironmentVariable, BatchResourceRequirement,
        BatchRetryStrategy, PipeTargetBatchJobParameters,
    };

    /// The job queue every row below submits onto.
    const QUEUE: &str = "arn:aws:batch:us-east-1:000000000000:job-queue/orders";

    /// The parameters a pipe configures, from the two members the model requires.
    fn parameters(definition: &str, name: &str) -> PipeTargetBatchJobParameters {
        PipeTargetBatchJobParameters {
            job_definition: definition.to_string(),
            job_name: name.to_string(),
            ..PipeTargetBatchJobParameters::default()
        }
    }

    /// RULE: a job-queue target submits the job the pipe's `BatchJobParameters` describe onto
    /// the queue its `Target` names, whichever form the job definition was written in.
    ///
    /// The rows differ along how the definition is referenced — a bare name, a revision and an
    /// ARN, the three forms `JobDefinition` documents — which is what the rule generalises over.
    #[test]
    fn a_job_is_resolved_from_the_configured_definition_and_name() {
        // (case, the configured JobDefinition, the configured JobName)
        let rows: [(&str, &str, &str); 3] = [
            ("a bare definition name", "orders", "orders-job"),
            ("a definition revision", "orders:3", "orders-job"),
            (
                "a definition ARN",
                "arn:aws:batch:us-east-1:000000000000:job-definition/orders:3",
                "orders-job",
            ),
        ];
        for (case, definition, name) in rows {
            let configured = parameters(definition, name);
            let job: Job = resolve(QUEUE, "us-east-1", Some(&configured))
                .unwrap_or_else(|reason| panic!("case {case:?}: no job was resolved ({reason})"));
            assert_eq!(
                job.arn(),
                QUEUE,
                "case {case:?}: expected the job on the configured queue, got {job:?}"
            );
            assert_eq!(
                job.job_definition, definition,
                "case {case:?}: expected the definition {definition:?}, got {:?}",
                job.job_definition
            );
            assert_eq!(
                job.job_name, name,
                "case {case:?}: expected the job name {name:?}, got {:?}",
                job.job_name
            );
        }
        // And a configuration carrying no parameters at all resolves no job.
        let unconfigured = resolve(QUEUE, "us-east-1", None);
        assert!(
            unconfigured.is_err(),
            "case \"no batch job parameters at all\": expected no job to be resolved, got \
             {unconfigured:?}"
        );
    }

    /// RULE: every override the pipe configured travels on the submit, so the job the queue
    /// holds carries the pipe's own retry strategy, container overrides and substitutions.
    ///
    /// The rows differ along which override the pipe configures, which is what the rule
    /// generalises over; what the submit comes to is asserted on the request it builds.
    #[test]
    fn every_configured_override_travels_on_the_submit() {
        let mut with_retries = parameters("orders", "orders-job");
        with_retries.retry_strategy = Some(BatchRetryStrategy { attempts: Some(4) });
        let mut with_container = parameters("orders", "orders-job");
        with_container.container_overrides = Some(BatchContainerOverrides {
            command: Some(vec!["run".to_string(), "--now".to_string()]),
            environment: Some(vec![BatchEnvironmentVariable {
                name: Some("TENANT".to_string()),
                value: Some("amber".to_string()),
            }]),
            instance_type: Some("m5.large".to_string()),
            resource_requirements: Some(vec![BatchResourceRequirement {
                r#type: "VCPU".to_string(),
                value: "2".to_string(),
            }]),
        });
        let mut with_substitutions = parameters("orders", "orders-job");
        with_substitutions.parameters = Some(
            [("shard".to_string(), "7".to_string())]
                .into_iter()
                .collect(),
        );
        // (case, the parameters the pipe configured, what the built submit must carry)
        let rows: [(&str, PipeTargetBatchJobParameters, Expected); 4] = [
            (
                "no override at all",
                parameters("orders", "orders-job"),
                Expected::default(),
            ),
            (
                "the retry strategy that overrides the definition's",
                with_retries,
                Expected {
                    attempts: Some(4),
                    ..Expected::default()
                },
            ),
            (
                "the overrides sent to the container",
                with_container,
                Expected {
                    command: vec!["run", "--now"],
                    environment: vec![("TENANT", "amber")],
                    instance_type: Some("m5.large"),
                    resource_requirements: vec![("VCPU", "2")],
                    ..Expected::default()
                },
            ),
            (
                "the parameters that replace the definition's placeholders",
                with_substitutions,
                Expected {
                    substitutions: vec![("shard", "7")],
                    ..Expected::default()
                },
            ),
        ];
        for (case, configured, expected) in rows {
            let job = resolve(QUEUE, "us-east-1", Some(&configured))
                .unwrap_or_else(|reason| panic!("case {case:?}: no job was resolved ({reason})"));
            expected.holds_for(case, &job);
        }
    }

    /// What one row expects the submit the pipe builds to carry.
    #[derive(Default)]
    struct Expected {
        attempts: Option<i32>,
        command: Vec<&'static str>,
        environment: Vec<(&'static str, &'static str)>,
        instance_type: Option<&'static str>,
        resource_requirements: Vec<(&'static str, &'static str)>,
        substitutions: Vec<(&'static str, &'static str)>,
    }

    impl Expected {
        /// Assert the submit built for `job` carries exactly this.
        fn holds_for(&self, case: &str, job: &Job) {
            let built = super::submission(&client(), job)
                .as_input()
                .clone()
                .build()
                .unwrap_or_else(|error| panic!("case {case:?}: the submit is well formed ({error})"));
            assert_eq!(
                (built.job_name(), built.job_queue(), built.job_definition()),
                (
                    Some(job.job_name.as_str()),
                    Some(job.arn()),
                    Some(job.job_definition.as_str())
                ),
                "case {case:?}: expected the configured job on the configured queue, got {built:?}"
            );
            let attempts = built
                .retry_strategy()
                .and_then(::aws_sdk_batch::types::RetryStrategy::attempts);
            assert_eq!(
                attempts, self.attempts,
                "case {case:?}: expected {:?} attempts, got {attempts:?}",
                self.attempts
            );
            let overrides = built.container_overrides();
            let command: Vec<&str> = overrides
                .map(|overrides| overrides.command().iter().map(String::as_str).collect())
                .unwrap_or_default();
            assert_eq!(
                command, self.command,
                "case {case:?}: expected the command {:?}, got {command:?}",
                self.command
            );
            let environment: Vec<(&str, &str)> = overrides
                .map(|overrides| {
                    overrides
                        .environment()
                        .iter()
                        .map(|pair| (pair.name().unwrap_or_default(), pair.value().unwrap_or_default()))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                environment, self.environment,
                "case {case:?}: expected the environment {:?}, got {environment:?}",
                self.environment
            );
            let instance_type = overrides.and_then(
                ::aws_sdk_batch::types::ContainerOverrides::instance_type,
            );
            assert_eq!(
                instance_type, self.instance_type,
                "case {case:?}: expected the instance type {:?}, got {instance_type:?}",
                self.instance_type
            );
            let requirements: Vec<(&str, &str)> = overrides
                .map(|overrides| {
                    overrides
                        .resource_requirements()
                        .iter()
                        .map(|requirement| {
                            (
                                requirement
                                    .r#type()
                                    .map(::aws_sdk_batch::types::ResourceType::as_str)
                                    .unwrap_or_default(),
                                requirement.value().unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                requirements, self.resource_requirements,
                "case {case:?}: expected the resource requirements {:?}, got {requirements:?}",
                self.resource_requirements
            );
            let mut substitutions: Vec<(&str, &str)> = built
                .parameters()
                .map(|parameters| {
                    parameters
                        .iter()
                        .map(|(key, value)| (key.as_str(), value.as_str()))
                        .collect()
                })
                .unwrap_or_default();
            substitutions.sort_unstable();
            assert_eq!(
                substitutions, self.substitutions,
                "case {case:?}: expected the parameters {:?}, got {substitutions:?}",
                self.substitutions
            );
        }
    }

    /// A client the submits are built against. It is never sent through: these rows assert
    /// what the REQUEST carries, which is what the queue is handed.
    fn client() -> ::aws_sdk_batch::Client {
        ::aws_sdk_batch::Client::from_conf(
            ::aws_sdk_batch::Config::builder()
                .behavior_version(::aws_sdk_batch::config::BehaviorVersion::latest())
                .region(::aws_sdk_batch::config::Region::new("us-east-1"))
                .build(),
        )
    }

    /// RULE: a job queue is the resource type a Batch job queue's ARN names, so that is the
    /// token the target resolution matches on.
    #[test]
    fn a_job_queue_arn_names_the_job_queue_resource_type() {
        let parsed = ::service_common::arn::parse(QUEUE)
            .expect("the fixture queue is a well-formed resource ARN");
        assert_eq!(
            parsed.resource_type(),
            JOB_QUEUE_RESOURCE,
            "case \"a job queue ARN\": expected the resource type {JOB_QUEUE_RESOURCE:?}, got \
             {:?}",
            parsed.resource_type()
        );
    }
}
