// SPDX-License-Identifier: CC0-1.0

//! The network-migration DEPLOYED STACK concern of this service's state: the CloudFormation
//! stacks a deployment run stands up for the segments an execution generated code for, which
//! `ListNetworkMigrationDeployedStacks` reports.
//!
//! A deployed stack is NOT this service's own resource: CloudFormation owns it. So the
//! deployment run asks CloudFormation to create it, through this emulator's own in-process
//! callback — the hop `super::network_migration_mapper_segments` writes a segment artifact
//! over, and the one every service of this tree reaches another through — and this service
//! records only the handle CloudFormation ANSWERED it with. A stack CloudFormation did not
//! take is not recorded at all, so nothing this service reports as deployed is a stack the
//! service that owns stacks holds no record of.
//!
//! What a reported stack IS, likewise, is read from CloudFormation on every read: its status
//! is the stack status CloudFormation answers, mapped onto the model's own
//! `NetworkMigrationDeployedStackStatus` values, and its failed resources are the stack's
//! resources CloudFormation reports as failed. This service stores WHICH stack was deployed
//! for which segment, never a status of its own that could drift from the stack's.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::ops::types::{
    NetworkMigrationDeployedStackDetails, NetworkMigrationFailedResourceDetails,
};

/// One stored deployed stack: the CloudFormation stack a deployment run stood up for one of
/// the execution's segments.
///
/// The run it belongs to carries which execution and definition it is of, so the record holds
/// what is the STACK's own: the segment it was deployed for, the logical name the generated
/// code gives it, the name CloudFormation holds it under and the id CloudFormation minted for
/// it. No status is stored — see the module docs.
#[derive(Debug, Clone)]
pub struct NetworkMigrationDeployedStackRecord {
    /// The segment this stack was deployed for, in the model's `SegmentID` form.
    pub segment_id: String,
    /// The name the generated code gives the stack, in the model's `LogicalID` form.
    pub logical_id: String,
    /// The name CloudFormation holds the stack under ([`deployed_stack_name`]).
    pub stack_name: String,
    /// The stack id CloudFormation minted, which is the stack's physical id: an
    /// `arn:aws:cloudformation:<region>:<account>:stack/<name>/<id>`, the model's `PhysicalID`
    /// form.
    pub stack_physical_id: String,
    /// The account the stack was deployed into.
    pub target_account: String,
}

impl NetworkMigrationDeployedStackRecord {
    /// This stack as the model's `NetworkMigrationDeployedStackDetails` structure — the shape
    /// `ListNetworkMigrationDeployedStacks` lists — carrying what CloudFormation answered
    /// about it in `report`.
    pub fn to_shape(&self, report: &DeployedStackReport) -> NetworkMigrationDeployedStackDetails {
        NetworkMigrationDeployedStackDetails {
            status: Some(report.status.to_string()),
            stack_physical_id: Some(self.stack_physical_id.clone()),
            stack_logical_id: Some(self.logical_id.clone()),
            segment_id: Some(self.segment_id.clone()),
            target_account: Some(self.target_account.clone()),
            // A stack nothing failed in has no failed resources to report, so the member is
            // absent rather than carrying an empty list of them.
            failed_resources: if report.failed_resources.is_empty() {
                None
            } else {
                Some(report.failed_resources.clone())
            },
        }
    }
}

/// What a deployment run is to deploy for ONE segment, computed where the run is RECORDED: the
/// segment it is for, the name the stack is created under and the template that creates it.
///
/// Held apart from [`NetworkMigrationDeployedStackRecord`] because a plan is what this service
/// ASKS for and a record is what CloudFormation answered: only the second is reported.
#[derive(Debug, Clone)]
pub struct NetworkMigrationStackPlan {
    pub segment_id: String,
    pub logical_id: String,
    pub stack_name: String,
    /// The template body the stack is created from ([`deployed_stack_template`]).
    pub template: String,
}

