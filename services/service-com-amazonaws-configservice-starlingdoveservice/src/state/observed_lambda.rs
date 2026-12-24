// SPDX-License-Identifier: CC0-1.0

//! What a recording pass OBSERVES in AWS Lambda: the functions this account holds in the
//! Region the recorder records.
//!
//! Read through Lambda's own API over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), exactly as the Amazon S3, Amazon
//! SQS, Amazon EC2, IAM, Amazon Lightsail, ACM and Amazon API Gateway observations beside it
//! are (`super::recording`, `super::observed_acm`, `super::observed_apigatewayv2`): this
//! crate names no other service crate, and a member Lambda does not report is not recorded at
//! all rather than recorded as something else.
//!
//! A function is identified by its NAME — "the name of the function"
//! (`FunctionConfiguration$FunctionName`), which is what every Lambda read takes a function
//! by and what is unique within one account and Region — so the name is the recorded resource
//! id as well as the item's `resourceName`, and the ARN Lambda minted for it
//! (`FunctionConfiguration$FunctionArn`) is the item's `arn`.
//!
//! The listing is read WITHOUT asking for published versions, because a published version is
//! not a resource of its own: "set `FunctionVersion` to `ALL` to include entries for all
//! published versions of each function" (`ListFunctions`), and the entry the default listing
//! reports is the function itself.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use super::recording::named;
use super::DiscoveredResourceEntry;

/// The resource type Config records an AWS Lambda function under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const LAMBDA_FUNCTION_RESOURCE_TYPE: &str = "AWS::Lambda::Function";

/// How many pages of the function listing one pass reads before it stops asking for more.
///
/// A HOST bound, like the one on the pages of queues and of instances a pass reads
/// (`super::recording`, [`super::observed_ec2`]): the inventory a pass writes into is bounded
/// ([`super::DISCOVERED_RESOURCES_KEPT`]), so one pass reads at most the pages that can fill
/// it rather than following a marker without end.
const MAX_FUNCTION_PAGES: usize = 20;

/// The configuration items the recorder observes for this Region's Lambda functions, or
/// `None` when the function LISTING could not be read in full — which is not the same as an
/// account with no function.
///
/// Every member of the recorded configuration document comes from the Lambda read named on
/// it; nothing else is recorded, because nothing else is observed.
/// `only` NARROWS the observation to the recorded ids it carries, as it does for every other
/// type a recorder observes (`super::recording`): a request about one function speaks about
/// that function and no other.
pub async fn observed_lambda_functions(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
) -> Option<Vec<DiscoveredResourceEntry>> {
    // The ONE place this crate reaches Lambda, so the observation reads the same Lambda the
    // invocation of a rule's evaluator addresses, over the in-process callback: no socket is
    // opened and nothing leaves this process.
    let client = super::custom_lambda_rule::lambda_client(callback, region);

    // "Returns a list of Lambda functions, with the version-specific configuration of each"
    // (`ListFunctions`), paged by `NextMarker`. A listing this pass could not read to its end
    // says nothing about what the account holds — every function past the last page it read
    // would look gone — so it is answered as an unread listing rather than as a complete one.
    let mut listed: Vec<::aws_sdk_lambda::types::FunctionConfiguration> = Vec::new();
    let mut marker: Option<String> = None;
    let mut read_in_full = false;
    for _ in 0..MAX_FUNCTION_PAGES {
        let page = match client
            .list_functions()
            .set_marker(marker.clone())
            .send()
            .await
        {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read this account's Lambda functions"
                );
                return None;
            }
        };
        listed.extend(page.functions.unwrap_or_default());
        marker = page.next_marker;
        if marker.is_none() {
            read_in_full = true;
            break;
        }
    }
    if !read_in_full {
        ::tracing::warn!(
            pages = MAX_FUNCTION_PAGES,
            "the configuration recorder stopped short of this account's whole Lambda function \
             listing"
        );
        return None;
    }

    let mut observed = Vec::new();
    for function in &listed {
        // A function Lambda reported without the name that identifies it is not one a
        // configuration item could be recorded under.
        let Some(function_name) = named(function.function_name.as_deref()) else {
            continue;
        };
        // An observation narrowed to named resources speaks about those alone.
        if only.is_some_and(|wanted| !wanted.contains(&function_name)) {
            continue;
        }

        observed.push(DiscoveredResourceEntry {
            resource_type: LAMBDA_FUNCTION_RESOURCE_TYPE.to_string(),
            resource_id: function_name.clone(),
            // "The name of the function" (`FunctionConfiguration$FunctionName`), which is
            // the custom name Config identifies it by in its inventory.
            resource_name: Some(function_name),
            // "The function's Amazon Resource Name (ARN)"
            // (`FunctionConfiguration$FunctionArn`): an ARN the service that mints it stated
            // is the one its resource has.
            arn: named(function.function_arn.as_deref()),
            deleted_at: None,
            // The schema version of a configuration item Config itself recorded is not one a
            // caller supplied, and this emulator has no catalogue of them, so none is
            // reported rather than an invented one.
            schema_version_id: None,
            configuration: Some(recorded_function_configuration(function).to_string()),
            // Lambda reports a function's version-specific configuration through the one
            // listing above, so there is no further block to supplement it with.
            supplementary_configuration: BTreeMap::new(),
            // Lambda reports a function's tags through neither the listing above nor any
            // other read it makes — `ListTags` is a read of its own — so the item records
            // none rather than ones read off another resource, and a tag-scoped rule narrows
            // no function. The reads this observation makes are kept to the one that reports
            // the function's CONFIGURATION, because every operation this crate calls is
            // generated code linked into the one test binary this workspace's suites share,
            // which has to stay inside its link budget.
            tags: BTreeMap::new(),
            first_recorded_at: Some(now),
            last_recorded_at: Some(now),
            // What this pass reads of a function is the function itself: the role it runs as
            // and the layers it uses are recorded on those resources' own configuration
            // items, so the item records no relationship rather than one nothing observed.
            relationships: Vec::new(),
            // The states this function has already left are kept by the store's own write
            // path, which carries them over from the item this one replaces.
            history: Vec::new(),
        });
    }
    Some(observed)
}

