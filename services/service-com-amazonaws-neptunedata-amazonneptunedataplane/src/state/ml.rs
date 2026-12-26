// SPDX-License-Identifier: CC0-1.0

//! The Neptune ML resources this engine holds, and what the ML endpoints answer from them.
//!
//! Neptune ML is a chain of resources: a data-processing job prepares the graph's data, a
//! model-training job trains a model from that, a model-transform job produces model
//! artifacts, and an inference endpoint SERVES the model one of those jobs produced. The
//! chain is what the endpoint operations are decided from: an id that names no resource
//! this engine holds cannot be served, so the operation that was handed it is refused with
//! the modelled `MLResourceNotFoundException` rather than answered.
//!
//! Each registry below is written by the operation that MINTS its resource and read by the
//! ones that report on it. [`MlRegistry::endpoints`] is written by `CreateMLEndpoint` and
//! read by `GetMLEndpoint`; the job registries are read here and written by the
//! `StartML*Job` operations, each of which has its own stub item — so an endpoint can only
//! be created for a job this engine really holds, which is exactly the lookup the 404 above
//! comes from.
//!
//! A per-id job endpoint resolves its id in the registry of the job KIND its route names:
//! `GetMLDataProcessingJob` and `CancelMLDataProcessingJob` in
//! [`MlRegistry::data_processing_jobs`], the model-training pair in
//! [`MlRegistry::model_training_jobs`] and the model-transform pair in
//! [`MlRegistry::model_transform_jobs`]. A GET reports the record that registry holds, and a
//! cancel stops the job it holds: the record remembers WHEN the stop it started falls due
//! ([`MlJobCancellation`]), so a job a cancel has just stopped is reported as stopping and
//! becomes stopped when that span has passed, with nothing sleeping for it.
//!
//! A LIST reports its own registry the same way: `ListMLDataProcessingJobs` answers
//! from [`MlRegistry::data_processing_jobs`], `ListMLModelTrainingJobs` from
//! [`MlRegistry::model_training_jobs`], `ListMLModelTransformJobs` from
//! [`MlRegistry::model_transform_jobs`] and `ListMLEndpoints` from
//! [`MlRegistry::endpoints`], all four through [`newest_first_ids`], so the page a client
//! reads holds exactly the ids this engine has for that kind of resource, and an engine
//! that holds none lists none. All four take the same `maxItems` page and the same
//! `neptuneIamRoleArn`, so what a page one of them can serve is decided ONCE, in
//! [`ml_list_page_limit`].

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ops::types::{
    ConstraintViolationException, InvalidParameterException, MLResourceNotFoundException,
    MissingParameterException, MlConfigDefinition, MlResourceDefinition,
    PreconditionsFailedException,
};

/// What Neptune answers a request naming a machine-learning resource it does not hold.
///
/// RECORDED BEHAVIOUR: the message is wholly fixed text with no variable part — the
/// refusal names no id, so the id a caller sent is not echoed back to it.
pub const ML_RESOURCE_NOT_FOUND_MESSAGE: &str =
    "Invalid ID provided. Please check whether a resource with the given ID exists.";

/// The `MLResourceNotFoundException` payload for an id that names no ML resource this
/// engine holds; the error CLASS a client branches on is written from the shape's own name
/// (see `crate::ops::types::error_message_wire`).
pub fn ml_resource_not_found() -> MLResourceNotFoundException {
    MLResourceNotFoundException {
        detailed_message: ML_RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        request_id: super::new_request_id(),
    }
}

/// How many inference endpoints this engine holds.
///
/// Every create is a caller-driven write to the registry, so the registry has a ceiling:
/// one that is reached is refused rather than letting a stream of creates grow this
/// engine's memory without end. The same ceiling as the graph's own bounds elsewhere in
/// this crate — a number an emulated cluster will not meet in use, and a bound either way.
pub const MAX_ML_ENDPOINTS: usize = 64;

/// The `ConstraintViolationException` payload for a create this engine has no room for:
/// the registry already holds [`MAX_ML_ENDPOINTS`] endpoints.
pub fn ml_endpoint_limit() -> ConstraintViolationException {
    ConstraintViolationException {
        detailed_message: format!("This engine holds at most {MAX_ML_ENDPOINTS} inference endpoints"),
        request_id: super::new_request_id(),
    }
}

