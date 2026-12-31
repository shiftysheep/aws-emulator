// SPDX-License-Identifier: CC0-1.0

//! The sentences AWS Batch refuses a request that is OUTSIDE A PUBLISHED BOUND with, and
//! the bounds themselves.
//!
//! Every operation of this model declares exactly one client error (`ClientException`,
//! HTTP 400), so the MESSAGE is the only machine-readable detail a refusal carries: a
//! caller telling an over-limit bulk request, an out-of-range page size and an over-long
//! describe list apart has nothing else to branch on. So each bound refusal states the rule
//! the way AWS Batch states it — the bound it holds the request to, interpolated from the
//! constant the check itself reads, and nothing the request carried — inside the frontend
//! envelope every such pre-lookup refusal of this service is answered in
//! ([`super::client_exception_enveloped`]).
//!
//! AWS words these PER OPERATION rather than once for the service: the page-size windows
//! below differ in their comparatives, their terminator and their maximum, so each
//! operation's sentence is built from its own constants here instead of being normalised
//! into one. Only the operations whose wording is not recorded fall back on this service's
//! own sentence ([`super::max_results_bound_message`]).

use super::*;

/// What a bulk job operation answers for a `jobs` list longer than the documented maximum
/// ([`limits::MAX_BULK_JOBS`]): the fixed sentence Batch states the per-request maximum
/// with, carrying the maximum and nothing of the request.
///
/// One sentence for all three bulk operations of this model (`CancelJobs`, `TerminateJobs`,
/// `TerminateServiceJobs`), because the bound is the same documented one — each of their
/// `jobs` members is "an array of up to 50 … IDs" — and the rule a caller has to satisfy is
/// the same: split the request into chunks of at most that many ids. The maximum is
/// interpolated from the constant the handlers check against, so the sentence and the bound
/// it reports cannot drift apart.
pub fn bulk_jobs_bound_message() -> String {
    format!(
        "A maximum of {} jobs can be specified per request.",
        limits::MAX_BULK_JOBS
    )
}

/// What `ListSchedulingPolicies` answers for a `maxResults` outside the window it accepts:
/// the window stated with STRICT comparatives on both sides, terminated.
///
/// The bounds are interpolated from the ones the handler enforces
/// ([`super::MIN_LIST_SCHEDULING_POLICIES_RESULTS`],
/// [`super::MAX_LIST_SCHEDULING_POLICIES_RESULTS`]), so the sentence and the check cannot
/// drift apart; the comparatives and the terminator are this operation's own, which is why
/// it does not share the consumable-resource listings' sentence below.
pub fn list_scheduling_policies_max_results_message() -> String {
    format!(
        "Max Results should be greater than {MIN_LIST_SCHEDULING_POLICIES_RESULTS} and less \
         than {MAX_LIST_SCHEDULING_POLICIES_RESULTS}."
    )
}

/// What `ListConsumableResources` answers for a `maxResults` outside its window: the window
/// stated as an exclusive floor and an INCLUSIVE ceiling, unterminated.
pub fn list_consumable_resources_max_results_message() -> String {
    max_results_inclusive_window(
        MIN_LIST_CONSUMABLE_RESOURCES_RESULTS,
        MAX_LIST_CONSUMABLE_RESOURCES_RESULTS,
    )
}

/// What `ListJobsByConsumableResource` answers for a `maxResults` outside its window: the
/// same form its sibling listing states, with this operation's own maximum
/// ([`super::MAX_LIST_JOBS_BY_CONSUMABLE_RESOURCE_RESULTS`]).
pub fn list_jobs_by_consumable_resource_max_results_message() -> String {
    max_results_inclusive_window(
        MIN_LIST_JOBS_BY_CONSUMABLE_RESOURCE_RESULTS,
        MAX_LIST_JOBS_BY_CONSUMABLE_RESOURCE_RESULTS,
    )
}

/// The page-size window stated with an exclusive floor and an inclusive ceiling: the floor
/// is the value just below the smallest accepted one, so the sentence is derived from the
/// bounds the operation enforces rather than restating them.
fn max_results_inclusive_window(minimum: i32, maximum: i32) -> String {
    format!(
        "Max Results should be greater than {} and less than or equal to {maximum}",
        minimum - 1
    )
}