/// The configuration document Config records for one Lambda function: the members
/// `ListFunctions` reports for it, each keyed as that member is named and named on the member
/// it comes from.
///
/// Rendered from the function alone, so two observations of an unchanged function render the
/// same document. The function's `Environment` is NOT among them: its variables are the
/// function's own secrets (`EnvironmentResponse$Variables` is sensitive), so the item records
/// no environment rather than their plaintext.
fn recorded_function_configuration(
    function: &::aws_sdk_lambda::types::FunctionConfiguration,
) -> ::serde_json::Value {
    ::serde_json::json!({
        // "The name of the function", "the function's Amazon Resource Name (ARN)" and "the
        // function's description" (`FunctionConfiguration$FunctionName`, `$FunctionArn`,
        // `$Description`).
        "functionName": function.function_name,
        "functionArn": function.function_arn,
        "description": function.description,
        // "The identifier of the function's runtime", "the function that Lambda calls to
        // begin running your function" and "the function's execution role"
        // (`FunctionConfiguration$Runtime`, `$Handler`, `$Role`).
        "runtime": function.runtime.as_ref().map(|runtime| runtime.as_str()),
        "handler": function.handler,
        "role": function.role,
        // "The size of the function's deployment package, in bytes", "the amount of time in
        // seconds that Lambda allows a function to run before stopping it" and "the amount of
        // memory available to the function at runtime" (`FunctionConfiguration$CodeSize`,
        // `$Timeout`, `$MemorySize`).
        "codeSize": function.code_size,
        "timeout": function.timeout,
        "memorySize": function.memory_size,
        // "The date and time that the function was last updated" and "the SHA256 hash of the
        // function's deployment package" (`FunctionConfiguration$LastModified`,
        // `$CodeSha256`), as Lambda itself spells them.
        "lastModified": function.last_modified,
        "codeSha256": function.code_sha256,
        // "The version of the Lambda function" and "the latest updated revision of the
        // function or alias" (`FunctionConfiguration$Version`, `$RevisionId`).
        "version": function.version,
        "revisionId": function.revision_id,
        // "The function's networking configuration" (`FunctionConfiguration$VpcConfig`), as
        // the members of `VpcConfigResponse` report it.
        "vpcConfig": function.vpc_config.as_ref().map(|vpc| ::serde_json::json!({
            "subnetIds": vpc.subnet_ids,
            "securityGroupIds": vpc.security_group_ids,
            "vpcId": vpc.vpc_id,
            "ipv6AllowedForDualStack": vpc.ipv6_allowed_for_dual_stack,
        })),
        // "The function's dead letter queue" (`FunctionConfiguration$DeadLetterConfig`), as
        // `DeadLetterConfig$TargetArn` reports it.
        "deadLetterConfig": function
            .dead_letter_config
            .as_ref()
            .map(|dead_letter| ::serde_json::json!({ "targetArn": dead_letter.target_arn })),
        // "The KMS key that's used to encrypt the function's" configuration and "the
        // function's X-Ray tracing configuration" (`FunctionConfiguration$KMSKeyArn`,
        // `$TracingConfig`).
        "kmsKeyArn": function.kms_key_arn,
        "tracingConfig": function.tracing_config.as_ref().map(|tracing| ::serde_json::json!({
            "mode": tracing.mode.as_ref().map(|mode| mode.as_str()),
        })),
        // "The function's layers" (`FunctionConfiguration$Layers`), each as `Layer` reports
        // it, in the order Lambda reports them.
        "layers": function.layers.as_ref().map(|layers| layers
            .iter()
            .map(|layer| ::serde_json::json!({
                "arn": layer.arn,
                "codeSize": layer.code_size,
                "signingProfileVersionArn": layer.signing_profile_version_arn,
                "signingJobArn": layer.signing_job_arn,
            }))
            .collect::<Vec<::serde_json::Value>>()),
        // "The type of deployment package", "the instruction set architecture that the
        // function supports" and "the size of the function's /tmp directory in MB"
        // (`FunctionConfiguration$PackageType`, `$Architectures`, `$EphemeralStorage`).
        "packageType": function.package_type.as_ref().map(|held| held.as_str()),
        "architectures": function.architectures.as_ref().map(|architectures| architectures
            .iter()
            .map(|architecture| architecture.as_str().to_string())
            .collect::<Vec<String>>()),
        "ephemeralStorage": function
            .ephemeral_storage
            .as_ref()
            .map(|storage| ::serde_json::json!({ "size": storage.size })),
        // "The ARN of the signing profile version" and "the ARN of the signing job"
        // (`FunctionConfiguration$SigningProfileVersionArn`, `$SigningJobArn`).
        "signingProfileVersionArn": function.signing_profile_version_arn,
        "signingJobArn": function.signing_job_arn,
    })
}