/// The `PreconditionsFailedException` payload for an endpoint asked to serve the model of a
/// job that has not finished: there is no model to serve yet, so the message names the job
/// and the state it is in.
pub fn ml_job_not_completed(job_id: &str, status: &str) -> PreconditionsFailedException {
    PreconditionsFailedException {
        detailed_message: format!(
            "Supplied job {} is {}, and an inference endpoint serves the model of a {} job",
            super::echoed(job_id),
            super::echoed(status),
            ML_JOB_STATUS_COMPLETED
        ),
        request_id: super::new_request_id(),
    }
}

/// The `PreconditionsFailedException` payload for a create whose `id` an endpoint already
/// holds. The message names the id and the member that makes it an update instead.
pub fn ml_endpoint_exists(endpoint_id: &str) -> PreconditionsFailedException {
    PreconditionsFailedException {
        detailed_message: format!(
            "Supplied id {} already names an inference endpoint. \
             Set update to true to update it.",
            super::echoed(endpoint_id)
        ),
        request_id: super::new_request_id(),
    }
}

/// How long an inference endpoint takes to come into service.
///
/// An endpoint is provisioned, so it is NOT in service the instant the create returns:
/// this is the span the clock owes that transition, and the record stores the instant it
/// falls due rather than anything sleeping for it. A caller reading the endpoint straight
/// after creating it therefore sees it being created, as it would against Neptune.
pub const ML_ENDPOINT_PROVISIONING: Duration = Duration::from_secs(3);

/// `GetMLEndpointOutput$status` while the endpoint is being provisioned, and once it is
/// serving.
///
/// Source: the status of the SageMaker inference endpoint a Neptune ML endpoint is, which
/// is what this operation reports.
pub const ML_ENDPOINT_STATUS_CREATING: &str = "Creating";
pub const ML_ENDPOINT_STATUS_IN_SERVICE: &str = "InService";

/// The status a model-training or model-transform job carries once it has finished, which
/// is the only state a job an endpoint can serve the model of is in:
/// `CreateMLEndpointInput$mlModelTrainingJobId` is documented as "the job Id of the
/// COMPLETED model-training job".
pub const ML_JOB_STATUS_COMPLETED: &str = "Completed";

/// The other statuses a Neptune ML job reports under `MlResourceDefinition$status`: the
/// SageMaker job statuses a job passes through. A cancel moves a job it stops from whatever
/// it was running as to [`ML_JOB_STATUS_STOPPING`] and then to [`ML_JOB_STATUS_STOPPED`];
/// [`ML_JOB_STATUS_FAILED`] is the other way a job can have ended.
pub const ML_JOB_STATUS_STOPPING: &str = "Stopping";
pub const ML_JOB_STATUS_STOPPED: &str = "Stopped";
pub const ML_JOB_STATUS_FAILED: &str = "Failed";

/// How long a job a cancel stopped stays [`ML_JOB_STATUS_STOPPING`] before it is
/// [`ML_JOB_STATUS_STOPPED`].
///
/// A job is not stopped the instant the cancel returns: this is the span the clock owes that
/// transition, and the record stores the instant it falls due rather than anything sleeping
/// for it. A caller reading the job straight after cancelling it therefore sees it stopping,
/// as it would against Neptune.
pub const ML_JOB_CANCELLATION: Duration = Duration::from_secs(3);

/// `CreateMLEndpointInput$instanceType`'s documented default — the member's own
/// documentation states "The default is `ml.m5.xlarge`".
pub const DEFAULT_ML_INSTANCE_TYPE: &str = "ml.m5.xlarge";

/// `CreateMLEndpointInput$instanceCount`'s documented default — the member's own
/// documentation states "The default is 1".
pub const DEFAULT_ML_INSTANCE_COUNT: i32 = 1;

/// `maxItems`'s documented default on an ML list endpoint: the member's own documentation
/// states "The maximum number of items to return (from 1 to 1024; the default is 10)", so a
/// request that names no `maxItems` is answered at most this many ids. The range itself is
/// the one the model declares for the member.
pub const DEFAULT_ML_LIST_MAX_ITEMS: i32 = 10;