/// The fewest entries a `Describe*` identifier list is reported as admitting: these
/// sentences state the window as `1` to the maximum whether or not the member also accepts
/// an empty list to mean "every one of them".
pub const MIN_DESCRIBE_LIST_ENTRIES: usize = 1;

/// How Batch words the refusal of a `Describe*` identifier list longer than the documented
/// maximum: the KIND of resource counted, then the window the member admits — never the
/// number of entries the request carried.
///
/// One template for every such list of this model, each operation naming its own kind: the
/// scheduling-policy `arns` count ([`super::scheduling_policy_arns_bound_message`]), the
/// `computeEnvironments` list and the `jobQueues` list, whose members each document "a list
/// of up to 100 … entries" ([`super::MAX_DESCRIBE_FILTER_ENTRIES`]).
pub fn describe_entries_bound_message(kind: &str, minimum: usize, maximum: usize) -> String {
    format!("Number of {kind} should be between {minimum} and {maximum}.")
}

/// What `DescribeComputeEnvironments` answers for a `computeEnvironments` list past the
/// documented maximum.
pub fn compute_environments_bound_message() -> String {
    describe_entries_bound_message(
        "compute environments",
        MIN_DESCRIBE_LIST_ENTRIES,
        MAX_DESCRIBE_FILTER_ENTRIES,
    )
}

/// What `DescribeJobQueues` answers for a `jobQueues` list past the documented maximum —
/// the same rule as its compute-environment sibling, naming its own kind.
pub fn job_queues_bound_message() -> String {
    describe_entries_bound_message(
        "job queues",
        MIN_DESCRIBE_LIST_ENTRIES,
        MAX_DESCRIBE_FILTER_ENTRIES,
    )
}

/// How many bytes one kilobyte is in the size limits Batch publishes for a request.
pub const BYTES_PER_KILOBYTE: usize = 1024;

/// The job-definition size limit AWS Batch publishes as a service quota ("Maximum job
/// definition size: 24 KiB"), in kilobytes, which is also the number its refusal states.
pub const MAX_JOB_DEFINITION_KILOBYTES: usize = 24;

/// That limit in bytes: a registration whose serialized definition reaches it is refused
/// and nothing is stored, since the sentence it answers states the size "must be less than"
/// the limit.
pub const MAX_JOB_DEFINITION_BYTES: usize = MAX_JOB_DEFINITION_KILOBYTES * BYTES_PER_KILOBYTE;

/// What `RegisterJobDefinition` answers for a definition past [`MAX_JOB_DEFINITION_BYTES`]:
/// the published limit, then the size of the definition the request carried, both in whole
/// kilobytes.
///
/// `bytes` is the definition's own serialized length, and the size reported is that length
/// FLOORED to whole kilobytes — the unit the limit is published in — so the sentence states
/// the request's size in the same unit as the ceiling it missed.
pub fn job_definition_size_message(bytes: usize) -> String {
    format!(
        "JobDefinition size must be less than {MAX_JOB_DEFINITION_KILOBYTES} KB, got {} KB.",
        bytes / BYTES_PER_KILOBYTE
    )
}

/// How many bytes `value` occupies on the wire of this service's protocol, or `None` when
/// the codec cannot render it.
///
/// Rendered through the protocol's OWN codec (`JsonCodec::rest_json`, the one that
/// serializes this service's bodies) rather than measured member by member, so the length a
/// size limit is applied to is the length of the compact JSON document the shape amounts
/// to: the member spelling, the number formatting and every nested shape are the protocol's.
/// That length is derived from the request and nothing else — the schema's member set is
/// fixed, so the same definition always measures the same, whatever whitespace the client
/// put around it.
pub fn serialized_byte_length(
    schema: &::aws_smithy_schema::Schema,
    value: &dyn ::aws_smithy_schema::serde::SerializableStruct,
) -> Option<usize> {
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema::serde::ShapeSerializer;

    let mut serializer =
        ::aws_smithy_schema_server::json::JsonCodec::rest_json().create_serializer();
    if let Err(error) = serializer.write_struct(schema, value) {
        ::tracing::warn!(
            %error,
            "the JSON codec could not render a request, so its size is not measured"
        );
        return None;
    }
    Some(serializer.into_string().len())
}

