// SPDX-License-Identifier: CC0-1.0

//! The `ResourceId` a `ScalableDimension` requires, and how a triple whose three members do not
//! describe ONE resource between them is refused.
//!
//! `ResourceId` and `ScalableDimension` identify the scalable target TOGETHER, so the resource
//! type the dimension names fixes the shape the resource id takes ([`RESOURCE_ID_FORMS`]); a
//! namespace that reads the unique identifier inside that id refuses a malformed one in its own
//! words ([`RESOURCE_ID_VALIDATION_REASONS`]), and every other leaves the triple unresolved
//! ([`UNSUPPORTED_TRIPLE_MESSAGE`]).

use super::*;

/// The `ResourceId` form each (service namespace, resource type) pair documents.
///
/// `ResourceId` and `ScalableDimension` are not independent members: the dimension "consists
/// of the service namespace, resource type, and scaling property" and the resource id
/// "consists of the resource type and unique identifier", so the resource type the dimension
/// names fixes the shape the resource id has to take. Every row is the example the model's own
/// `ResourceId` documentation gives for that resource type
/// (`smithy_query(query="doc",shape="com.amazonaws.applicationautoscaling#RegisterScalableTargetRequest",member="ResourceId")`),
/// rewritten as a template: `{...}` is one non-empty segment carrying neither `:` nor `/`,
/// and `{...*}` is the whole non-empty remainder.
///
/// `custom-resource` has no row on purpose — the same documentation says "Custom resources are
/// not supported with a resource type […] The unique identifier is defined by the service
/// provider", so there is no resource-type shape to check; what such an id has to be instead is
/// the endpoint of the scalable target dimension, which [`check_resource_id_form`] requires of
/// that namespace directly.
pub(super) const RESOURCE_ID_FORMS: &[(&str, &str, &str)] = &[
    ("appstream", "fleet", "fleet/{fleet name}"),
    ("cassandra", "table", "keyspace/{keyspace}/table/{table}"),
    (
        "comprehend",
        "document-classifier-endpoint",
        "arn:{partition}:comprehend:{region}:{account}:document-classifier-endpoint/{name*}",
    ),
    (
        "comprehend",
        "entity-recognizer-endpoint",
        "arn:{partition}:comprehend:{region}:{account}:entity-recognizer-endpoint/{name*}",
    ),
    ("dynamodb", "table", "table/{table name}"),
    ("dynamodb", "index", "table/{table name}/index/{index name}"),
    ("ec2", "spot-fleet-request", "spot-fleet-request/{request id}"),
    ("ecs", "service", "service/{cluster name}/{service name}"),
    ("elasticache", "cache-cluster", "cache-cluster/{cluster name}"),
    (
        "elasticache",
        "replication-group",
        "replication-group/{replication group name}",
    ),
    (
        "elasticmapreduce",
        "instancegroup",
        "instancegroup/{cluster id}/{instance group id}",
    ),
    (
        "kafka",
        "broker-storage",
        "arn:{partition}:kafka:{region}:{account}:cluster/{name*}",
    ),
    (
        "lambda",
        "function",
        "function:{function name}:{version or alias}",
    ),
    ("neptune", "cluster", "cluster:{cluster name}"),
    ("rds", "cluster", "cluster:{cluster name}"),
    (
        "sagemaker",
        "inference-component",
        "inference-component/{inference component name}",
    ),
    (
        "sagemaker",
        "variant",
        "endpoint/{endpoint name}/variant/{variant name}",
    ),
    ("workspaces", "workspacespool", "workspacespool/{pool id}"),
];

/// How this service refuses a (`ServiceNamespace`, `ResourceId`, `ScalableDimension`) triple
/// whose three members do not describe ONE resource between them.
///
/// The three identify the scalable target together — the dimension "consists of the service
/// namespace, resource type, and scaling property" and the resource id "consists of the
/// resource type and unique identifier" — so a resource id of another resource type than the
/// dimension names is not a resource the service supports scaling, which is what the recorded
/// refusal says. It is FIXED text: it interpolates no member of the request, because it is the
/// combination rather than any one value that is unsupported.
pub const UNSUPPORTED_TRIPLE_MESSAGE: &str =
    "Unsupported service namespace, resource type or scalable dimension";