/// The published bounds of `maxItems` on an ML list endpoint: the same documentation reads
/// "from 1 to 1024", which is also the range the model declares for the member. A value
/// outside them is a page this endpoint cannot serve, so it is refused rather than quietly
/// adjusted.
pub const ML_LIST_MIN_MAX_ITEMS: i32 = 1;
pub const ML_LIST_MAX_MAX_ITEMS: i32 = 1024;

/// The `maxItems` member's wire name, which the refusal below names.
pub const ML_LIST_MAX_ITEMS_MEMBER: &str = "maxItems";

/// What Neptune answers an ML request whose `neptuneIamRoleArn` is not the ARN of an IAM
/// role at all.
///
/// RECORDED BEHAVIOUR: the message is wholly fixed text with no variable part, so the value
/// the caller sent is not echoed back to it.
pub const INVALID_IAM_ROLE_ARN_MESSAGE: &str = "Invalid IAM Role ARN provided.";

/// Whether `neptune_iam_role_arn` names what the member documents it does — "the ARN of an
/// IAM role that provides Neptune access to SageMaker and Amazon S3 resources" — so a value
/// that is not an IAM role ARN names no role Neptune could reach those services through.
///
/// What an IAM role ARN looks like is stated ONCE for every service that takes one
/// (`::service_common::arn::IAM_ROLE`), so this crate holds no ARN grammar of its own.
pub fn names_an_iam_role(neptune_iam_role_arn: &str) -> bool {
    ::service_common::arn::IAM_ROLE.admits(neptune_iam_role_arn)
}

/// The `InvalidParameterException` payload for a `neptuneIamRoleArn` that is not an IAM
/// role ARN: the member is a parameter whose value Neptune cannot use, and the message is
/// [`INVALID_IAM_ROLE_ARN_MESSAGE`].
pub fn invalid_ml_iam_role_arn() -> InvalidParameterException {
    InvalidParameterException {
        detailed_message: INVALID_IAM_ROLE_ARN_MESSAGE.to_string(),
        request_id: super::new_request_id(),
    }
}

/// The `neptuneIamRoleArn` member's wire name.
pub const ML_NEPTUNE_IAM_ROLE_MEMBER: &str = "neptuneIamRoleArn";

/// What Neptune answers an ML call it can load no credentials for.
///
/// RECORDED BEHAVIOUR: the message is wholly fixed text with no variable part — it names
/// the IAM role as the source the credentials would have come from, and neither the member
/// the request could have carried a role in nor any value the caller sent.
pub const ML_CREDENTIALS_UNAVAILABLE_MESSAGE: &str =
    "Unable to load credentials from the IAM role attached to this request.";

/// The `MissingParameterException` payload for an ML call the cluster holds no usable role
/// for: there are no credentials for Neptune to reach SageMaker and Amazon S3 with, so what
/// the request is missing is the role itself rather than a parameter the caller can spell.
pub fn ml_credentials_unavailable() -> MissingParameterException {
    MissingParameterException {
        detailed_message: ML_CREDENTIALS_UNAVAILABLE_MESSAGE.to_string(),
        request_id: super::new_request_id(),
    }
}

