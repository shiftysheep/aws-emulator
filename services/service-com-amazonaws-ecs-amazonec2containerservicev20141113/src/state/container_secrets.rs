// SPDX-License-Identifier: CC0-1.0

//! The values the agent FETCHES for a container before that container exists — a container
//! definition's `secrets` — and the stop a task whose execution role may not read one earns.
//!
//! # The rule this module implements
//!
//! `ContainerDefinition$secrets` is "the secrets to pass to the container", each entry a
//! `Secret { name, valueFrom }` where `valueFrom` is "the secret to expose to the container.
//! The supported values are either the full ARN of the Secrets Manager secret or the full
//! ARN of the parameter in the SSM Parameter Store". The value is read BEFORE the container
//! starts and is exposed to it as the environment variable the entry's `name` spells, and
//! the read is made as the task's EXECUTION role —
//! `TaskDefinition$executionRoleArn` is "the task execution role that grants the Amazon ECS
//! container agent permission to make Amazon Web Services API calls on your behalf" — never
//! as the task role, which is the role the container's own calls are signed with.
//!
//! So a launch whose execution role may not read a secret the revision references launches
//! nothing: no container starts, nothing is delivered to the log group its configuration
//! names, and the task is stopped at the instant it would otherwise have started, with the
//! stop code of a task that never ran ([`STOP_CODE_TASK_FAILED_TO_START`]) and the
//! `stoppedReason` the agent words for a resource it could not retrieve
//! ([`unable_to_retrieve_secret_message`]). The same stop is earned by a launch whose role
//! MAY read a reference that still resolves to no value — "you can also specify a specific
//! JSON key within the secret", and a document that states no such key states no value for it
//! — because the resource the container was to be given could not be produced either way. A
//! launch whose references all resolve runs, and each entry's value is in the environment of
//! the container's program ([`super::container_runtime`]).
//!
//! Both halves ask the service that OWNS the secret: whether the role may read it, and
//! whether there is a value to read, are answered by Secrets Manager's own gate over its own
//! store ([`::service_com_amazonaws_secretsmanager_secretsmanager::state::secret_retrieval`]),
//! and the VALUE is answered by that service's own `GetSecretValue` over the emulator's
//! in-process callback — so what is injected is what a client reads back from that service,
//! and nothing is fetched for a reference it would refuse.
//!
//! A `valueFrom` naming a Systems Manager PARAMETER is the other store's — that service owns
//! both halves of it the same way, so it is decided and retrieved beside this one
//! ([`super::parameter_store_secrets`]). A reference naming neither store is launched with
//! nothing decided for it.
//!
//! # Where each half happens
//!
//! Both halves happen at LAUNCH, before any container of the task exists, because that is
//! where the agent retrieves a task's execution resources:
//!
//! * WHETHER the execution role may read each reference is decided in the pass that fetches
//!   the images the task's containers run ([`evaluate_image_pulls`]): the registry
//!   authentication and the secrets are one step of the agent's, which is why the two
//!   verdicts are recorded together and why the reason a refusal carries names them together;
//! * the VALUE each reference selects is read by the retrieval pass
//!   ([`settle_secret_retrievals`]), which runs after it: that read is a call to another
//!   emulated service, which a store pass cannot make, so it is made off the store's lock and
//!   its verdict is recorded on the task the same way. A reference whose value cannot be
//!   produced — a `json-key` the retrieved document does not state, a value that is no
//!   document at all — stops the task at the instant it would otherwise have started, with
//!   the stop of a task that never ran, and no container of it starts.
//!
//! The task's own START therefore WAITS for that second half to answer
//! ([`TaskRecord::launch_steps_taken`], through [`TaskRecord::secrets_retrieval_settled`]):
//! the retrieval answers after the call that started it has returned, and a start taken while
//! it is outstanding would report a task running whose containers the agent has not been
//! cleared to create — and the refusal the answer carries would then reach a task that had
//! already started, where no stop is recorded for it, leaving a task whose containers never
//! ran running with no verdict at all for whatever is waiting on it.
//!
//! The value is read AGAIN where the container's program starts
//! ([`super::container_runtime`]), because nothing of it is kept in this service's store: the
//! container's environment is built from what the owning service answers then. A value that
//! has gone away between the two — a secret deleted in between — starts no program and
//! records no exit code, because nothing ran; and the TASK such a container belongs to is
//! stopped where that read answers, with the stop of a task whose containers Amazon ECS could
//! not create and this module's own account of the resource it could not retrieve
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::stop_task_whose_containers_could_not_start`]).
//! A task none of whose containers was ever created is not one that is running: it is stopped
//! wherever the agent gave up on creating them, so a client waiting for the task it placed to
//! settle is answered rather than left waiting for a container nothing is going to start.
//!
//! LOCK ORDER: the cross-service reads here take the Secrets Manager store's lock (which
//! takes the IAM store's), each holding no other while it does, and hand back owned values —
//! so they are called with NO guard of this service's store held, the same contract
//! [`evaluate_image_pulls`] has.
//!
//! # Bounds
//!
//! At most [`MAX_FETCHED_SECRETS_PER_REVISION`] references of one revision are decided and
//! retrieved; past that, a reference is neither, so a revision referencing secrets without
//! end cannot make one launch do work without end.

use std::collections::BTreeMap;

use ::aws_sdk_secretsmanager::error::ProvideErrorMetadata;
use ::service_com_amazonaws_secretsmanager_secretsmanager::state::secret_retrieval;

use super::*;

/// The other values a container definition has the agent fetch before it starts: the variables
/// the Amazon S3 objects its `environmentFiles` names state.
mod environment_files;
pub use environment_files::*;

/// One value a container definition has the agent fetch for it.
#[derive(Debug, Clone)]
pub struct ContainerSecret {
    /// `ContainerDefinition$name` of the container that takes it.
    pub container_name: String,
    /// `Secret$name`: "the name of the secret", which is the environment variable the value
    /// is exposed to the container as for a `secrets` entry, and the log-driver option it
    /// fills for a `secretOptions` one.
    pub name: String,
    /// The Region the reference is RESOLVED at for a store that takes a name as well as an
    /// ARN: the Region the task runs in, which is the Region of the revision it runs
    /// ([`super::parameter_store_secrets::ParameterStoreReference::parse`]).
    pub region: String,
    /// `Secret$valueFrom`: "the secret to expose to the container".
    pub value_from: String,
    /// Whether this entry is a `secrets` entry, whose value the container's process sees as
    /// the environment variable [`Self::name`] — as against a `logConfiguration`
    /// `secretOptions` entry, which is "the secrets to pass to the log configuration" and so
    /// configures the log driver rather than the container's environment. Either way the
    /// agent retrieves it under the execution role, which is what the launch decision is
    /// about.
    pub environment_variable: bool,
}

/// The secrets every container of `definition` has the agent fetch, in the order the
/// revision lists them: each container's own `secrets`, then the `secretOptions` of its log
/// configuration.
///
/// The order is what decides WHICH refusal a launch referencing several unreadable secrets
/// stops with, so it is the revision's own order and nothing else.
pub fn definition_secrets(definition: &TaskDefinitionRecord) -> Vec<ContainerSecret> {
    // A reference written as a NAME rather than an ARN names no Region of its own, so it is
    // resolved in the Region the task runs in, which is the Region of the revision it runs.
    let region = ::service_common::arn::parse(&definition.arn)
        .map(|arn| arn.region.to_string())
        .unwrap_or_default();
    let mut collected = Vec::new();
    for container in &definition.container_definitions {
        let container_name = container.name.clone().unwrap_or_default();
        for secret in container.secrets.iter().flatten() {
            collected.push(ContainerSecret {
                container_name: container_name.clone(),
                name: secret.name.clone(),
                region: region.clone(),
                value_from: secret.value_from.clone(),
                environment_variable: true,
            });
        }
        for secret in container
            .log_configuration
            .iter()
            .flat_map(|logging| logging.secret_options.iter().flatten())
        {
            collected.push(ContainerSecret {
                container_name: container_name.clone(),
                name: secret.name.clone(),
                region: region.clone(),
                value_from: secret.value_from.clone(),
                environment_variable: false,
            });
        }
    }
    if collected.len() > MAX_FETCHED_SECRETS_PER_REVISION {
        // The ceiling is this emulator's, so it is TRACED rather than passed over in
        // silence: a reference past it is neither decided nor retrieved, and the reader of
        // that task cannot otherwise tell that from a revision that referenced fewer.
        ::tracing::warn!(
            family = %definition.family,
            revision = definition.revision,
            referenced = collected.len(),
            limit = MAX_FETCHED_SECRETS_PER_REVISION,
            "this revision references more secrets than this emulator retrieves for one \
             revision, so the references past that are not retrieved"
        );
        collected.truncate(MAX_FETCHED_SECRETS_PER_REVISION);
    }
    collected
}

/// How many secret references ONE revision has this emulator retrieve. THIS NUMBER IS THE
/// EMULATOR'S, not an AWS quota: every reference is one in-process retrieval made for every
/// task of the revision, so without a ceiling a caller registering references without end
/// would have each launch do work without end. Far above what a realistic revision carries —
/// a revision holds at most [`MAX_CONTAINER_DEFINITIONS`] containers, so this is several
/// values per container.
pub const MAX_FETCHED_SECRETS_PER_REVISION: usize = 64;

/// The `secrets` of ONE container, as the environment variables its program is given them
/// in: the entries whose value the container's process sees
/// ([`ContainerSecret::environment_variable`]).
pub fn container_environment_secrets(
    definition: &TaskDefinitionRecord,
    container_name: &str,
) -> Vec<ContainerSecret> {
    definition_secrets(definition)
        .into_iter()
        .filter(|secret| secret.environment_variable && secret.container_name == container_name)
        .collect()
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The secrets the revision `task` runs has the agent fetch for it
    /// ([`definition_secrets`]).
    ///
    /// Empty for a task whose revision this store no longer holds: a revision that is gone
    /// references nothing, so nothing is decided against it — the same reading the task role
    /// such a task runs under is resolved by.
    pub(super) fn launched_task_secrets(&self, task: &TaskRecord) -> Vec<ContainerSecret> {
        self.revision_of_arn(&task.task_definition_arn)
            .map(definition_secrets)
            .unwrap_or_default()
    }
}

/// The error class Secrets Manager refuses an unauthorized read with, which is the AWS
/// common `AccessDeniedException` — the class the agent's own account of a failed retrieval
/// names, and of a stream it was not allowed to create ([`super::log_driver_init`]).
pub(super) const ACCESS_DENIED_CLASS: &str = "AccessDeniedException";

/// The error class Secrets Manager answers a read of a secret it holds nothing for with
/// (`ResourceNotFoundException`, "Secrets Manager can't find the resource that you asked
/// for", its own model) — the class CloudWatch Logs answers a missing log group with too
/// ([`super::log_driver_init`]).
pub(super) const RESOURCE_NOT_FOUND_CLASS: &str = "ResourceNotFoundException";

/// How many attempts at the retrieval the stop's reason reports: the agent states how often
/// it retried the call it could not complete, and this emulator makes that call ONCE — the
/// answer it gets is the emulated service's own and does not change between attempts.
const RETRIEVAL_ATTEMPTS: usize = 1;

/// The `Task$stoppedReason` of a task whose containers could not be launched because an
/// execution resource could not be retrieved.
///
/// The error CLASS is the agent's `ResourceInitializationError`, which is what Amazon ECS
/// surfaces for a resource it could not fetch before starting a container, worded for the
/// Secrets Manager read (`asm`) the fetch was; `failure` is the answer that service gave,
/// which carries the authorization refusal or its own account of what it does not hold.
pub fn unable_to_retrieve_secret_message(failure: &str) -> String {
    unable_to_retrieve_resource_message(ASM_SECRET_RESOURCE, failure)
}

/// What the agent calls the resource it fetched from Secrets Manager: ONE secret's value,
/// retrieved from `asm`.
const ASM_SECRET_RESOURCE: &str = "secret from asm";

/// The `Task$stoppedReason` of a task whose containers could not be launched because the
/// execution resource `resource` could not be retrieved — the one wording of that stop, which
/// each store the agent fetches from fills with its own resource and its own failure
/// ([`unable_to_retrieve_secret_message`] for Secrets Manager,
/// [`super::parameter_store_secrets::unable_to_fetch_parameter_message`] for Parameter
/// Store).
///
/// The agent states how many times it retried the call it could not complete, which is the
/// same for either store ([`RETRIEVAL_ATTEMPTS`]).
pub fn unable_to_retrieve_resource_message(resource: &str, failure: &str) -> String {
    format!(
        "ResourceInitializationError: unable to pull secrets or registry auth: execution \
         resource retrieval failed: unable to retrieve {resource}: service call has been \
         retried {RETRIEVAL_ATTEMPTS} time(s): {failure}"
    )
}

/// The ARN of the SESSION Amazon ECS retrieves a task's execution resources in: it assumes
/// the execution role for the task, so the principal the retrieval is made by is an
/// assumed-role session of that role named after the task it is for
/// (`arn:<partition>:sts::<account>:assumed-role/<role name>/<task id>`).
///
/// `None` when `role_arn` is no IAM role ARN — there is no session to name for it.
pub fn execution_role_session_arn(role_arn: &str, task_id: &str) -> Option<String> {
    let parsed = ::service_common::arn::parse(role_arn)?;
    let role_name = parsed
        .resource
        .split('/')
        .next_back()
        .filter(|name| !name.is_empty())?;
    Some(format!(
        "arn:{}:sts::{}:assumed-role/{role_name}/{task_id}",
        parsed.partition, parsed.account
    ))
}

/// Why the execution resources of `launch` could not be retrieved — the `stoppedReason` of
/// the FIRST secret its execution role may not read, or that this account holds nothing for
/// — and `None` when every secret the revision references can be retrieved, or names a store
/// this module does not decide against.
///
/// Called with no guard of this service's store held: each verdict is the owning service's,
/// taken under that service's own lock ([`secret_retrieval::serve_secret_retrieval`]).
pub fn unretrievable_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    launch: &TaskLaunch,
) -> Option<String> {
    let task_id = launch
        .task_arn
        .rsplit('/')
        .next()
        .unwrap_or(launch.task_arn.as_str());
    let session_arn = launch
        .execution_role_arn
        .as_deref()
        .and_then(|role_arn| execution_role_session_arn(role_arn, task_id));
    let principal = launch
        .execution_role_arn
        .as_deref()
        .map(|role_arn| secret_retrieval::RetrievalPrincipal {
            role_arn,
            session_arn: session_arn.as_deref(),
        });
    launch.secrets.iter().find_map(|secret| {
        // Each reference is the OWNING store's to answer: a secret of Secrets Manager here,
        // and a parameter of Systems Manager through that service's own gate
        // ([`super::parameter_store_secrets`]). A reference naming neither store is not
        // decided at all.
        if let Some(reference) = SecretsManagerReference::parse(&secret.value_from) {
            return match secret_retrieval::serve_secret_retrieval(
                engine,
                &reference.region,
                &reference.secret_arn,
                principal,
            ) {
                Ok(()) => None,
                Err(secret_retrieval::RetrievalRefusal::NotAuthorized { message, .. }) => Some(
                    unable_to_retrieve_secret_message(&format!("{ACCESS_DENIED_CLASS}: {message}")),
                ),
                Err(secret_retrieval::RetrievalRefusal::NotFound { message }) => {
                    Some(unable_to_retrieve_secret_message(&format!(
                        "{RESOURCE_NOT_FOUND_CLASS}: {message}"
                    )))
                }
            };
        }
        let reference = ParameterStoreReference::parse(&secret.value_from, &secret.region)?;
        unretrievable_parameter(
            engine,
            &reference,
            launch.execution_role_arn.as_deref(),
            session_arn.as_deref(),
        )
    })
}

/// What a `Secret$valueFrom` naming a Secrets Manager secret references.
///
/// The form is the one the `secrets` documentation gives for that store:
/// `arn:aws:secretsmanager:<region>:<account>:secret:<secret-name>:<json-key>:\
/// <version-stage>:<version-id>`, where each of the three selectors after the secret's own
/// ARN may be left empty to select the default — the whole value, the current version. A
/// secret's name carries no colon, so the fields after the ARN are exactly those selectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretsManagerReference {
    /// The ARN of the secret itself: the reference with every selector taken off.
    pub secret_arn: String,
    /// The Region the secret lives in, read off its ARN — a secret is identified within one
    /// Region, so this is where the retrieval is addressed.
    pub region: String,
    /// The key of the JSON document held in the secret whose value is exposed, and `None`
    /// for a reference that exposes the whole value: "you can also specify a specific JSON
    /// key within the secret".
    pub json_key: Option<String>,
    /// The staging label the version is selected by, and `None` for the version Secrets
    /// Manager serves a read that names none.
    pub version_stage: Option<String>,
    /// The version id the version is selected by, and `None` for a reference naming none.
    pub version_id: Option<String>,
}