/// What CloudFormation answers about one deployed stack: the state of the stack itself.
#[derive(Debug, Clone)]
pub struct DeployedStackReport {
    /// One of the model's `NetworkMigrationDeployedStackStatus` values, read from the stack
    /// status CloudFormation answered ([`deployed_stack_status_of`]).
    pub status: &'static str,
    /// The stack's resources CloudFormation reports as failed, at most as many as the model's
    /// `NetworkMigrationFailedResourcesList` holds.
    pub failed_resources: Vec<NetworkMigrationFailedResourceDetails>,
}

/// The `NetworkMigrationDeployedStackStatus` of a stack whose creation is under way.
pub const DEPLOYED_STACK_CREATE_STARTED: &str = deployed_stack_status("CREATE_STARTED");

/// The `NetworkMigrationDeployedStackStatus` of a stack that was created.
pub const DEPLOYED_STACK_CREATE_COMPLETE: &str = deployed_stack_status("CREATE_COMPLETE");

/// The `NetworkMigrationDeployedStackStatus` of a stack whose creation failed — which a
/// creation CloudFormation has rolled back, or is rolling back, is.
pub const DEPLOYED_STACK_CREATE_FAILED: &str = deployed_stack_status("CREATE_FAILED");

/// The `NetworkMigrationDeployedStackStatus` of a stack whose removal is under way.
pub const DEPLOYED_STACK_DELETE_STARTED: &str = deployed_stack_status("DELETE_STARTED");

/// The `NetworkMigrationDeployedStackStatus` of a stack that was removed.
pub const DEPLOYED_STACK_DELETE_COMPLETE: &str = deployed_stack_status("DELETE_COMPLETE");

/// The `NetworkMigrationDeployedStackStatus` of a stack whose removal failed.
pub const DEPLOYED_STACK_DELETE_FAILED: &str = deployed_stack_status("DELETE_FAILED");

/// The `NetworkMigrationDeployedStackStatus` value the model spells `wanted`, resolved at
/// compile time exactly as a job status is: a name the model does not declare is a compile
/// error, not a wire value no client would recognise.
const fn deployed_stack_status(wanted: &str) -> &str {
    let declared = crate::ops::types::NETWORK_MIGRATION_DEPLOYED_STACK_STATUS_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such NetworkMigrationDeployedStackStatus")
}

/// The `NetworkMigrationFailedResourceStatus` of a resource whose creation failed.
const FAILED_RESOURCE_CREATE_FAILED: &str = failed_resource_status("CREATE_FAILED");

/// The `NetworkMigrationFailedResourceStatus` of a resource whose removal failed.
const FAILED_RESOURCE_DELETE_FAILED: &str = failed_resource_status("DELETE_FAILED");

/// The `NetworkMigrationFailedResourceStatus` value the model spells `wanted`, likewise.
const fn failed_resource_status(wanted: &str) -> &str {
    let declared = crate::ops::types::NETWORK_MIGRATION_FAILED_RESOURCE_STATUS_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such NetworkMigrationFailedResourceStatus")
}

/// The most failed resources one stack reports: the model bounds
/// `NetworkMigrationFailedResourcesList` at 0..5 entries
/// (`smithy_query(query="shape",shape="NetworkMigrationDeployedStackDetails")`), so a stack
/// with more failures of its own reports that many of them.
const FAILED_RESOURCES_BOUND: usize = 5;

/// How many characters of a segment's id the stack's name carries: enough for the name to be
/// the segment's alone, while the whole stack id stays inside the modelled `PhysicalID` length
/// (86..128).
const SEGMENT_NAME_DIGITS: usize = 8;

/// How many characters of the segment's logical name the stack's name carries.
///
/// The stack id CloudFormation mints is
/// `arn:aws:cloudformation:<region>:<account>:stack/<name>/<36-character id>`, which is 80
/// characters beside the Region and the name, and the modelled `PhysicalID` bounds that at 128
/// — so the name has 48 characters less the Region's to live in. This leaves room for the
/// longest Region label and for the segment characters and the separator the name also
/// carries; a longer logical name is carried in full by the `stackLogicalID` the listing
/// reports, and only the stack's NAME is cut.
const LOGICAL_NAME_DIGITS: usize = 23;