/// The IAM role an ML call that reaches SageMaker and Amazon S3 runs under, or the modelled
/// refusal a cluster that holds no usable role earns.
///
/// `neptuneIamRoleArn` is "the ARN of an IAM role that provides Neptune access to SageMaker
/// and Amazon S3 resources", and it "must be listed in your DB cluster parameter group or an
/// error will occur": the credentials come from a role the CLUSTER holds, so a role the
/// cluster is not associated with yields none however well formed its ARN is, and a request
/// that names no role runs under the role the cluster holds. With no usable role at all
/// there is nothing to load credentials from, so the call is refused
/// ([`ML_CREDENTIALS_UNAVAILABLE_MESSAGE`]) rather than answered.
///
/// `cluster` is what the control plane recorded for the cluster this plane answers for (see
/// [`super::provisioned_cluster`]), and `None` is a plane no cluster was provisioned on,
/// which holds no role either. A blank value names no role, the same as naming none.
///
/// RECORDED BEHAVIOUR: enumerating the inference endpoints is the one Neptune ML read
/// refused this way — a request naming a single resource by id (`GetMLEndpoint`, the per-job
/// reads) and the job lists, which are answered from Neptune's own records rather than from
/// SageMaker's, are served without any role at all.
pub fn ml_credential_role(
    neptune_iam_role_arn: Option<&str>,
    cluster: Option<&super::GraphClusterConfiguration>,
    now: SystemTime,
) -> Result<String, MissingParameterException> {
    let held = cluster.map(|cluster| cluster.roles_in_force(now)).unwrap_or_default();
    let named = neptune_iam_role_arn
        .map(str::trim)
        .filter(|role_arn| !role_arn.is_empty());
    match named {
        Some(named) => held.into_iter().find(|held| *held == named),
        None => held.into_iter().next(),
    }
    .map(str::to_string)
    .ok_or_else(ml_credentials_unavailable)
}

/// The page of ids one ML list serves for a request, or the modelled refusal the request
/// earns — the parameter rule every ML list endpoint shares, because they all declare
/// `maxItems` and `neptuneIamRoleArn` the same way.
///
/// `maxItems` is "the maximum number of items to return (from 1 to 1024; the default is
/// 10)": an absent member is the documented default, and a page larger than the published
/// maximum is one the endpoint cannot serve, so it is refused with the ceiling it publishes
/// rather than quietly adjusted. A value below the published minimum never reaches here —
/// the modelled range on the member refuses it first — and the clamp makes that exactness
/// visible at the conversion, so no page size a caller can send turns into "report
/// nothing".
///
/// `neptuneIamRoleArn` names the role Neptune reaches SageMaker and Amazon S3 through. A
/// list of ids this engine already holds reads nothing of those services, so a role it can
/// use decides nothing here — but a value that is no IAM role ARN names no role at all,
/// which is a parameter Neptune cannot act on.
pub fn ml_list_page_limit(
    max_items: Option<i32>,
    neptune_iam_role_arn: Option<&str>,
) -> Result<usize, InvalidParameterException> {
    let requested = max_items.unwrap_or(DEFAULT_ML_LIST_MAX_ITEMS);
    if requested > ML_LIST_MAX_MAX_ITEMS {
        return Err(ml_list_max_items_exceeded());
    }
    if neptune_iam_role_arn.is_some_and(|role_arn| !names_an_iam_role(role_arn)) {
        return Err(invalid_ml_iam_role_arn());
    }
    Ok(
        usize::try_from(requested.clamp(ML_LIST_MIN_MAX_ITEMS, ML_LIST_MAX_MAX_ITEMS))
            .unwrap_or(0),
    )
}

/// The `InvalidParameterException` payload for an ML list asked for a page larger than the
/// published maximum.
///
/// RECORDED BEHAVIOUR: Neptune states the ceiling rather than the value it was handed —
/// "Max allowed value of maxItems is 1024" — so the message's variable parts are the
/// member's own name and the maximum the endpoint publishes for it, and the value the
/// caller sent is not echoed back.
pub fn ml_list_max_items_exceeded() -> InvalidParameterException {
    InvalidParameterException {
        detailed_message: format!(
            "Max allowed value of {ML_LIST_MAX_ITEMS_MEMBER} is {ML_LIST_MAX_MAX_ITEMS}"
        ),
        request_id: super::new_request_id(),
    }
}

/// The AWS service whose resources a Neptune ML endpoint is made of: Neptune ML serves a
/// model through a SageMaker inference endpoint, so the ARNs it reports are SageMaker's.
const SAGEMAKER_SERVICE: &str = "sagemaker";

/// One Neptune ML job this engine holds: a data-processing, model-training or
/// model-transform job, as the registry it lives in says.
#[derive(Debug, Clone)]
pub struct MlJobRecord {
    /// The job id, which is the key this record is stored under and the id another
    /// operation names the job by.
    pub id: String,
    pub arn: String,
    pub created_at: SystemTime,
    /// How far the job has got. [`ML_JOB_STATUS_COMPLETED`] is the state a job has to be
    /// in for an endpoint to serve the model it produced.
    pub status: String,
    /// Where the job wrote what it produced, when it has.
    pub output_location: Option<String>,
    /// When a cancel of this job was accepted, and when the stop it started falls due.
    /// `None` while no cancel has been accepted for this job.
    pub cancel: Option<MlJobCancellation>,
}