impl SecretsManagerReference {
    /// The reference `value_from` names when it addresses a Secrets Manager secret, and
    /// `None` for every other value — a Systems Manager parameter, or anything that is not
    /// an ARN of a secret at all.
    pub fn parse(value_from: &str) -> Option<Self> {
        let fields: Vec<&str> = value_from.split(':').collect();
        // `arn`, the partition, the vendor, the Region, the account, the `secret` resource
        // type and the secret's name — the six ARN fields with the type and the name as the
        // last of them.
        const NAME_FIELD: usize = 6;
        if fields.len() <= NAME_FIELD
            || fields[0] != "arn"
            || fields[2] != SECRETS_MANAGER_VENDOR
            || fields[5] != SECRET_RESOURCE_TYPE
            || fields[NAME_FIELD].is_empty()
        {
            return None;
        }
        let selector = |index: usize| {
            fields
                .get(index)
                .filter(|value| !value.is_empty())
                .map(|value| (*value).to_string())
        };
        Some(Self {
            secret_arn: fields[..=NAME_FIELD].join(":"),
            region: fields[3].to_string(),
            json_key: selector(NAME_FIELD + 1),
            version_stage: selector(NAME_FIELD + 2),
            version_id: selector(NAME_FIELD + 3),
        })
    }
}