/// What the consumable-resource surface answers for a quantity below zero: the QUANTITY the
/// refused operation takes, then the fixed sentence for the rule both of its quantity members
/// publish ("Must be a non-negative value." / "Must be non-negative."), which states the rule
/// and does NOT echo the value it refused.
///
/// `quantity` is how the operation being validated names the member that was negative, which
/// each of them words for ITSELF rather than sharing one label for the service: the two
/// operations that take a quantity take different members
/// (`smithy_query(query="operation", operation="CreateConsumableResource,\
/// UpdateConsumableResource")`: `totalQuantity` and `quantity`), so the handler applying the
/// rule passes its own ([`CREATE_NEGATIVE_QUANTITY_MEMBER`],
/// [`UPDATE_NEGATIVE_QUANTITY_MEMBER`]) and a caller reading the refusal is told which
/// declared property to correct.
pub fn negative_quantity_message(quantity: &str) -> String {
    format!("{quantity} cannot be a negative number.")
}

/// How `CreateConsumableResource`'s refusal names the quantity it refused: that operation's
/// own member, exactly as its input shape spells it (`totalQuantity`,
/// `smithy_query(query="operation", operation="CreateConsumableResource")`) — which is also
/// the member a `AWS::Batch::ConsumableResource` declaration's `TotalQuantity` reaches.
pub const CREATE_NEGATIVE_QUANTITY_MEMBER: &str = "totalQuantity";

/// How `UpdateConsumableResource`'s refusal names the quantity it refused: the NOUN that
/// operation's own refusal states for its `quantity` member (recorded for
/// `UpdateConsumableResource` with a negative quantity), which is that member capitalised and
/// not its model spelling — the reason the token is per operation rather than derived from
/// the member name.
pub const UPDATE_NEGATIVE_QUANTITY_MEMBER: &str = "Quantity";

/// How AWS Batch words the refusal of a value longer than the service holds that member to:
/// the member as AWS's own validator names it, then the ceiling it may not pass.
///
/// The sentence carries the member and the bound and NOTHING of the request — not the value
/// it refused and not its length — so two callers past the same ceiling read one sentence. The
/// member is spelled as that validator spells it, which is the API's shape and member names in
/// upper camel case with `[]` for the list a member sits in
/// ([`EC2_CONFIGURATION_IMAGE_ID_OVERRIDE_MEMBER`]), and the maximum is interpolated from the
/// constant the check itself reads, so the sentence and the bound cannot drift apart.
pub fn member_length_bound_message(member: &str, maximum: usize) -> String {
    format!("{member} length must not be greater than {maximum}")
}

/// How that sentence names `Ec2Configuration$imageIdOverride`, the member of each entry of a
/// compute environment's AMI selection: the shape, the list it is an entry of, and the member.
pub const EC2_CONFIGURATION_IMAGE_ID_OVERRIDE_MEMBER: &str = "Ec2Configuration[].ImageIdOverride";

/// The longest `Ec2Configuration$imageIdOverride` AWS Batch accepts.
///
/// The MODEL's own bound: `ImageIdOverride` is `@length(min: 1, max: 256)`
/// (`smithy_query(query="shape", shape="Ec2Configuration")`), so the validating walk in front
/// of every handler is what enforces it and this service only WORDS the refusal
/// ([`length_bound_message`], which states the maximum that walk reported). Named here so a
/// caller — and a suite — can state the published bound without re-deriving it.
pub const MAX_IMAGE_ID_OVERRIDE_LEN: usize = 256;

/// How AWS Batch states the range a retry strategy's `attempts` must be inside.
///
/// `RetryStrategy$attempts` is "the number of times to move a job to the RUNNABLE status. You
/// can specify between 1 and 10 attempts" — the same range `ServiceJobRetryStrategy$attempts`
/// documents — and the member targets a plain `Integer`, so the bound is applied in the
/// handler. The sentence states the range and nothing of the request, with the bounds
/// interpolated from the constants the checks read ([`super::MIN_RETRY_ATTEMPTS`],
/// [`super::MAX_RETRY_ATTEMPTS`]), so one caller below the minimum and another above the
/// maximum read the same sentence. Recorded for `SubmitJob` on each side of the range, where
/// the registration's own validator states this sentence TERMINATED
/// (`RegisterJobDefinition`), which is the one difference between the two.
pub fn retry_attempts_range_message() -> String {
    format!("RetryAttempts must be between {MIN_RETRY_ATTEMPTS} and {MAX_RETRY_ATTEMPTS}")
}