/// The cancellation of one ML job: when the stop it started falls due.
#[derive(Debug, Clone, Copy)]
pub struct MlJobCancellation {
    /// When the job becomes [`ML_JOB_STATUS_STOPPED`]; until then it is
    /// [`ML_JOB_STATUS_STOPPING`].
    pub stopped_at: SystemTime,
}

impl MlJobRecord {
    /// Whether the job has finished, which is what an endpoint for it requires.
    ///
    /// A job a cancel has stopped has produced no model whatever status it was running as, so
    /// it is not one an endpoint can serve.
    pub fn is_completed(&self) -> bool {
        self.cancel.is_none() && self.status.eq_ignore_ascii_case(ML_JOB_STATUS_COMPLETED)
    }

    /// The job's status as of `now`: the status the job is running as until a cancel is
    /// accepted for it, then stopping until the span that stop takes has passed, and stopped
    /// afterwards.
    pub fn status_at(&self, now: SystemTime) -> String {
        match self.cancel {
            Some(cancel) if now < cancel.stopped_at => ML_JOB_STATUS_STOPPING.to_string(),
            Some(_) => ML_JOB_STATUS_STOPPED.to_string(),
            None => self.status.clone(),
        }
    }

    /// Whether the job has reached a status it will not leave, which is what makes a cancel
    /// of it nothing to stop. A job being stopped is NOT terminal: the stop is still in
    /// flight.
    pub fn is_terminal(&self, now: SystemTime) -> bool {
        let status = self.status_at(now);
        [
            ML_JOB_STATUS_COMPLETED,
            ML_JOB_STATUS_FAILED,
            ML_JOB_STATUS_STOPPED,
        ]
        .iter()
        .any(|terminal| status.eq_ignore_ascii_case(terminal))
    }

    /// This job as an [`MlResourceDefinition`], the shape the ML reads report a resource
    /// through, as of `now`.
    pub fn definition(&self, now: SystemTime) -> MlResourceDefinition {
        MlResourceDefinition {
            name: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            status: Some(self.status_at(now)),
            output_location: self.output_location.clone(),
            // Nothing this engine runs for a job fails, so no record carries a failure
            // reason; and this emulator collects no logs, so there is no log URL to report.
            failure_reason: None,
            cloudwatch_log_url: None,
        }
    }

    /// Accept a cancel of this job as of `now`, and report whether this call is what stopped
    /// it.
    ///
    /// `false` means there was nothing left to stop: the job had already reached a terminal
    /// status, or a cancel had already been accepted for it and the stop in flight stands —
    /// which is what makes a second cancel of one id answer exactly like the first. The
    /// record is KEPT either way, so a later read goes on reporting the id its submitter was
    /// given.
    ///
    /// `clean` is the request's own flag: "all Neptune ML S3 artifacts should be deleted when
    /// the job is stopped", so a stop that cleans leaves the job with no output location,
    /// because what was there has been deleted.
    pub fn request_cancel(&mut self, now: SystemTime, clean: bool) -> bool {
        if self.cancel.is_some() || self.is_terminal(now) {
            return false;
        }
        self.cancel = Some(MlJobCancellation {
            stopped_at: now + ML_JOB_CANCELLATION,
        });
        if clean {
            self.output_location = None;
        }
        true
    }
}

/// One inference endpoint this engine holds, as `CreateMLEndpoint` minted it.
#[derive(Debug, Clone)]
pub struct MlEndpointRecord {
    /// The endpoint's unique id — `GetMLEndpoint`'s `id` label, and the key this record is
    /// stored under.
    pub id: String,
    /// The endpoint's own ARN, which is the SageMaker endpoint's.
    pub arn: String,
    /// The ARN of the endpoint configuration the endpoint was created with.
    pub config_arn: String,
    /// The id of the model-training or model-transform job whose model this endpoint
    /// serves: the resource the endpoint points at, which had to exist for it to be
    /// created.
    pub source_job_id: String,
    pub created_at: SystemTime,
    /// When the endpoint comes into service. Until then a read reports it as being
    /// created, which is the state Neptune reports a freshly created endpoint in.
    pub in_service_at: SystemTime,
    pub instance_type: String,
    pub instance_count: i32,
    /// The model type the endpoint serves, when the request named one.
    pub model_name: Option<String>,
}