/// `Ok` when `resource_id` has the form the resource type in `scalable_dimension` documents,
/// else the refusal the namespace words for an id of the wrong form
/// ([`RESOURCE_ID_VALIDATION_REASONS`], [`UNSUPPORTED_TRIPLE_MESSAGE`]).
pub fn check_resource_id_form(
    service_namespace: &str,
    resource_id: &str,
    scalable_dimension: &str,
) -> Result<(), String> {
    // The `custom-resource` namespace names no AWS resource, so its id takes the form of no
    // resource type: "Custom resources are not supported with a resource type […] The unique
    // identifier is defined by the service provider". What such an id IS, is the ENDPOINT of the
    // scalable target dimension — the address this service reads the resource's capacity from
    // and asks it to move ([`custom_resource_endpoint`]) — so an id that addresses no endpoint
    // names nothing this service could ever scale, which is the unsupported triple.
    if service_namespace == remote_resources::CUSTOM_RESOURCE_NAMESPACE {
        return match custom_resource_endpoint::endpoint_of(resource_id) {
            Some(_) => Ok(()),
            None => Err(UNSUPPORTED_TRIPLE_MESSAGE.to_string()),
        };
    }
    let resource_type = dimension_resource_type(scalable_dimension);
    let Some((_, _, template)) = RESOURCE_ID_FORMS
        .iter()
        .find(|(namespace, candidate, _)| *namespace == service_namespace && *candidate == resource_type)
    else {
        return Ok(());
    };
    if matches_resource_id_form(template, resource_id) {
        return Ok(());
    }
    // Where the namespace VALIDATES the unique identifier inside the id itself, the refusal is
    // that validation's rather than the service's own reading of the triple: it names the
    // resource and the dimension it was judged for, and the reason it failed.
    Err(
        match resource_id_validation_reason(service_namespace, resource_type) {
            Some(reason) => resource_validation_failed_message(
                resource_id,
                scalable_dimension,
                reason,
            ),
            None => UNSUPPORTED_TRIPLE_MESSAGE.to_string(),
        },
    )
}

/// The reason each (service namespace, resource type) pair that VALIDATES the unique identifier
/// its `ResourceId` carries gives for an id that is not one.
///
/// A namespace whose resource type is part of the id — `workspacespool/{pool id}` — reads the
/// identifier inside it and judges it as the owning service spells one, so its refusal is about
/// THAT identifier: an id missing the resource type carries no pool id at all, which is the
/// reason this row states. Every other namespace leaves the triple unresolved instead, which is
/// what [`UNSUPPORTED_TRIPLE_MESSAGE`] says.
pub(super) const RESOURCE_ID_VALIDATION_REASONS: &[(&str, &str, &str)] =
    &[("workspaces", "workspacespool", "Invalid WorkSpaces pool ID")];

/// The reason `service_namespace`'s validation of a `resource_type` identifier gives, or `None`
/// for a namespace that validates no identifier of its own.
pub(super) fn resource_id_validation_reason(
    service_namespace: &str,
    resource_type: &str,
) -> Option<&'static str> {
    RESOURCE_ID_VALIDATION_REASONS
        .iter()
        .find(|(namespace, candidate, _)| {
            *namespace == service_namespace && *candidate == resource_type
        })
        .map(|(_, _, reason)| *reason)
}

/// How a per-resource validation states a resource it judged and could not accept: the resource
/// and the scalable dimension it was judged FOR, both as the request stated them, and the reason
/// the validation gives.
pub fn resource_validation_failed_message(
    resource_id: &str,
    scalable_dimension: &str,
    reason: &str,
) -> String {
    format!(
        "Validation failed for resource: {resource_id}, scalable dimension: \
         {scalable_dimension}. Reason: {reason}"
    )
}

/// The function name and qualifier a `lambda` `ResourceId` names: "The resource type is
/// `function` and the unique identifier is the function name with a function version or
/// alias name suffix that is not `$LATEST`. Example: `function:my-function:prod`" (the
/// model's own `ResourceId` documentation).
pub fn split_lambda_resource_id(resource_id: &str) -> Option<(&str, &str)> {
    let rest = resource_id.strip_prefix("function:")?;
    let (function_name, qualifier) = rest.split_once(':')?;
    (!function_name.is_empty() && !qualifier.is_empty() && !qualifier.contains(':'))
        .then_some((function_name, qualifier))
}

