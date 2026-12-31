// SPDX-License-Identifier: CC0-1.0

//! The CodeDeploy DEPLOYMENT that carries out a Lambda alias's traffic shift, for an
//! `AWS::Lambda::Alias` whose declaration hands the shift to CodeDeploy with a
//! `CodeDeployLambdaAliasUpdate` `UpdatePolicy`.
//!
//! One file of [`super`]'s per-type arms, beside [`super::lambda_alias`]: what the policy
//! STATES is read where every update policy is read
//! ([`crate::state::codedeploy_alias_update`]), and this is the half that reaches the two
//! owning services — the deployment it creates in CodeDeploy, and the answer it asks that
//! service for while the stack's update is held open on it.
//!
//! ## The rule this file carries
//!
//! CloudFormation does not move such an alias: an update of it creates a deployment in the
//! group the policy names, with the AppSpec that declares the move — the function, the alias,
//! the version it invokes now and the version the declaration asks for — and the resource's
//! update is finished only when CodeDeploy reports that deployment SUCCEEDED. Until then the
//! stack's operation stays `UPDATE_IN_PROGRESS` ([`crate::state::stabilising`]), which is the
//! window the configured traffic shift happens in and the window a client watching the alias
//! reads it in. A deployment that ends FAILED or STOPPED fails the resource's update, carrying
//! what CodeDeploy reported about it, and the stack rolls back.
//!
//! EVERY update of the alias is carried out that way, whatever member of it changed, which is
//! the rule [`crate::state::codedeploy_alias_update`] records the recorded behaviour for: an
//! update that leaves the alias on the version it already invokes declares that version on both
//! sides of the shift, so the deployment it creates moves no traffic. A deployment that is
//! PUTTING a configuration BACK creates none — the alias is already on the version the put-back
//! asks for, because the deployment that failed never moved it.

use ::serde_json::Value;

use super::{Readiness, Refusal, StackProvenance};
use crate::state::codedeploy_alias_update::AliasUpdatePolicy;
use crate::state::StoredResource;

/// The property naming the version the alias invokes, which is what the deployment moves.
const FUNCTION_VERSION_PROPERTY: &str = "FunctionVersion";

/// The `RevisionLocation$revisionType` of a revision that IS the AppSpec document, and the
/// member such a revision carries it in
/// (`smithy_query(query="shape",shape="RevisionLocation")`: `AppSpecContent` names
/// `appSpecContent`, whose `content` is "the YAML-formatted or JSON-formatted revision string").
const APP_SPEC_CONTENT_TYPE: &str = "AppSpecContent";
const APP_SPEC_CONTENT_MEMBER: &str = "appSpecContent";

/// The statuses a deployment has FINISHED in, from that service's own `DeploymentStatus`
/// (`smithy_query(query="shape",shape="DeploymentStatus")`: Created | Queued | InProgress |
/// Baking | Succeeded | Failed | Stopped | Ready): the one it finished in having done what it
/// was created for, and the two it finished in without.
const DEPLOYMENT_SUCCEEDED: &str = "Succeeded";
const DEPLOYMENT_FAILED: &str = "Failed";
const DEPLOYMENT_STOPPED: &str = "Stopped";

/// The error code CodeDeploy answers for a deployment it does not hold
/// (`smithy_query(query="operation",operation="GetDeployment")`), which is what says the read
/// that ends the wait can never be answered.
const DEPLOYMENT_DOES_NOT_EXIST: &str = "DeploymentDoesNotExistException";

/// The shift one alias's changed declaration asks a CodeDeploy deployment to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AliasShift {
    /// What the declaration's `UpdatePolicy` states: where the deployment goes and which
    /// validation functions it runs.
    policy: AliasUpdatePolicy,
    /// The version the alias invokes now, which the AppSpec declares the move starts FROM.
    current_version: String,
    /// The version the declaration asks it to invoke, which the move ends on.
    target_version: String,
}

/// The shift `declared` asks for on `resource`, or `None` where this change is not one a
/// CodeDeploy deployment carries out.
///
/// It is one exactly when the resource's declaration carries the policy
/// ([`StackProvenance::alias_updates`]) and states the version the alias is to invoke: such an
/// alias is moved by a deployment and by nothing else, so every update of it reaches CodeDeploy
/// (this module's header records the behaviour that rule is read from) — the version the
/// deployment ends on is the one the declaration now states, and the version it starts from is
/// the one the stack's record says the alias invokes, which is the SAME version where the update
/// changed something other than the version, and the deployment then moves no traffic.
///
/// A deployment PUTTING a configuration BACK creates none: the alias never left the version
/// such a deployment asks for — the deployment whose failure the rollback answers is what would
/// have moved it — so there is nothing for a second CodeDeploy deployment to shift.
pub(super) fn planned(
    stack: &StackProvenance,
    resource: &StoredResource,
    declared: &Value,
) -> Option<AliasShift> {
    if stack.putting_back {
        return None;
    }
    let policy = stack
        .alias_updates
        .iter()
        .find(|declared| declared.logical_id == resource.logical_id)
        .map(|declared| declared.policy.clone())?;
    let target_version = stated(declared, FUNCTION_VERSION_PROPERTY)?;
    let current_version =
        stated(&resource.properties, FUNCTION_VERSION_PROPERTY).unwrap_or_else(|| target_version.clone());
    Some(AliasShift {
        policy,
        current_version,
        target_version,
    })
}