/// The one resource a deployed stack declares: the target network the segment is migrated
/// onto. A fixed name, because one stack carries one segment's network — the stack's own
/// identity is its name.
const TARGET_NETWORK_RESOURCE: &str = "TargetNetwork";

/// The CloudFormation resource type of that network: a VPC, which is what the target network
/// of a migrated segment IS.
const TARGET_NETWORK_TYPE: &str = "AWS::EC2::VPC";

/// The only `AWSTemplateFormatVersion` CloudFormation recognises.
const TEMPLATE_FORMAT_VERSION: &str = "2010-09-09";

/// The name CloudFormation holds the stack of one segment under: the logical name the
/// generated code gives that segment, followed by the leading characters of the segment's id,
/// so the name is one segment's alone and the same segment's stack is never created twice.
///
/// In the form CloudFormation requires of a stack name (letters, digits and hyphens, starting
/// with a letter), because the modelled `LogicalID` the name starts with is already in it.
pub fn deployed_stack_name(logical_id: &str, segment_id: &str) -> String {
    let named: String = logical_id.chars().take(LOGICAL_NAME_DIGITS).collect();
    let distinct: String = segment_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(SEGMENT_NAME_DIGITS)
        .collect();
    format!("{named}-{distinct}")
}

/// The template the deployment deploys for one segment: the segment's target network,
/// addressed on `cidr` — the block the definition maps for that construct.
pub fn deployed_stack_template(cidr: &str) -> String {
    ::serde_json::json!({
        "AWSTemplateFormatVersion": TEMPLATE_FORMAT_VERSION,
        "Resources": {
            TARGET_NETWORK_RESOURCE: {
                "Type": TARGET_NETWORK_TYPE,
                "Properties": {"CidrBlock": cidr},
            },
        },
    })
    .to_string()
}

/// The `NetworkMigrationDeployedStackStatus` the CloudFormation stack status `stack_status`
/// means.
///
/// CloudFormation's stack statuses name an ACTION and how it went
/// (`CREATE_IN_PROGRESS`, `CREATE_COMPLETE`, `ROLLBACK_COMPLETE`, `DELETE_FAILED`), and the
/// model carries the same two things for the six values it declares — so the action decides
/// whether the value is a `CREATE_` or a `DELETE_` one, and the outcome which of the three it
/// is. CloudFormation's own unwinding of a CREATE is the `ROLLBACK` action, and a creation
/// being unwound or already unwound is a creation that FAILED, whatever the unwinding itself
/// has got to.
pub fn deployed_stack_status_of(stack_status: &str) -> &'static str {
    let removal = stack_status.starts_with(DELETE_ACTION);
    if stack_status.contains(STATUS_FAILED) || stack_status.starts_with(ROLLBACK_ACTION) {
        if removal {
            DEPLOYED_STACK_DELETE_FAILED
        } else {
            DEPLOYED_STACK_CREATE_FAILED
        }
    } else if stack_status.ends_with(STATUS_IN_PROGRESS) {
        if removal {
            DEPLOYED_STACK_DELETE_STARTED
        } else {
            DEPLOYED_STACK_CREATE_STARTED
        }
    } else if removal {
        DEPLOYED_STACK_DELETE_COMPLETE
    } else {
        DEPLOYED_STACK_CREATE_COMPLETE
    }
}