/// The ARN vendor segment of a Secrets Manager secret, which is what tells a `valueFrom`
/// naming one from a `valueFrom` naming a Systems Manager parameter.
///
/// Also what names the Secrets Manager half of the credential stores an FSx for Windows File
/// Server volume may draw its credentials from
/// ([`super::fsx_volume_credentials::CREDENTIAL_STORE_VENDORS`]).
pub(super) const SECRETS_MANAGER_VENDOR: &str = "secretsmanager";

/// The resource type a secret's ARN names
/// (`arn:aws:secretsmanager:<region>:<account>:secret:<name>-<six characters>`).
const SECRET_RESOURCE_TYPE: &str = "secret";

/// The environment a container's program runs with once the values the agent fetches for it
/// are in place: `environment` with every `secrets` entry's value under the name that entry
/// spells.
///
/// `Err` when a secret the container takes could not be read at all, carrying the agent's own
/// account of what it could not retrieve — the same sentence the launch step that retrieves a
/// task's resources records ([`unable_to_retrieve_secret_message`],
/// [`unable_to_fetch_parameter_message`]), so one failure is worded once however it is met. The
/// container's program is then not started, because the agent starts no container whose secrets
/// it could not resolve, and a container that never ran reports no exit code; the TASK is
/// stopped with that account ([`super::container_runtime`]). A launch whose values could not be
/// read is normally stopped before this is reached ([`settle_secret_retrievals`]); what is left
/// for this to meet is a value that went away between that step and the start.
///
/// Each value is read through Secrets Manager's OWN `GetSecretValue` over the emulator's
/// in-process callback, with the version the reference selects, so what the container sees is
/// what a client reads back from that service. The value is never logged, and nothing of it
/// is kept in this service's store.
pub async fn fetched_environment(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    environment: &BTreeMap<String, String>,
    secrets: &[ContainerSecret],
) -> Result<BTreeMap<String, String>, String> {
    let mut resolved = environment.clone();
    for secret in secrets {
        // A reference this emulator resolves nothing for leaves the variable as the
        // container's own environment has it: the store it names is not one of the two these
        // values are read from, exactly as the launch decision does not decide against it.
        let value = if let Some(reference) = SecretsManagerReference::parse(&secret.value_from) {
            retrieved_value(callback, &reference)
                .await
                .map_err(|failure| unable_to_retrieve_secret_message(&failure))?
        } else if let Some(reference) =
            ParameterStoreReference::parse(&secret.value_from, &secret.region)
        {
            retrieved_parameter_value(callback, &reference)
                .await
                .map_err(|failure| unable_to_fetch_parameter_message(&failure))?
        } else {
            continue;
        };
        resolved.insert(secret.name.clone(), value);
    }
    Ok(resolved)
}