impl MlEndpointRecord {
    /// The endpoint's status as of `now`: being created until the provisioning span the
    /// create started has passed, in service afterwards.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now < self.in_service_at {
            ML_ENDPOINT_STATUS_CREATING
        } else {
            ML_ENDPOINT_STATUS_IN_SERVICE
        }
    }

    /// `CreateMLEndpointOutput$creationTimeInMillis`: when the endpoint was created, in
    /// milliseconds since the epoch.
    pub fn created_at_millis(&self) -> i64 {
        let millis = self
            .created_at
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since_epoch| since_epoch.as_millis());
        i64::try_from(millis.min(i64::MAX as u128)).unwrap_or(i64::MAX)
    }

    /// `GetMLEndpointOutput$endpoint`: the endpoint resource itself.
    pub fn definition(&self, now: SystemTime) -> MlResourceDefinition {
        MlResourceDefinition {
            name: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            status: Some(self.status(now).to_string()),
            // An inference endpoint SERVES a model rather than writing anything, so it has
            // no output location; it has not failed, so it has no failure reason; and this
            // emulator collects no logs, so there is no log URL to report.
            output_location: None,
            failure_reason: None,
            cloudwatch_log_url: None,
        }
    }

    /// `GetMLEndpointOutput$endpointConfig`: the configuration the endpoint runs with.
    pub fn config(&self) -> MlConfigDefinition {
        MlConfigDefinition {
            name: Some(self.id.clone()),
            arn: Some(self.config_arn.clone()),
        }
    }
}

/// The Neptune ML resources this engine holds, each kind keyed by its own id.
///
/// A `BTreeMap` per kind is what gives the ML list operations a stable order over the ids.
#[derive(Debug, Default)]
pub struct MlRegistry {
    pub data_processing_jobs: BTreeMap<String, MlJobRecord>,
    pub model_training_jobs: BTreeMap<String, MlJobRecord>,
    pub model_transform_jobs: BTreeMap<String, MlJobRecord>,
    pub endpoints: BTreeMap<String, MlEndpointRecord>,
}

impl MlRegistry {
    /// The model-training or model-transform job `id` names, whichever registry holds it.
    ///
    /// `CreateMLEndpoint` takes either kind of job id for the one model the endpoint is to
    /// serve, so one lookup answers for both.
    pub fn model_job(&self, id: &str) -> Option<&MlJobRecord> {
        self.model_training_jobs
            .get(id)
            .or_else(|| self.model_transform_jobs.get(id))
    }

    /// The ids `ListMLDataProcessingJobs` reports: the data-processing jobs this registry
    /// holds, as [`ml_job_ids`] orders and bounds them.
    pub fn data_processing_job_ids(&self, limit: usize) -> Vec<String> {
        ml_job_ids(&self.data_processing_jobs, limit)
    }

    /// The ids `ListMLModelTrainingJobs` reports: the model-training jobs this registry
    /// holds, as [`ml_job_ids`] orders and bounds them. A job id another registry holds is
    /// not one this list reports — each ML list answers from its own registry.
    pub fn model_training_job_ids(&self, limit: usize) -> Vec<String> {
        ml_job_ids(&self.model_training_jobs, limit)
    }

    /// The ids `ListMLModelTransformJobs` reports: the model-transform jobs this registry
    /// holds, as [`ml_job_ids`] orders and bounds them. A job id another registry holds is
    /// not one this list reports — each ML list answers from its own registry.
    pub fn model_transform_job_ids(&self, limit: usize) -> Vec<String> {
        ml_job_ids(&self.model_transform_jobs, limit)
    }