/// The stack-status prefixes of CloudFormation's REMOVAL action and of its unwinding of a
/// creation, and the outcome words a stack status and a resource status carry.
const DELETE_ACTION: &str = "DELETE_";
const ROLLBACK_ACTION: &str = "ROLLBACK_";
const STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
const STATUS_FAILED: &str = "FAILED";

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every stack the deployment runs of the execution `execution_id` names under
    /// `definition_id` within `account_id` HAVE had CloudFormation create, in the order they
    /// were created, each stack once.
    ///
    /// A later run of the same execution deploys the same segments' stacks, which
    /// CloudFormation holds under the same names, so a stack is reported once however many
    /// runs deployed it. The records are CLONED, because reading what a stack is now takes an
    /// in-process call to CloudFormation and no state guard may be held across it.
    pub fn network_migration_deployed_stacks_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<NetworkMigrationDeployedStackRecord> {
        let mut seen: HashSet<String> = HashSet::new();
        self.network_migration_deployer_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .flat_map(|job| job.stacks.iter())
            .filter(|stack| seen.insert(stack.stack_physical_id.clone()))
            .cloned()
            .collect()
    }

    /// What a deployment run of that execution is to deploy: one stack per segment the
    /// execution's code-generation runs HAVE generated by `now`, each on the block the
    /// definition addresses that construct on.
    ///
    /// A definition that names no source configuration has no segment generated for it, so
    /// such a run deploys nothing — the same reading
    /// `super::network_migration_code_generation_segments` makes of a plan with nothing in it.
    pub fn planned_network_migration_stacks(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Vec<NetworkMigrationStackPlan> {
        let Some(configuration) = self
            .network_migration_definition_of(account_id, definition_id)
            .map(|definition| &definition.configuration)
        else {
            return Vec::new();
        };
        self.network_migration_code_generation_segments_of(
            account_id,
            definition_id,
            execution_id,
            now,
        )
        .into_iter()
        .enumerate()
        .filter_map(|(place, generated)| {
            let cidr = target_network_cidr(configuration, place)?;
            Some(NetworkMigrationStackPlan {
                segment_id: generated.segment.segment_id.clone(),
                logical_id: generated.segment.logical_id.clone(),
                stack_name: deployed_stack_name(
                    &generated.segment.logical_id,
                    &generated.segment.segment_id,
                ),
                template: deployed_stack_template(&cidr),
            })
        })
        .collect()
    }

    /// Record the stacks CloudFormation created for the deployment run `job_id`, once the
    /// calls that created them have answered.
    ///
    /// A run this store no longer holds — one whose definition was removed while its stacks
    /// were being created — records nothing: there is nothing left for the stacks to belong
    /// to.
    pub fn record_network_migration_deployed_stacks(
        &mut self,
        job_id: &str,
        stacks: Vec<NetworkMigrationDeployedStackRecord>,
    ) {
        if let Some(job) = self.network_migration_deployer_jobs.get_mut(job_id) {
            job.stacks = stacks;
        }
    }
}

/// The block the target network addresses the construct at `place` on: the updated CIDR the
/// definition maps for it ("The updated CIDR range to use in the target network"), and the
/// block the service provisioned for the migration's own subnets where the definition maps
/// none (`super::target_network_cidrs`).
///
/// `None` only where neither exists, which is a plan with no addressing at all: nothing can be
/// stood up on no address, so no stack is deployed for that construct.
fn target_network_cidr(
    configuration: &NetworkMigrationDefinitionConfiguration,
    place: usize,
) -> Option<String> {
    configuration
        .cidr_mappings
        .get(place)
        .map(|mapping| mapping.updated_cidr.clone())
        .or_else(|| configuration.target_network.outbound_cidr.clone())
        .or_else(|| configuration.target_network.inbound_cidr.clone())
}

/// Ask CloudFormation to create the stack `plan` describes, and answer the record of the stack
/// it created — or `None` when no stack was created, which is every answer that is not
/// CloudFormation handing back a stack id.
///
/// The hop is this emulator's own in-process callback, exactly as a mapper segment's artifact
/// is written through the object store's: no socket is opened, no name is resolved, and no
/// caller-supplied value reaches the endpoint — the Region is narrowed to a Region LABEL
/// (`service_common::arn::region_label`) first, and the template is this service's own.
///
/// Call it with NO state guard held — it awaits.
pub async fn create_deployed_stack(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    account_id: &str,
    plan: &NetworkMigrationStackPlan,
) -> Option<NetworkMigrationDeployedStackRecord> {
    let client = cloudformation_client(ctx, region)?;
    let created = client
        .create_stack()
        .stack_name(&plan.stack_name)
        .template_body(&plan.template)
        .send()
        .await;
    let stack_id = match created {
        Ok(created) => created.stack_id?,
        Err(error) => {
            // At `debug`: a stack CloudFormation would not create is a stack this service has
            // not deployed, so it records none — rather than a failure of the deployment run,
            // which is this service's own record.
            ::tracing::debug!(
                stack = plan.stack_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the stack of this network migration segment was not created"
            );
            return None;
        }
    };
    Some(NetworkMigrationDeployedStackRecord {
        segment_id: plan.segment_id.clone(),
        logical_id: plan.logical_id.clone(),
        stack_name: plan.stack_name.clone(),
        stack_physical_id: stack_id,
        target_account: account_id.to_string(),
    })
}