/// What ONE launched task's execution resources are RETRIEVED for: the task the verdict
/// belongs to, and the values its revision has the agent fetch before any of its containers
/// starts.
///
/// Collected from the stored tasks under this service's lock
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::launches_awaiting_secret_retrieval`])
/// and retrieved through the owning service's own API with no lock held, which is why the
/// values it needs are copied out rather than read from the record.
#[derive(Debug, Clone)]
pub struct SecretRetrieval {
    /// The task the retrieval is made for.
    pub task_arn: String,
    /// The values its revision has the agent fetch ([`definition_secrets`]).
    pub secrets: Vec<ContainerSecret>,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Every launch whose execution resources have not been RETRIEVED yet — one that is
    /// still on its way up, whose roles have been assumed and whose images have been fetched
    /// ([`TaskRecord::pull_started_at`]) without anything blocking the launch — with the
    /// values to retrieve for it; and MARK each as retrieved, so one launch retrieves them
    /// once however many passes run.
    ///
    /// The order is the step's: the retrieval is made as the execution role, so a launch
    /// whose roles Amazon ECS has not assumed has nothing to retrieve with, and one the
    /// authorization step has already refused ([`unretrievable_secret`]) is stopping for
    /// that refusal rather than for anything a value could add.
    pub(super) fn launches_awaiting_secret_retrieval(&mut self) -> Vec<SecretRetrieval> {
        let awaiting: Vec<String> = self
            .tasks
            .values()
            .filter(|task| {
                !task.secrets_retrieved
                    && task.launch_failure.is_none()
                    && task.launch_roles_assumed
                    && task.pull_started_at.is_some()
                    && task.desired_status == STATUS_RUNNING
                    && task.is_pending()
            })
            .map(|task| task.task_arn.clone())
            .collect();
        let mut retrievals = Vec::new();
        for task_arn in awaiting {
            let Some(task) = self.tasks.get(&task_arn).cloned() else {
                continue;
            };
            let secrets = self.launched_task_secrets(&task);
            if let Some(held) = self.tasks.get_mut(&task_arn) {
                held.secrets_retrieved = true;
                // A launch with nothing to retrieve has nothing to wait for, so the step is
                // ANSWERED the moment it is collected for one; every other launch's start
                // waits for the retrieval below to answer
                // ([`TaskRecord::secrets_retrieval_settled`]).
                held.secrets_retrieval_settled = secrets.is_empty();
            }
            if !secrets.is_empty() {
                retrievals.push(SecretRetrieval { task_arn, secrets });
            }
        }
        retrievals
    }

    /// Record why the execution resources of one launch could not be retrieved — the
    /// `stoppedReason` the stop the clock then owes carries ([`TaskRecord::fail_launch`]),
    /// which is the same stop a resource the authorization step refused earns
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::record_image_pulls`]).
    ///
    /// The retrieval has ANSWERED either way, which is what the task's own start was waiting
    /// for ([`TaskRecord::secrets_retrieval_settled`]): the step is one Amazon ECS takes
    /// before any container of the task is created, so the start it withheld is owed from
    /// here on — as the stop is for a launch this answer refused.
    ///
    /// Only a task that is still on its way UP takes that reason: one that has started has its
    /// containers already, and one that is stopping is on its way out either way.
    pub(super) fn record_secret_retrieval(&mut self, task_arn: &str, failure: Option<String>) {
        let Some(task) = self.tasks.get_mut(task_arn) else {
            return;
        };
        task.secrets_retrieval_settled = true;
        let Some(failure) = failure else {
            return;
        };
        if task.launch_failure.is_none()
            && task.desired_status == STATUS_RUNNING
            && task.is_pending()
        {
            task.launch_failure = Some(failure);
        }
    }

    /// The same answer, recorded for a launch whose retrieval is still OUTSTANDING.
    ///
    /// Test support: nothing serving a request calls this — the pass that makes the retrieval
    /// records its own answer ([`settle_secret_retrievals`]) — and it is hidden from the crate's
    /// docs so the state API does not advertise an answer nobody retrieved. It is here because
    /// the retrieval answers in microseconds in process, far inside the span a task's start is
    /// owed at, so the ORDER this rule is about — an answer that arrives after that instant — is
    /// not an order a test can wait for.
    #[doc(hidden)]
    pub fn answer_outstanding_secret_retrieval(&mut self, task_arn: &str, failure: Option<String>) {
        self.record_secret_retrieval(task_arn, failure);
    }
}