    /// The ids `ListMLEndpoints` reports: "a page from the list of inference endpoint IDs",
    /// which is the inference endpoints this registry HOLDS — the ones `CreateMLEndpoint`
    /// minted and no delete has removed — ordered and bounded exactly as the job lists are.
    /// A job id is not an endpoint id, so a job this engine holds is not listed here.
    pub fn endpoint_ids(&self, limit: usize) -> Vec<String> {
        newest_first_ids(
            self.endpoints
                .values()
                .map(|endpoint| (endpoint.created_at, endpoint.id.as_str()))
                .collect(),
            limit,
        )
    }
}

/// The ids one ML job registry lists: the jobs it HOLDS, newest first and at most `limit`
/// of them — "a page listing data processing job IDs", which is the same page each of the
/// ML job lists reports from its own registry.
///
/// Jobs created in the same instant are ordered by job id, so the order is total and
/// `limit` takes the same prefix on every read.
pub fn ml_job_ids(jobs: &BTreeMap<String, MlJobRecord>, limit: usize) -> Vec<String> {
    newest_first_ids(
        jobs.values()
            .map(|job| (job.created_at, job.id.as_str()))
            .collect(),
        limit,
    )
}

/// The page one ML list reports from the `(created_at, id)` pairs of the resources its
/// registry HOLDS: newest first and at most `limit` of them.
///
/// Resources created in the same instant are ordered by id, so the order is total and
/// `limit` takes the same prefix on every read.
pub fn newest_first_ids(mut held: Vec<(SystemTime, &str)>, limit: usize) -> Vec<String> {
    held.sort_by(|(left_created, left_id), (right_created, right_id)| {
        right_created
            .cmp(left_created)
            .then_with(|| left_id.cmp(right_id))
    });
    held.into_iter()
        .take(limit)
        .map(|(_, id)| id.to_string())
        .collect()
}

/// The ARN of the inference endpoint named `name`:
/// `arn:aws:sagemaker:<region>:<account>:endpoint/<name>`.
pub fn ml_endpoint_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(SAGEMAKER_SERVICE, region, &format!("endpoint/{name}"))
}

/// The ARN of the endpoint configuration named `name`:
/// `arn:aws:sagemaker:<region>:<account>:endpoint-config/<name>`.
pub fn ml_endpoint_config_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        SAGEMAKER_SERVICE,
        region,
        &format!("endpoint-config/{name}"),
    )
}