/// What CloudFormation answers about the stack `stack_physical_id` addresses, or `None` where
/// it answers nothing about it — a stack no CloudFormation of this emulator holds, which is
/// not a deployed stack at all.
///
/// A pure read of the service that OWNS the stack, so the status and the failures a listing
/// reports are the stack's own rather than this service's. The failed resources are asked for
/// only where the stack's status says it HAS a failure, there being none to report otherwise.
///
/// Call it with NO state guard held — it awaits.
pub async fn deployed_stack_report(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    stack_physical_id: &str,
) -> Option<DeployedStackReport> {
    let client = cloudformation_client(ctx, region)?;
    let described = match client
        .describe_stacks()
        .stack_name(stack_physical_id)
        .send()
        .await
    {
        Ok(described) => described,
        Err(error) => {
            // At `debug`, for the same reason as above: a stack CloudFormation will not answer
            // about is reported as nothing rather than as a failure of the read that asked.
            ::tracing::debug!(
                stack = stack_physical_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the deployed stack of this network migration could not be read"
            );
            return None;
        }
    };
    let held = described.stacks?.into_iter().next()?;
    let status = deployed_stack_status_of(held.stack_status?.as_str());
    let failed_resources = if status == DEPLOYED_STACK_CREATE_FAILED
        || status == DEPLOYED_STACK_DELETE_FAILED
    {
        failed_stack_resources(&client, stack_physical_id).await
    } else {
        Vec::new()
    };
    Some(DeployedStackReport {
        status,
        failed_resources,
    })
}

/// The resources of the stack `stack_physical_id` addresses that CloudFormation reports as
/// FAILED, as the model's `NetworkMigrationFailedResourceDetails`: the declaration's logical
/// name, which of the two failures it is, and the reason the owning service gave.
async fn failed_stack_resources(
    client: &::aws_sdk_cloudformation::Client,
    stack_physical_id: &str,
) -> Vec<NetworkMigrationFailedResourceDetails> {
    let described = match client
        .describe_stack_resources()
        .stack_name(stack_physical_id)
        .send()
        .await
    {
        Ok(described) => described,
        Err(error) => {
            ::tracing::debug!(
                stack = stack_physical_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the resources of this deployed stack could not be read"
            );
            return Vec::new();
        }
    };
    described
        .stack_resources
        .unwrap_or_default()
        .into_iter()
        .filter_map(|resource| {
            let status = resource.resource_status?;
            let status = failed_resource_status_of(status.as_str())?;
            Some(NetworkMigrationFailedResourceDetails {
                logical_id: resource.logical_resource_id,
                status: Some(status.to_string()),
                status_reason: resource.resource_status_reason,
            })
        })
        .take(FAILED_RESOURCES_BOUND)
        .collect()
}

/// The `NetworkMigrationFailedResourceStatus` the CloudFormation resource status
/// `resource_status` means, or `None` for a resource that did not fail.
///
/// Read the same way a stack status is ([`deployed_stack_status_of`]): the action the status
/// names decides which of the two values it is, and only a status whose outcome is a FAILURE
/// is one of them at all.
fn failed_resource_status_of(resource_status: &str) -> Option<&'static str> {
    if !resource_status.contains(STATUS_FAILED) {
        return None;
    }
    if resource_status.starts_with(DELETE_ACTION) {
        Some(FAILED_RESOURCE_DELETE_FAILED)
    } else {
        Some(FAILED_RESOURCE_CREATE_FAILED)
    }
}