/// Create the deployment that carries `shift` out, and report the deployment it created.
///
/// The declaration's other members are applied first, with the VERSION left where it is
/// ([`super::lambda_alias::update_leaving_the_version`]): a description the declaration changed
/// is no part of any deployment, while the version and the weighted routing are what the
/// deployment itself writes.
///
/// `Err` is the owning service's own refusal — of that change, or of the deployment: a
/// deployment group the policy names that CodeDeploy does not hold, an alias whose function it
/// cannot resolve — which is what the resource's update fails with, since nothing is going to
/// move the alias.
pub(super) async fn start(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    shift: &AliasShift,
) -> Result<Started, Refusal> {
    let created = super::lambda_alias::update_leaving_the_version(ctx, region, resource, declared)
        .await?;
    let (function, alias) = super::lambda_alias::addressed(resource, declared)?;
    let content = crate::state::codedeploy_alias_update::app_spec(
        &shift.policy,
        &function,
        &alias,
        &shift.current_version,
        &shift.target_version,
    );
    let request = ::serde_json::json!({
        "applicationName": shift.policy.application_name,
        "deploymentGroupName": shift.policy.deployment_group_name,
        "revision": {
            "revisionType": APP_SPEC_CONTENT_TYPE,
            APP_SPEC_CONTENT_MEMBER: { "content": content },
        },
    });
    let answered =
        crate::state::provisioner::call_codedeploy(ctx, region, "CreateDeployment", &request)
            .await?;
    // The deployment the resource's update is now held open on: an answer that names none leaves
    // nothing to ask that service about, so the change is reported as the failure it is rather
    // than as a wait on a deployment nobody can read.
    let deployment_id = answered
        .get("deploymentId")
        .and_then(Value::as_str)
        .filter(|deployment_id| !deployment_id.is_empty())
        .ok_or_else(unnamed_deployment)?
        .to_string();
    Ok(Started {
        created,
        deployment_id,
    })
}

/// The refusal a `CreateDeployment` answer carrying no `deploymentId` is reported as: nothing
/// named the deployment, so the provider cannot follow the shift it is carrying out.
///
/// Worded as the sibling arms word the same answer (`create_transfer_server`, which refuses a
/// `CreateServer` that named no server): the class is the provider's own internal failure,
/// since nothing about the request was wrong.
fn unnamed_deployment() -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: "AWS CodeDeploy answered CreateDeployment without a deploymentId".to_string(),
    }
}

/// What creating the deployment left behind: what the alias now publishes, and the deployment
/// whose outcome the resource's update is finished by.
#[derive(Debug, Clone)]
pub(super) struct Started {
    /// The answer the alias's own change reported, which is what the resource publishes.
    pub(super) created: super::Created,
    /// `CreateDeploymentOutput$deploymentId`: the deployment CodeDeploy created, which is what
    /// the wait on this resource asks that service about
    /// ([`crate::state::stabilising::StabilisationBarrier::awaited_operation`]).
    pub(super) deployment_id: String,
}

/// Whether the deployment `deployment_id` names has carried the shift out, read from
/// CodeDeploy's own `GetDeployment`.
///
/// A deployment that SUCCEEDED moved the alias to the version the declaration asked for, so the
/// resource's update is finished. One that ended `Failed` or `Stopped` did not, and nothing is
/// going to: the resource's update failed, carrying what CodeDeploy reported about the
/// deployment — the `errorInformation` message it recorded, which for a validation function
/// that reported back a failure is that function's own verdict — rather than waiting the window
/// out. Every other status is a deployment still running, which is what holds the wait.
///
/// A deployment that service does not hold can never answer the question, so the wait is ended
/// as the failure it is; any other refusal of the read says nothing about the deployment and is
/// reported as the unanswered read it is.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    deployment_id: &str,
) -> Result<Readiness, Refusal> {
    let request = ::serde_json::json!({ "deploymentId": deployment_id });
    let answered =
        match crate::state::provisioner::call_codedeploy(ctx, region, "GetDeployment", &request)
            .await
        {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == DEPLOYMENT_DOES_NOT_EXIST => {
                return Ok(Readiness::Failed(no_such_deployment(deployment_id)))
            }
            Err(refusal) => return Err(refusal),
        };
    let reported = answered.get("deploymentInfo");
    let status = reported
        .and_then(|info| info.get("status"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if status == DEPLOYMENT_SUCCEEDED {
        return Ok(Readiness::Ready);
    }
    if status != DEPLOYMENT_FAILED && status != DEPLOYMENT_STOPPED {
        return Ok(Readiness::Pending(status));
    }
    let reported_failure = reported
        .and_then(|info| info.get("errorInformation"))
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .filter(|message| !message.is_empty())
        .map(ToString::to_string);
    Ok(Readiness::Failed(reported_failure.unwrap_or_else(|| {
        settled_without_shifting(deployment_id, &status)
    })))
}

/// What the provider reports for a deployment CodeDeploy does not hold: the shift it was
/// carrying out can no longer be established, so the alias is not reported as moved.
fn no_such_deployment(deployment_id: &str) -> String {
    format!("CodeDeploy no longer holds the deployment {deployment_id}, so the traffic shift it was carrying out could not be completed.")
}

/// What it reports for a deployment that finished without carrying the shift out and recorded
/// no error information of its own: the deployment and the status it settled in.
fn settled_without_shifting(deployment_id: &str, status: &str) -> String {
    format!("The CodeDeploy deployment {deployment_id} ended {status}, so the alias was not moved to the version this update declared.")
}

/// One declared member as the text it states, where it states a non-empty scalar.
///
/// A version is text on both sides — AWS Lambda's own `Version` is `^(\$LATEST|[0-9]+)$` — and
/// a template may write a number unquoted, so the number's digits are read as the version they
/// are.
fn stated(properties: &Value, member: &str) -> Option<String> {
    let stated = match properties.get(member)? {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!stated.is_empty()).then_some(stated)
}