/// The id a `CreateMLEndpoint` that named none gets: `CreateMLEndpointInput$id`'s own
/// documentation states "The default is an autogenerated timestamped name", so the name is
/// built from the instant the endpoint was created.
pub fn default_ml_endpoint_id(created_at: SystemTime) -> String {
    let millis = created_at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_millis());
    format!("neptune-ml-endpoint-{millis}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{GraphClusterConfiguration, GraphClusterRole};

    /// A role the cluster this plane answers for holds, and two it does not.
    const HELD_ROLE: &str = "arn:aws:iam::000000000001:role/NeptuneMLRole";
    const OTHER_HELD_ROLE: &str = "arn:aws:iam::000000000001:role/service-role/NeptuneMLOther";
    const UNHELD_ROLE: &str = "arn:aws:iam::000000000001:role/NobodyAssociatedThis";

    /// The cluster this plane answers for, holding `roles` as of `in_force_at`.
    fn cluster(roles: &[(&str, SystemTime)]) -> GraphClusterConfiguration {
        GraphClusterConfiguration {
            engine_version: "1.4.8.0".to_string(),
            iam_database_authentication_enabled: true,
            audit_log_enabled: false,
            slow_query_log_enabled: false,
            provisioned_at: UNIX_EPOCH,
            writer_instance_class: None,
            associated_roles: roles
                .iter()
                .map(|(role_arn, in_force_at)| GraphClusterRole {
                    role_arn: (*role_arn).to_string(),
                    in_force_at: *in_force_at,
                })
                .collect(),
        }
    }

    /// One row of the role-gate table: the case name, what the request named, the cluster
    /// this plane answers for, and the role the call must run under — `None` where the call
    /// must be refused.
    struct Case {
        name: &'static str,
        requested: Option<&'static str>,
        cluster: Option<GraphClusterConfiguration>,
        expected: Option<&'static str>,
    }

    /// RULE: an ML call that reaches SageMaker runs under a role the CLUSTER holds — the
    /// request's own value when the cluster is associated with it, the cluster's role when
    /// the request names none — and with no usable role it is refused with the fixed
    /// credential-load sentence.
    #[test]
    fn the_ml_role_is_one_the_cluster_holds() {
        let now = UNIX_EPOCH + Duration::from_secs(10_000);
        let settled = now - Duration::from_secs(1);
        let owed = now + Duration::from_secs(3);

        // The rows span what the rule generalises over: whether the request names a role at
        // all and how (named, blank, absent), whether the cluster holds roles and which, and
        // whether an association is in force yet.
        let rows = [
            Case {
                name: "a role the cluster holds",
                requested: Some(HELD_ROLE),
                cluster: Some(cluster(&[(HELD_ROLE, settled)])),
                expected: Some(HELD_ROLE),
            },
            Case {
                name: "one of several roles the cluster holds",
                requested: Some(OTHER_HELD_ROLE),
                cluster: Some(cluster(&[(HELD_ROLE, settled), (OTHER_HELD_ROLE, settled)])),
                expected: Some(OTHER_HELD_ROLE),
            },
            Case {
                name: "no role named, on a cluster that holds one",
                requested: None,
                cluster: Some(cluster(&[(HELD_ROLE, settled)])),
                expected: Some(HELD_ROLE),
            },
            Case {
                name: "a blank value, on a cluster that holds one",
                requested: Some("   "),
                cluster: Some(cluster(&[(HELD_ROLE, settled)])),
                expected: Some(HELD_ROLE),
            },
            Case {
                name: "no role named, on a cluster that holds none",
                requested: None,
                cluster: Some(cluster(&[])),
                expected: None,
            },
            Case {
                name: "a well-formed role ARN the cluster does not hold",
                requested: Some(UNHELD_ROLE),
                cluster: Some(cluster(&[(HELD_ROLE, settled)])),
                expected: None,
            },
            Case {
                name: "a role whose association is not in force yet",
                requested: Some(HELD_ROLE),
                cluster: Some(cluster(&[(HELD_ROLE, owed)])),
                expected: None,
            },
            Case {
                name: "no role named, on a cluster whose only association is not in force yet",
                requested: None,
                cluster: Some(cluster(&[(HELD_ROLE, owed)])),
                expected: None,
            },
            Case {
                name: "no cluster provisioned at all",
                requested: Some(HELD_ROLE),
                cluster: None,
                expected: None,
            },
        ];

        for Case {
            name: case,
            requested,
            cluster: held,
            expected,
        } in &rows
        {
            let answered = ml_credential_role(*requested, held.as_ref(), now);
            match expected {
                Some(role_arn) => assert_eq!(
                    answered.as_deref().ok(),
                    Some(*role_arn),
                    "case {case:?}: expected the call to run under {role_arn:?}, got \
                     {answered:?}"
                ),
                None => {
                    let refusal = answered.expect_err(&format!(
                        "case {case:?}: expected the credential-load refusal"
                    ));
                    assert_eq!(
                        refusal.detailed_message, ML_CREDENTIALS_UNAVAILABLE_MESSAGE,
                        "case {case:?}: expected {ML_CREDENTIALS_UNAVAILABLE_MESSAGE:?}, got \
                         {:?}",
                        refusal.detailed_message
                    );
                }
            }
        }
    }

    /// The refusal states the credential source and nothing of the request: no member name
    /// and no value the caller sent.
    #[test]
    fn the_credential_refusal_names_the_iam_role_and_nothing_of_the_request() {
        let message = ml_credentials_unavailable().detailed_message;
        assert!(
            message.starts_with("Unable to load credentials")
                && message.contains("IAM role")
                && message.ends_with("to this request."),
            "expected the fixed credential-load sentence, got {message:?}"
        );
        assert!(
            !message.contains(ML_NEPTUNE_IAM_ROLE_MEMBER) && !message.contains(UNHELD_ROLE),
            "the refusal names neither the member nor a value the caller sent, got {message:?}"
        );
    }
}