/// The qualifier naming a Lambda function's unpublished version, which is the one
/// qualifier no provisioned concurrency can be allocated to.
pub(super) const LAMBDA_UNPUBLISHED_VERSION: &str = "$LATEST";

/// `Ok` when the resource `resource_id` names can CARRY the capacity `scalable_dimension`
/// scales, else the `ValidationException` message saying which resource it has to name.
///
/// A resource id of the documented form ([`check_resource_id_form`]) still has to name a
/// resource the capacity exists on, and for one dimension that is a rule about the id
/// itself rather than about the resource's state: `lambda:function:ProvisionedConcurrency`
/// scales a function's provisioned concurrency, which is allocated to a published version
/// or an alias and never to the unpublished version — the model's own `ResourceId`
/// documentation requires "a function version or alias name suffix that is not `$LATEST`",
/// and Lambda itself refuses a configuration on it ("Provisioned Concurrency Configs cannot
/// be applied to unpublished function versions"). So a target naming it could never be
/// enforced, and the registration is refused instead of stored.
///
/// One arm per dimension whose capacity has such a rule; a dimension with none is answered
/// on the form alone. An id of a shape this cannot read is left to
/// [`check_resource_id_form`], which is the check that owns the shape.
pub fn check_provisionable_resource(
    resource_id: &str,
    scalable_dimension: &str,
) -> Result<(), String> {
    match scalable_dimension {
        "lambda:function:ProvisionedConcurrency" => {
            match split_lambda_resource_id(resource_id) {
                // The refusal names the QUALIFIER and nothing else: what is unsupported is
                // that qualifier, not the function it qualifies or the dimension that would
                // have scaled it ([`unsupported_qualifier_message`]).
                Some((_, qualifier)) if qualifier == LAMBDA_UNPUBLISHED_VERSION => {
                    Err(unsupported_qualifier_message(qualifier))
                }
                // An id this cannot read names no qualifier at all, so there is no
                // unsupported qualifier to report: it is the triple that describes no one
                // resource, which is the refusal [`check_resource_id_form`] owns.
                None => Err(UNSUPPORTED_TRIPLE_MESSAGE.to_string()),
                Some(_) => Ok(()),
            }
        }
        _ => Ok(()),
    }
}

/// How this service refuses a resource id whose QUALIFIER names no capacity the dimension
/// can scale.
///
/// The sentence is about the qualifier alone — it names neither the resource it qualifies nor
/// the dimension the request asked to scale — because the qualifier is the whole of what is
/// unsupported: every resource of the namespace carries the same set of them, so which
/// resource was named adds nothing.
pub fn unsupported_qualifier_message(qualifier: &str) -> String {
    format!("{qualifier} is not a supported qualifier for Auto Scaling")
}

/// Whether `value` matches one [`RESOURCE_ID_FORMS`] template.
pub(super) fn matches_resource_id_form(template: &str, value: &str) -> bool {
    /// The characters that separate a resource id's segments, so a `{...}` placeholder
    /// stands for exactly one segment rather than swallowing the rest of the id.
    const SEPARATORS: [char; 2] = [':', '/'];

    let mut template = template;
    let mut value = value;
    while !template.is_empty() {
        if let Some(after_brace) = template.strip_prefix('{') {
            let Some(end) = after_brace.find('}') else {
                return false;
            };
            let whole_remainder = after_brace[..end].ends_with('*');
            template = &after_brace[end + 1..];
            if whole_remainder {
                // A `{...*}` placeholder is only ever the last thing in a template.
                return template.is_empty() && !value.is_empty();
            }
            let taken = match template.chars().next() {
                Some(delimiter) => match value.find(delimiter) {
                    Some(at) => at,
                    None => return false,
                },
                None => value.len(),
            };
            if taken == 0 || value[..taken].contains(SEPARATORS) {
                return false;
            }
            value = &value[taken..];
        } else {
            let literal_len = template.find('{').unwrap_or(template.len());
            let Some(rest) = value.strip_prefix(&template[..literal_len]) else {
                return false;
            };
            value = rest;
            template = &template[literal_len..];
        }
    }
    value.is_empty()
}
