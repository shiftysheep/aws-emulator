// SPDX-License-Identifier: CC0-1.0

//! The identifier the tag plane's URIs address a resource by: its place in the path, what
//! makes a string one no resource can be addressed by, and the sentence the tagging layer
//! refuses such a string with.
//!
//! The rule that applies it — and what it means for a request — lives in
//! [`super::addressed_resource`], which this module states one half of. Every tagging
//! operation of this service addresses its resource by ARN in the same URI
//! (`/tags/{ResourceArn}`, by method — `smithy_query(query="digest")`), so one rule covers
//! `ListTagsForResource`, `TagResource` and `UntagResource`.
//!
//! Two things the tagging layer in front of a service decides for itself, and they are
//! different claims about the request (`::service_common::tagging_refusal`): a string it
//! cannot READ as an ARN is a refusal of the input, answered here before any resource is
//! looked up and under that layer's own bad-request class; an ARN it read and resolved to
//! nothing addresses a resource that is not there, which the handlers answer as the
//! not-found condition it is (`crate::state::TAGGED_RESOURCE_NOT_FOUND_MESSAGE`). So an ARN
//! of another service, or of a monitor this account never held, is well-formed here and
//! refused by the lookup rather than by its syntax.

use super::addressed_resource::{AddressedIdentifier, PathSegment};

/// The path segment that precedes the resource ARN: the tag plane's own collection
/// (`/tags/{ResourceArn}`, from each tagging operation's `http.uri`).
const TAG_PLANE_PATH: [PathSegment; 1] = [PathSegment::Literal("tags")];

/// The validation path of the `ResourceArn` member, as the framework's constraint walk
/// spells one: the lowerCamel of the Smithy member name.
const RESOURCE_ARN_PATH: &str = ::service_common::addressed_resource::RESOURCE_ARN_MEMBER;

/// Whether `resource_arn` is a string the tagging layer cannot read as an ARN.
///
/// The ONE parse this workspace reads an ARN with (`::service_common::arn::parse`): the
/// literal `arn`, a partition, a vendor, a Region, an account and a resource, which subsumes
/// the `^arn:.*` the model's `MonitorArn` publishes — a value that satisfies that expression
/// and still names none of those fields is no ARN either, and the layer answers both in the
/// same sentence.
fn unaddressable_resource_arn(resource_arn: &str) -> bool {
    ::service_common::arn::parse(resource_arn).is_none()
}

/// The tagged resource's half of [`super::addressed_resource::RULES`].
pub const RULE: AddressedIdentifier = AddressedIdentifier {
    prefix: &TAG_PLANE_PATH,
    // The tag plane's URI ends at the ARN: a deeper path names no operation of this model.
    addressed_deeper: false,
    member_path: RESOURCE_ARN_PATH,
    unaddressable: unaddressable_resource_arn,
    code: ::service_common::tagging_refusal::TAG_BAD_REQUEST_ERROR_CODE,
    message: ::service_common::tagging_refusal::TAG_BAD_REQUEST_MESSAGE,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a resource ARN is unaddressable exactly when it cannot be read as an ARN at
    /// all. The rows span what the rule generalises over: the fields a value carries, which
    /// of them is empty, the vendor and resource type it names, and whether it carries the
    /// ARN prefix at all — an ARN of another service and one of a monitor nothing created
    /// are both READABLE, since what they address is a question for the lookup.
    #[test]
    fn only_a_string_that_is_no_arn_at_all_is_unaddressable() {
        let monitor = crate::state::monitor_arn(crate::state::DEFAULT_REGION, "probe-1");
        for (case, value, unaddressable) in [
            ("a monitor of this service", monitor.as_str(), false),
            (
                "another service's resource",
                "arn:aws:ec2:us-east-1:000000000000:vpc/vpc-aaaa0001",
                false,
            ),
            (
                "a monitor nothing created",
                "arn:aws:internetmonitor:eu-west-1:000000000000:monitor/absent",
                false,
            ),
            (
                "an account-less resource",
                "arn:aws:internetmonitor:us-east-1::monitor/shared",
                false,
            ),
            (
                "a resource with no Region",
                "arn:aws:iam::000000000000:role/Example",
                false,
            ),
            ("no ARN prefix at all", "not-an-arn", true),
            ("the prefix alone", "arn:", true),
            ("the prefix and a partition", "arn:aws", true),
            ("every field but the resource", "arn:aws:internetmonitor:us-east-1:000000000000:", true),
            ("no partition", "arn::internetmonitor:us-east-1:000000000000:monitor/probe", true),
            ("no vendor", "arn:aws::us-east-1:000000000000:monitor/probe", true),
            ("the prefix in upper case", "ARN:aws:internetmonitor:us-east-1:000000000000:monitor/probe", true),
            ("an empty value", "", true),
            ("a URL", "https://example.com/monitor/probe", true),
        ] {
            let refused = super::super::addressed_resource::unaddressable(&RULE, value);
            assert_eq!(
                refused, unaddressable,
                "case {case:?}: expected unaddressable={unaddressable}, got {refused}"
            );
        }
    }
}