/// An AWS SDK client for CloudFormation over the in-process callback into this same emulator,
/// built the way this crate builds the client for every other service it asks
/// (`service_common::s3_client`).
///
/// `region` is the request's own signing region, so a migration's stacks are created where the
/// migration runs. The endpoint URL is only the address the callback's transport routes on IN
/// PROCESS: no socket is opened, no name is resolved and nothing leaves this process. The
/// credentials are the callback's, which sign this in-process hop and never appear in a
/// response.
///
/// The Region a request is signed for is CALLER-SUPPLIED text and here it would end up in an
/// endpoint URL's authority, so it is read as a Region LABEL: `None` for a value that would
/// name an authority the caller chose rather than the peer service this emulator asks.
///
/// There is nothing to retry, time out or watch for a stalled stream on an in-process
/// transport, and each of those would need a sleep implementation this client is not given;
/// the identity is likewise used directly rather than cached.
fn cloudformation_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_cloudformation::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_cloudformation::Config::builder()
        .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_cloudformation::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://cloudformation.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_cloudformation::Client::from_conf(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the deployed-stack status is the ACTION and the OUTCOME the CloudFormation stack
    /// status names — a removal maps onto the `DELETE_` value of that outcome, everything else
    /// onto the `CREATE_` one, and a creation CloudFormation is unwinding or has unwound has
    /// failed.
    #[test]
    fn a_stack_status_maps_onto_the_action_and_outcome_it_names() {
        // The rows span the stack statuses a create, a rollback and a delete pass through —
        // CloudFormation's own `StackStatus` values — including one the model has no action of
        // its own for (an UPDATE), which is reported by its outcome.
        for (case, stack_status, expected) in [
            ("a create under way", "CREATE_IN_PROGRESS", DEPLOYED_STACK_CREATE_STARTED),
            ("a created stack", "CREATE_COMPLETE", DEPLOYED_STACK_CREATE_COMPLETE),
            ("a failed create", "CREATE_FAILED", DEPLOYED_STACK_CREATE_FAILED),
            ("a create being unwound", "ROLLBACK_IN_PROGRESS", DEPLOYED_STACK_CREATE_FAILED),
            ("a create unwound", "ROLLBACK_COMPLETE", DEPLOYED_STACK_CREATE_FAILED),
            ("a create whose unwinding failed", "ROLLBACK_FAILED", DEPLOYED_STACK_CREATE_FAILED),
            ("a removal under way", "DELETE_IN_PROGRESS", DEPLOYED_STACK_DELETE_STARTED),
            ("a removed stack", "DELETE_COMPLETE", DEPLOYED_STACK_DELETE_COMPLETE),
            ("a failed removal", "DELETE_FAILED", DEPLOYED_STACK_DELETE_FAILED),
            ("an update under way", "UPDATE_IN_PROGRESS", DEPLOYED_STACK_CREATE_STARTED),
            ("an updated stack", "UPDATE_COMPLETE", DEPLOYED_STACK_CREATE_COMPLETE),
            (
                // An update that was reverted leaves the stack it was applied to standing, so
                // the outcome is the stack's own: it is there.
                "an update reverted",
                "UPDATE_ROLLBACK_COMPLETE",
                DEPLOYED_STACK_CREATE_COMPLETE,
            ),
            (
                "an update whose reverting failed",
                "UPDATE_ROLLBACK_FAILED",
                DEPLOYED_STACK_CREATE_FAILED,
            ),
        ] {
            let reported = deployed_stack_status_of(stack_status);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {stack_status} to report {expected}, got {reported}"
            );
            assert!(
                crate::ops::types::NETWORK_MIGRATION_DEPLOYED_STACK_STATUS_VALUES
                    .contains(&reported),
                "case {case:?}: {reported} is not a value the model declares"
            );
        }
    }

    /// RULE: a resource status is one of the two failed-resource values only where its outcome
    /// is a failure, and which one follows the action it names.
    #[test]
    fn only_a_failed_resource_status_is_a_failed_resource() {
        for (case, resource_status, expected) in [
            ("a created resource", "CREATE_COMPLETE", None),
            ("a resource being created", "CREATE_IN_PROGRESS", None),
            (
                "a resource whose creation failed",
                "CREATE_FAILED",
                Some(FAILED_RESOURCE_CREATE_FAILED),
            ),
            (
                "a resource whose removal failed",
                "DELETE_FAILED",
                Some(FAILED_RESOURCE_DELETE_FAILED),
            ),
            ("a removed resource", "DELETE_COMPLETE", None),
            (
                "a resource whose update failed",
                "UPDATE_FAILED",
                Some(FAILED_RESOURCE_CREATE_FAILED),
            ),
        ] {
            let reported = failed_resource_status_of(resource_status);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {resource_status} to report {expected:?}, got \
                 {reported:?}"
            );
        }
    }

    /// RULE: the stack of one segment is named after that segment, and the stack id
    /// CloudFormation mints for that name stays inside the modelled `PhysicalID` length.
    #[test]
    fn a_segments_stack_is_named_after_it_and_fits_the_modelled_physical_id() {
        // The modelled bounds of `NetworkMigrationDeployedStackDetails$stackPhysicalID`
        // (`smithy_query(query="shape",shape="NetworkMigrationDeployedStackDetails")`).
        const PHYSICAL_ID_MIN: usize = 86;
        const PHYSICAL_ID_MAX: usize = 128;

        for (case, logical_id, segment_id, region) in [
            (
                "a workload segment",
                "Workload-1",
                "0123abcd-4567-89ef-0123-456789abcdef",
                "us-east-1",
            ),
            (
                "an appliance segment",
                "Appliance-12",
                "fedcba98-7654-3210-fedc-ba9876543210",
                "ap-southeast-4",
            ),
            (
                "a segment whose code names it at the modelled length",
                "A-very-long-logical-name-for-one-segment",
                "00000000-0000-4000-8000-000000000000",
                "us-west-2",
            ),
        ] {
            let name = deployed_stack_name(logical_id, segment_id);
            let named: String = logical_id.chars().take(LOGICAL_NAME_DIGITS).collect();
            assert!(
                name.starts_with(&named)
                    && name.ends_with(&segment_id[..SEGMENT_NAME_DIGITS])
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "case {case:?}: expected a stack name of the segment's own, got {name:?}"
            );
            let minted = ::engine::emulator_arn(
                "cloudformation",
                region,
                &format!("stack/{name}/00000000-0000-4000-8000-000000000000"),
            );
            assert!(
                (PHYSICAL_ID_MIN..=PHYSICAL_ID_MAX).contains(&minted.chars().count()),
                "case {case:?}: expected a stack id inside {PHYSICAL_ID_MIN}..{PHYSICAL_ID_MAX} \
                 characters, got {} in {minted:?}",
                minted.chars().count()
            );
        }
    }

    /// RULE: the template a segment is deployed from declares that segment's target network on
    /// the block the plan addresses it with, and nothing else.
    #[test]
    fn the_template_declares_the_segments_target_network() {
        for (case, cidr) in [
            ("a mapped block", "10.1.0.0/16"),
            ("a service-provisioned block", "100.64.0.1/24"),
            ("the narrowest block the model admits", "192.168.1.0/28"),
        ] {
            let template: ::serde_json::Value =
                ::serde_json::from_str(&deployed_stack_template(cidr))
                    .expect("the template is JSON");
            assert_eq!(
                (
                    template["AWSTemplateFormatVersion"].as_str(),
                    template["Resources"][TARGET_NETWORK_RESOURCE]["Type"].as_str(),
                    template["Resources"][TARGET_NETWORK_RESOURCE]["Properties"]["CidrBlock"]
                        .as_str(),
                    template["Resources"]
                        .as_object()
                        .map(::serde_json::Map::len),
                ),
                (
                    Some(TEMPLATE_FORMAT_VERSION),
                    Some(TARGET_NETWORK_TYPE),
                    Some(cidr),
                    Some(1),
                ),
                "case {case:?}: expected one target network on {cidr}, got {template}"
            );
        }
    }
}