/// Retrieve the execution resources of every launch that is waiting for them, and record the
/// launch failure of each launch whose resources could not be produced.
///
/// Call it with NO guard of this store held, from a door that has just placed a task or from
/// the clock pump: it takes the lock itself to collect the launches
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::launches_awaiting_secret_retrieval`])
/// and the retrievals it starts are in-process tasks that outlive the call — the read is a
/// call to the service that HOLDS the value, which no store pass can make. With no async
/// runtime to start them on nothing is retrieved, and a container whose values cannot be read
/// starts no program either way ([`fetched_environment`]).
pub fn settle_secret_retrievals<Eng: Send + Sync + 'static>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    engine: &::std::sync::Arc<Eng>,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let retrievals = state.lock().launches_awaiting_secret_retrieval();
    for retrieval in retrievals {
        // The launch is WAITING for this answer ([`AwaitedRetrieval`]), so the answer is owed
        // whatever becomes of the work below.
        let awaited = AwaitedRetrieval {
            state: ::engine::ServiceState::clone(&state),
            task_arn: retrieval.task_arn.clone(),
            answered: false,
        };
        let callback = callback.clone();
        runtime.spawn(async move {
            let failure = unretrievable_secret_value(&callback, &retrieval.secrets).await;
            awaited.answer(failure);
        });
    }
}

/// The ANSWER one started retrieval owes the launch it was started for.
///
/// The task's own start waits for that answer ([`TaskRecord::secrets_retrieval_settled`]), so an
/// answer that never arrives is a task that never starts — and the work that produces it runs
/// outside the call that started it, where this emulator's own bounds, a panic or a runtime that
/// goes away can end it before it answers. The answer is therefore recorded from a guard rather
/// than from the work: a retrieval whose work ended without one reports NO failure, which is the
/// launch going on with the values the container's own start reads again
/// ([`fetched_environment`]) rather than a launch stopped for something nothing decided.
struct AwaitedRetrieval {
    /// The store the answer is recorded in.
    state: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
    /// The task it is owed for.
    task_arn: String,
    /// Whether it has been recorded already, which is what keeps the guard from recording a
    /// second one over it.
    answered: bool,
}

impl AwaitedRetrieval {
    /// Record `failure` as the answer: `None` where every value was produced.
    fn answer(mut self, failure: Option<String>) {
        self.answered = true;
        self.state
            .lock()
            .record_secret_retrieval(&self.task_arn, failure);
    }
}

impl Drop for AwaitedRetrieval {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        self.state.lock().record_secret_retrieval(&self.task_arn, None);
    }
}

/// Why the execution resources of a launch could not be RETRIEVED — the `stoppedReason` of
/// the first value of `secrets` the agent could not produce — and `None` when every one of
/// them was produced, or names a store this module does not retrieve from.
///
/// This is the second half of the agent's one resource-retrieval step: the first asks the
/// owning service whether the execution role may read the secret at all
/// ([`unretrievable_secret`]), and this reads the VALUE the reference selects. A reference
/// whose selector names no key of the document it retrieved resolves to nothing, so there is
/// nothing to expose to the container and the task is stopped before any container of it
/// starts, exactly as a refused read stops it.
///
/// Nothing of any value is kept or logged: what is answered is the agent's account of the
/// failure, which names the secret and the selector and never what was retrieved.
pub async fn unretrievable_secret_value(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    secrets: &[ContainerSecret],
) -> Option<String> {
    for secret in secrets {
        if let Some(reference) = SecretsManagerReference::parse(&secret.value_from) {
            if let Err(failure) = retrieved_value(callback, &reference).await {
                return Some(unable_to_retrieve_secret_message(&failure));
            }
        } else if let Some(reference) =
            ParameterStoreReference::parse(&secret.value_from, &secret.region)
        {
            if let Err(failure) = retrieved_parameter_value(callback, &reference).await {
                return Some(unable_to_fetch_parameter_message(&failure));
            }
        }
    }
    None
}

/// The value `reference` exposes: the secret's string value, or the value of the JSON key
/// the reference selects within it.
///
/// `Err` carries the agent's account of why there was no value to expose — the retrieval the
/// owning service refused, a value that is no JSON document when the reference selects a key
/// within one, or a key that document does not state — which is what the `stoppedReason` of
/// the task it was retrieved for reports ([`unable_to_retrieve_secret_message`]).
async fn retrieved_value(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    reference: &SecretsManagerReference,
) -> Result<String, String> {
    let mut request = secrets_manager_client(callback, &reference.region)
        .get_secret_value()
        .secret_id(&reference.secret_arn);
    if let Some(stage) = &reference.version_stage {
        request = request.version_stage(stage);
    }
    if let Some(version_id) = &reference.version_id {
        request = request.version_id(version_id);
    }
    let answer = match request.send().await {
        Ok(answer) => answer,
        Err(error) => {
            // Visible to an operator: this is why the container was not started. The
            // reference is named; nothing of any value is.
            ::tracing::warn!(
                secret_arn = %reference.secret_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a secret a container takes could not be retrieved, so its program is not run"
            );
            // The refusal the owning service answered, in the shape every other relayed
            // refusal of this module carries: the error class it named, then its sentence.
            let class = error
                .code()
                .unwrap_or(RESOURCE_NOT_FOUND_CLASS)
                .to_string();
            let message = error
                .message()
                .map(ToString::to_string)
                .unwrap_or_else(|| SECRET_HOLDS_NO_VALUE.to_string());
            return Err(format!("{class}: {message}"));
        }
    };
    let Some(held) = answer.secret_string() else {
        return Err(no_string_value_message(&reference.secret_arn));
    };
    exposed_value(held, reference.json_key.as_deref(), &reference.secret_arn)
}

/// What a reference EXPOSES out of the string value `secret_arn` holds: the whole value where
/// the reference selects no JSON key, and the value that one key states where it selects one.
///
/// "You can also specify a specific JSON key within the secret": a selected key is read out of
/// the key/value document a secret of that shape holds, and the key's own value is what the
/// container is given — a value that is no such document states no key, and a document that
/// states no such key states no value for it. A value that is not a document of keys at all —
/// text that is no JSON, or JSON that is not an object — is the FORMER: there is no key in it
/// for any selector to name, whichever key the reference writes. A reference selecting NO key
/// exposes the value as it is held, whatever its form, because nothing is read out of it.
///
/// `Err` carries the agent's account of why there was no value to expose, which is what the
/// `stoppedReason` of the task it was retrieved for reports.
fn exposed_value(held: &str, json_key: Option<&str>, secret_arn: &str) -> Result<String, String> {
    let Some(json_key) = json_key else {
        return Ok(held.to_string());
    };
    let document: ::serde_json::Map<String, ::serde_json::Value> =
        ::serde_json::from_str(held).map_err(|_| invalid_json_message(secret_arn))?;
    let selected = document
        .get(json_key)
        .ok_or_else(|| json_key_not_found_message(json_key, secret_arn))?;
    Ok(match selected {
        // A string field is exposed as its characters; every other JSON value as the text
        // the document writes it with.
        ::serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    })
}

/// What a refusal that carries no sentence of its own says about the value: there was none to
/// retrieve.
const SECRET_HOLDS_NO_VALUE: &str = "there is no value to retrieve for this secret";

/// The agent's account of a secret whose retrieved value is not the JSON document of keys the
/// reference reads one out of — text that is no JSON at all, or JSON that states no keys
/// because it is not an object — worded as the agent words it for the value it could not read a
/// key from.
fn invalid_json_message(secret_arn: &str) -> String {
    format!("Invalid JSON format for secret {secret_arn}")
}

/// The agent's account of a reference whose JSON key the retrieved document does not state:
/// there is no value for the variable the entry spells, so no container of the task starts.
fn json_key_not_found_message(json_key: &str, secret_arn: &str) -> String {
    format!("json key {json_key} not found in secret: {secret_arn}")
}

/// The agent's account of a reference naming a secret that holds no STRING value — a secret
/// whose value was stored as binary holds nothing the environment of a container can be given
/// as text.
fn no_string_value_message(secret_arn: &str) -> String {
    format!("secret {secret_arn} holds no string value")
}

/// A Secrets Manager client over the in-process callback into this same emulator.
///
/// The callback is the framework's documented seam for calling another emulated service: it
/// routes in process, so no socket is opened and no name is resolved. The configuration is
/// the one every callback client in this workspace uses (see
/// [`super::container_logs`]): nothing to retry, time out or watch for a stalled stream,
/// because the transport is in process, and the credentials the callback hands over are the
/// emulator's own — WHICH role may read the secret is decided ahead of the retrieval, against
/// that role's own documents ([`unretrievable_secret`]).
///
/// `region` is ADDRESSING for that transport rather than a host anything connects to: it is
/// the Region the secret's own ARN names, which is the Region that holds it.
fn secrets_manager_client(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    let config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_secretsmanager::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `valueFrom` naming a Secrets Manager secret parses into the secret's own ARN
    /// and the selectors written after it; every other value names no secret of that store.
    #[test]
    fn a_value_from_parses_into_the_secret_and_its_selectors() {
        let arn = "arn:aws:secretsmanager:us-west-2:000000000000:secret:injected-AbCdEf";
        // (case, valueFrom, the reference it names)
        let rows: &[(&str, String, Option<SecretsManagerReference>)] = &[
            (
                "the secret's own ARN",
                arn.to_string(),
                Some(SecretsManagerReference {
                    secret_arn: arn.to_string(),
                    region: "us-west-2".to_string(),
                    json_key: None,
                    version_stage: None,
                    version_id: None,
                }),
            ),
            (
                "a JSON key within it",
                format!("{arn}:password"),
                Some(SecretsManagerReference {
                    secret_arn: arn.to_string(),
                    region: "us-west-2".to_string(),
                    json_key: Some("password".to_string()),
                    version_stage: None,
                    version_id: None,
                }),
            ),
            (
                "a staging label with no JSON key",
                format!("{arn}::AWSPREVIOUS"),
                Some(SecretsManagerReference {
                    secret_arn: arn.to_string(),
                    region: "us-west-2".to_string(),
                    json_key: None,
                    version_stage: Some("AWSPREVIOUS".to_string()),
                    version_id: None,
                }),
            ),
            (
                "every selector at once",
                format!("{arn}:password:AWSCURRENT:v1"),
                Some(SecretsManagerReference {
                    secret_arn: arn.to_string(),
                    region: "us-west-2".to_string(),
                    json_key: Some("password".to_string()),
                    version_stage: Some("AWSCURRENT".to_string()),
                    version_id: Some("v1".to_string()),
                }),
            ),
            (
                "a Systems Manager parameter",
                "arn:aws:ssm:us-west-2:000000000000:parameter/injected".to_string(),
                None,
            ),
            ("a bare parameter name", "/injected".to_string(), None),
            (
                "an ARN of another resource type of the same service",
                "arn:aws:secretsmanager:us-west-2:000000000000:other:injected".to_string(),
                None,
            ),
            (
                "an ARN naming no secret",
                "arn:aws:secretsmanager:us-west-2:000000000000:secret:".to_string(),
                None,
            ),
        ];
        for (case, value_from, expected) in rows {
            let actual = SecretsManagerReference::parse(value_from);
            assert_eq!(
                actual.as_ref(),
                expected.as_ref(),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the selectors a `valueFrom` writes after a secret's own ARN —
    /// `<secret-arn>:<json-key>:<version-stage>:<version-id>` — are POSITIONAL, so a position
    /// left EMPTY selects that position's default, whatever is written in the positions beside
    /// it: the whole value for the key position ("you can also specify a specific JSON key
    /// within the secret"), and the version a read naming none is served for the two version
    /// positions. A reference whose key position names a key therefore selects exactly that
    /// key's value however many of the positions after it are written out empty, and one whose
    /// key position is itself empty exposes the whole value however many are.
    #[test]
    fn an_empty_selector_position_selects_that_positions_default() {
        let document =
            ::serde_json::json!({ "USERNAME": "admin", "PASSWORD": "s3cret" }).to_string();
        let rows = &[
            SelectorRow {
                case: "the json key alone, with no position written after it",
                written: ":PASSWORD",
                json_key: Some("PASSWORD"),
                version_stage: None,
                version_id: None,
                exposed: Some("s3cret"),
            },
            SelectorRow {
                case: "the json key with both version positions written out empty",
                written: ":PASSWORD::",
                json_key: Some("PASSWORD"),
                version_stage: None,
                version_id: None,
                exposed: Some("s3cret"),
            },
            SelectorRow {
                case: "another key of the same document, written with that same form",
                written: ":USERNAME::",
                json_key: Some("USERNAME"),
                version_stage: None,
                version_id: None,
                exposed: Some("admin"),
            },
            SelectorRow {
                case: "the json key with one empty position after it",
                written: ":PASSWORD:",
                json_key: Some("PASSWORD"),
                version_stage: None,
                version_id: None,
                exposed: Some("s3cret"),
            },
            SelectorRow {
                case: "the json key beside a staging label, the version id left empty",
                written: ":PASSWORD:AWSCURRENT:",
                json_key: Some("PASSWORD"),
                version_stage: Some("AWSCURRENT"),
                version_id: None,
                exposed: Some("s3cret"),
            },
            SelectorRow {
                case: "the json key beside a version id, the staging label left empty",
                written: ":PASSWORD::0a1b2c3d",
                json_key: Some("PASSWORD"),
                version_stage: None,
                version_id: Some("0a1b2c3d"),
                exposed: Some("s3cret"),
            },
            SelectorRow {
                case: "a version id alone, the key and the staging label left empty",
                written: ":::0a1b2c3d",
                json_key: None,
                version_stage: None,
                version_id: Some("0a1b2c3d"),
                exposed: None,
            },
            SelectorRow {
                case: "a staging label alone, the key and the version id left empty",
                written: "::AWSPREVIOUS:",
                json_key: None,
                version_stage: Some("AWSPREVIOUS"),
                version_id: None,
                exposed: None,
            },
            SelectorRow {
                case: "every position left empty",
                written: ":::",
                json_key: None,
                version_stage: None,
                version_id: None,
                exposed: None,
            },
            SelectorRow {
                case: "one empty position after the ARN",
                written: ":",
                json_key: None,
                version_stage: None,
                version_id: None,
                exposed: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let value_from = format!("{SECRET}{}", row.written);
            let Some(reference) = SecretsManagerReference::parse(&value_from) else {
                panic!("case {case:?}: expected {value_from:?} to name a secret, it named none");
            };
            assert_eq!(
                reference.secret_arn, SECRET,
                "case {case:?}: expected the secret {SECRET:?}, got {:?}",
                reference.secret_arn
            );
            let selectors = (
                reference.json_key.as_deref(),
                reference.version_stage.as_deref(),
                reference.version_id.as_deref(),
            );
            let expected = (row.json_key, row.version_stage, row.version_id);
            assert_eq!(
                selectors, expected,
                "case {case:?}: expected {expected:?}, got {selectors:?}"
            );
            // A key position left empty exposes the whole document the secret holds, which is
            // what the bare reference beside such a selector gives its own variable.
            let expected_value = row.exposed.unwrap_or(document.as_str());
            let selected = exposed_value(&document, reference.json_key.as_deref(), SECRET);
            let actual: Result<&str, &str> = selected.as_deref().map_err(String::as_str);
            assert_eq!(
                actual,
                Ok(expected_value),
                "case {case:?}: expected {expected_value:?}, got {actual:?}"
            );
        }
    }

    /// One row of [`an_empty_selector_position_selects_that_positions_default`]: what a
    /// `valueFrom` writes after the secret's own ARN, the three selectors that names, and the
    /// value such a reference exposes out of that test's document.
    struct SelectorRow {
        /// What the row is, named by every assertion it makes.
        case: &'static str,
        /// The selector text written after the ARN, leading separator and all.
        written: &'static str,
        /// The key position it names, and `None` where that position is empty.
        json_key: Option<&'static str>,
        /// The staging-label position it names, and `None` where that position is empty.
        version_stage: Option<&'static str>,
        /// The version-id position it names, and `None` where that position is empty.
        version_id: Option<&'static str>,
        /// The value the reference exposes, and `None` for the whole document — what a
        /// reference whose key position is empty exposes, whatever it writes after it.
        exposed: Option<&'static str>,
    }

    /// RULE: the principal a retrieval is made by is an assumed-role session of the
    /// execution role, named after the task it is made for.
    #[test]
    fn the_retrieval_principal_is_a_session_of_the_execution_role() {
        // (case, the role ARN, the session ARN it names for task `t-1`)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a role of this account",
                "arn:aws:iam::000000000000:role/exec",
                Some("arn:aws:sts::000000000000:assumed-role/exec/t-1"),
            ),
            (
                "a role under a path",
                "arn:aws:iam::000000000000:role/team/exec",
                Some("arn:aws:sts::000000000000:assumed-role/exec/t-1"),
            ),
            (
                "a role of another partition",
                "arn:aws-us-gov:iam::000000000000:role/exec",
                Some("arn:aws-us-gov:sts::000000000000:assumed-role/exec/t-1"),
            ),
            ("a bare role name", "exec", None),
        ];
        for (case, role_arn, expected) in rows {
            let actual = execution_role_session_arn(role_arn, "t-1");
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The secret every row below reads a value out of: the selectors a `valueFrom` writes
    /// after this ARN are what decide what is exposed, never the secret itself.
    const SECRET: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:injected-AbCdEf";

    /// RULE: a reference selecting a JSON key exposes exactly the value that ONE key states in
    /// the document the secret holds, and a reference selecting none exposes the value as it is
    /// held, whatever form it takes — so two references to the same secret, one with the
    /// selector and one without, expose different values at once.
    ///
    /// Asserted in two halves against the same rule: a table over one document, which fixes the
    /// document and varies the key selected out of it, and then the same assertions over
    /// documents DRAWN with the generator ([`drawn_documents`]), which vary the document as
    /// well — which keys it states at all against which key the selector names.
    #[test]
    fn a_selected_json_key_exposes_only_that_keys_value() {
        let document = ::serde_json::json!({
            "USERNAME": "admin",
            "PASSWORD": "s3cret",
            "ENDPOINT": "db.internal:5432",
            "EMPTY": "",
            "PORT": 5432,
            "RATIO": 1.5,
            "ENABLED": true,
            "ABSENT": ::serde_json::Value::Null,
            "NESTED": { "inner": "deep" },
            "LIST": ["a", "b"],
            "db.password": "dotted",
            "ключ": "значение",
            "QUOTED": "a \"quoted\" line\nnext \\ back",
        })
        .to_string();
        // (case, the value the secret holds, the key the reference selects, what is exposed)
        let rows: &[(&str, String, Option<&str>, String)] = &[
            (
                "no key selected over a document of keys",
                document.clone(),
                None,
                document.clone(),
            ),
            (
                "no key selected over a value that is no document",
                "a plain pass phrase".to_string(),
                None,
                "a plain pass phrase".to_string(),
            ),
            (
                "the first key the document states",
                document.clone(),
                Some("USERNAME"),
                "admin".to_string(),
            ),
            (
                "the last key the document states",
                document.clone(),
                Some("QUOTED"),
                "a \"quoted\" line\nnext \\ back".to_string(),
            ),
            (
                "the only key of a one-key document",
                ::serde_json::json!({ "ONLY": "alone" }).to_string(),
                Some("ONLY"),
                "alone".to_string(),
            ),
            (
                "a key whose value states the empty string",
                document.clone(),
                Some("EMPTY"),
                String::new(),
            ),
            (
                "a key whose value is a whole number",
                document.clone(),
                Some("PORT"),
                "5432".to_string(),
            ),
            (
                "a key whose value is a fractional number",
                document.clone(),
                Some("RATIO"),
                "1.5".to_string(),
            ),
            (
                "a key whose value is a boolean",
                document.clone(),
                Some("ENABLED"),
                "true".to_string(),
            ),
            (
                "a key whose value is JSON null",
                document.clone(),
                Some("ABSENT"),
                "null".to_string(),
            ),
            (
                "a key whose value is a nested object",
                document.clone(),
                Some("NESTED"),
                "{\"inner\":\"deep\"}".to_string(),
            ),
            (
                "a key whose value is an array",
                document.clone(),
                Some("LIST"),
                "[\"a\",\"b\"]".to_string(),
            ),
            (
                "a key whose value itself carries a colon",
                document.clone(),
                Some("ENDPOINT"),
                "db.internal:5432".to_string(),
            ),
            (
                "a key whose name is written with a dot",
                document.clone(),
                Some("db.password"),
                "dotted".to_string(),
            ),
            (
                "a key written in another script",
                document.clone(),
                Some("ключ"),
                "значение".to_string(),
            ),
            (
                "a document written with whitespace around it",
                format!("  {}  ", ::serde_json::json!({ "K": "v" })),
                Some("K"),
                "v".to_string(),
            ),
        ];
        for (case, held, json_key, expected) in rows {
            let exposed = exposed_value(held, *json_key, SECRET);
            let actual: Result<&str, &str> = exposed.as_deref().map_err(String::as_str);
            assert_eq!(
                actual,
                Ok(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // The differential itself: the selector exposes strictly less than the whole document,
        // which is what a container comparing the two lengths observes.
        let whole = exposed_value(&document, None, SECRET).expect("the whole value");
        let selected = exposed_value(&document, Some("PASSWORD"), SECRET).expect("one key");
        assert!(
            selected.len() < whole.len() && whole.contains(&selected),
            "case \"the selected key against the whole document\": expected a value shorter \
             than, and stated by, the document, got {selected:?} against {whole:?}"
        );

        // The same rule over documents DRAWN rather than tabulated, asserted here so there is
        // ONE place the selection rule is pinned. The rows above fix one document and vary the
        // key selected out of it; these vary the DOCUMENT as well — which of the pool's keys it
        // states at all, from none of them through every one, against which key the selector
        // names, drawn independently — so the two are asserted against each other over
        // combinations a table cannot enumerate, including the selector that names a key the
        // drawn document happens not to state.
        let pool = drawn_key_pool();
        for (case_index, (stated, selected)) in drawn_documents(pool.len()).into_iter().enumerate()
        {
            let case = format!(
                "seed {DRAWN_DOCUMENT_SEED:?} case {case_index} (stated {stated:?}, selected \
                 {selected})"
            );
            let mut drawn = ::serde_json::Map::new();
            for index in &stated {
                let (key, value, _) = &pool[*index];
                drawn.insert((*key).to_string(), value.clone());
            }
            let held = ::serde_json::Value::Object(drawn).to_string();

            // The bare reference carried beside the selecting one: the whole document, as held.
            let whole = exposed_value(&held, None, SECRET);
            let whole_actual: Result<&str, &str> = whole.as_deref().map_err(String::as_str);
            assert_eq!(
                whole_actual,
                Ok(held.as_str()),
                "case {case}: expected the whole document {held:?}, got {whole_actual:?}"
            );

            let (key, _, expected) = &pool[selected];
            let exposed = exposed_value(&held, Some(key), SECRET);
            let actual: Result<&str, &str> = exposed.as_deref().map_err(String::as_str);
            if stated.contains(&selected) {
                assert_eq!(
                    actual,
                    Ok(*expected),
                    "case {case}: expected the value key {key:?} states, {expected:?}, got \
                     {actual:?}"
                );
                // The differential itself, over a drawn document: what the selector gives the
                // container is strictly shorter than what the bare reference gives it.
                assert!(
                    expected.len() < held.len(),
                    "case {case}: expected the selected value to be shorter than the whole \
                     document, got {} against {}",
                    expected.len(),
                    held.len()
                );
            } else {
                let refusal = format!("json key {key} not found in secret: {SECRET}");
                assert_eq!(
                    actual,
                    Err(refusal.as_str()),
                    "case {case}: expected {refusal:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE: a selector that names no value of the retrieved document produces none — a key the
    /// document does not state, and a value no key could be read out of at all — and the account
    /// it answers with names which of the two it was, the key and the secret it was selected out
    /// of.
    #[test]
    fn a_selector_naming_no_value_produces_none() {
        let stated = ::serde_json::json!({
            "PASSWORD": "s3cret",
            "NESTED": { "PASSWORD": "inner" },
        })
        .to_string();
        // (case, the value the secret holds, the key the reference selects, the account it earns)
        let rows: &[(&str, String, &str, String)] = &[
            (
                "a key the document does not state",
                stated.clone(),
                "NO_SUCH_KEY_IN_THIS_SECRET",
                format!("json key NO_SUCH_KEY_IN_THIS_SECRET not found in secret: {SECRET}"),
            ),
            (
                "a key differing from a stated one only in letter case",
                stated.clone(),
                "password",
                format!("json key password not found in secret: {SECRET}"),
            ),
            (
                "a key stated only inside another key's object",
                stated.clone(),
                "inner",
                format!("json key inner not found in secret: {SECRET}"),
            ),
            (
                "a document stating no keys at all",
                "{}".to_string(),
                "PASSWORD",
                format!("json key PASSWORD not found in secret: {SECRET}"),
            ),
            (
                "text that is no JSON at all",
                "a plain pass phrase".to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "a JSON array",
                ::serde_json::json!(["PASSWORD", "s3cret"]).to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "a bare JSON string",
                ::serde_json::json!("s3cret").to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "a JSON number",
                "5432".to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "a JSON boolean",
                "true".to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "JSON null",
                "null".to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
            (
                "a document that was truncated",
                "{\"PASSWORD\": \"s3cret\"".to_string(),
                "PASSWORD",
                format!("Invalid JSON format for secret {SECRET}"),
            ),
        ];
        for (case, held, json_key, expected) in rows {
            let exposed = exposed_value(held, Some(json_key), SECRET);
            let actual: Result<&str, &str> = exposed.as_deref().map_err(String::as_str);
            assert_eq!(
                actual,
                Err(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of
    /// [`the_stop_of_a_task_whose_secret_could_not_be_retrieved_names_the_retrieval`]: the
    /// secret a reference names, the value it holds, the key the reference selects, and the
    /// account the retrieval answers with — `None` where the reference resolves, which earns no
    /// stop at all.
    struct RetrievalRow {
        /// What the row is, named by every assertion it makes.
        case: &'static str,
        /// The secret the reference names, which the account names it by.
        secret_arn: &'static str,
        /// The string value that secret holds.
        held: &'static str,
        /// The JSON key the reference's selector names.
        json_key: &'static str,
        /// The failure the retrieval answers with, or `None` where there is none.
        failure: Option<&'static str>,
        /// What the reference exposes where it resolves: the value that one key states.
        exposed: &'static str,
    }

    /// RULE: a task whose containers could not be created because an execution resource could
    /// not be retrieved is stopped with the agent's `ResourceInitializationError` for that
    /// retrieval — the step it failed at, the store it read from and how often the call was
    /// retried — carrying the account the store that OWNS the resource gave, so every variable
    /// part of the reason (the secret, the key, the form the retrieved value took) comes from
    /// the reference and the retrieved value and none of it from the wording; a reference that
    /// resolves earns no such reason at all.
    #[test]
    fn the_stop_of_a_task_whose_secret_could_not_be_retrieved_names_the_retrieval() {
        // The fixed text the agent words this stop with, written out here rather than read off
        // the implementation, so a change to either is a failing case.
        const AGENT_WORDING: &str = "ResourceInitializationError: unable to pull secrets or \
                                     registry auth: execution resource retrieval failed: unable \
                                     to retrieve secret from asm: service call has been retried \
                                     1 time(s): ";
        // A second secret, of another Region and another account: the reason names whichever
        // secret the reference does.
        const OTHER_SECRET: &str =
            "arn:aws:secretsmanager:eu-west-1:123456789012:secret:other-ZyXwVu";
        let rows = &[
            RetrievalRow {
                case: "a json key the retrieved document does not state",
                secret_arn: SECRET,
                held: "{\"USERNAME\":\"admin\"}",
                json_key: "PASSWORD",
                failure: Some("json key PASSWORD not found in secret: \
                               arn:aws:secretsmanager:us-west-2:000000000000:secret:injected-AbCdEf"),
                exposed: "",
            },
            RetrievalRow {
                case: "another key, absent from another secret's document",
                secret_arn: OTHER_SECRET,
                held: "{\"PASSWORD\":\"s3cret\"}",
                json_key: "API_TOKEN",
                failure: Some("json key API_TOKEN not found in secret: \
                               arn:aws:secretsmanager:eu-west-1:123456789012:secret:other-ZyXwVu"),
                exposed: "",
            },
            RetrievalRow {
                case: "a retrieved value that is no document of keys at all",
                secret_arn: OTHER_SECRET,
                held: "a plain pass phrase",
                json_key: "PASSWORD",
                failure: Some(
                    "Invalid JSON format for secret \
                     arn:aws:secretsmanager:eu-west-1:123456789012:secret:other-ZyXwVu",
                ),
                exposed: "",
            },
            RetrievalRow {
                case: "a json key the retrieved document does state",
                secret_arn: SECRET,
                held: "{\"PASSWORD\":\"s3cret\"}",
                json_key: "PASSWORD",
                failure: None,
                exposed: "s3cret",
            },
        ];
        for row in rows {
            let case = row.case;
            let exposed = exposed_value(row.held, Some(row.json_key), row.secret_arn);
            match (exposed, row.failure) {
                (Ok(value), None) => assert_eq!(
                    value, row.exposed,
                    "case {case:?}: expected the selected key's own value {:?}, got {value:?}",
                    row.exposed
                ),
                (Ok(value), Some(failure)) => panic!(
                    "case {case:?}: expected the retrieval to fail with {failure:?}, it exposed \
                     {value:?}"
                ),
                (Err(failure), None) => panic!(
                    "case {case:?}: expected the retrieval to resolve, it failed with {failure:?}"
                ),
                (Err(failure), Some(expected_failure)) => {
                    assert_eq!(
                        failure, expected_failure,
                        "case {case:?}: expected the store's account {expected_failure:?}, got \
                         {failure:?}"
                    );
                    let reason = unable_to_retrieve_secret_message(&failure);
                    let expected = format!("{AGENT_WORDING}{expected_failure}");
                    assert_eq!(
                        reason, expected,
                        "case {case:?}: expected the stop to report {expected:?}, got {reason:?}"
                    );
                }
            }
        }
    }

    /// The 32-byte seed the drawn half of
    /// [`a_selected_json_key_exposes_only_that_keys_value`] is generated from, written out by
    /// every drawn case so a failing one names the sequence it came from and can be drawn again
    /// exactly.
    const DRAWN_DOCUMENT_SEED: &str = "ecs-secret-json-key-selection!!!";

    /// The generator's seed is 32 bytes, so a seed of any other length fails the BUILD rather
    /// than one case of one test.
    const _: () = assert!(DRAWN_DOCUMENT_SEED.len() == 32);

    /// How many documents are drawn. Bounded, so the cost of the test is fixed: the generator
    /// runs in this process, reads nothing and writes nothing anywhere.
    const DRAWN_DOCUMENTS: usize = 64;

    /// The keys a drawn document may state: the key, the value it states, and the text a
    /// reference selecting that key exposes — written out per row rather than computed, so an
    /// implementation exposing the wrong text cannot make a case pass.
    ///
    /// The pool spans what the rule generalises over: the FORM of the key's own name (one word,
    /// a name written with a dot, a name differing from another of the pool only in letter case,
    /// a name in another script) and the TYPE and shape of the value it states (text, text
    /// carrying the separator a `valueFrom` writes its selectors with, the empty string, a
    /// number, a boolean, JSON null, a nested object, an array).
    fn drawn_key_pool() -> Vec<(&'static str, ::serde_json::Value, &'static str)> {
        vec![
            ("USERNAME", ::serde_json::json!("admin"), "admin"),
            ("PASSWORD", ::serde_json::json!("s3cret"), "s3cret"),
            // Only the case differs from the key above: a different key.
            ("password", ::serde_json::json!("lower case"), "lower case"),
            ("db.password", ::serde_json::json!("dotted"), "dotted"),
            ("ключ", ::serde_json::json!("значение"), "значение"),
            (
                "ENDPOINT",
                ::serde_json::json!("db.internal:5432"),
                "db.internal:5432",
            ),
            ("EMPTY", ::serde_json::json!(""), ""),
            ("PORT", ::serde_json::json!(5432), "5432"),
            ("ENABLED", ::serde_json::json!(true), "true"),
            ("ABSENT", ::serde_json::Value::Null, "null"),
            (
                "NESTED",
                ::serde_json::json!({ "inner": "deep" }),
                "{\"inner\":\"deep\"}",
            ),
            ("LIST", ::serde_json::json!(["a", "b"]), "[\"a\",\"b\"]"),
        ]
    }

    /// The drawn cases: for each one, WHICH keys of the pool the retrieved document states and
    /// WHICH key the reference's selector names. The two are drawn INDEPENDENTLY, so a case's
    /// selector names a key the document states or one it does not, at any position of it, and
    /// the stated set spans the document that states no key at all through one stating every
    /// key of the pool. Nothing is persisted: a case is a pair of plain indices.
    fn drawn_documents(pool_size: usize) -> Vec<(Vec<usize>, usize)> {
        use ::proptest::strategy::{Strategy, ValueTree};
        use ::proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

        let mut runner = TestRunner::new_with_rng(
            Config {
                // The count is the caller's, which draws one value tree per case; what this
                // configuration contributes is that no failing case is written to disk.
                failure_persistence: None,
                ..Config::default()
            },
            TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_DOCUMENT_SEED.as_bytes()),
        );
        let indices: Vec<usize> = (0..pool_size).collect();
        let strategy = (
            ::proptest::sample::subsequence(indices.clone(), 0..=indices.len()),
            ::proptest::sample::select(indices),
        );
        (0..DRAWN_DOCUMENTS)
            .map(|case| {
                strategy
                    .new_tree(&mut runner)
                    .unwrap_or_else(|error| {
                        panic!(
                            "seed {DRAWN_DOCUMENT_SEED:?}: case {case} could not be drawn: {error}"
                        )
                    })
                    .current()
            })
            .collect()
    }
}
