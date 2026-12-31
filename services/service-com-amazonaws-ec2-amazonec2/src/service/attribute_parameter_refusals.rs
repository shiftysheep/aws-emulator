// SPDX-License-Identifier: CC0-1.0

//! Why this front door does NOT judge an `attribute` PARAMETER at the boundary, and where
//! that value is judged instead.
//!
//! A member that names WHICH attribute of a resource a call reads, resets or modifies is held
//! by the model to an `*AttributeName` enum, and the dispatch-boundary constraint walk would
//! refuse a value outside it with a model-constraint report: a code no EC2 client branches on,
//! over a message that states the whole value set. EC2 answers such a request with ITS OWN
//! refusal, given by the operation the attribute was named to — and it answers it only once the
//! resource the request names has been resolved, so an id or a record the call cannot act on
//! decides the answer ahead of the attribute's spelling. That refusal cannot be given from the
//! boundary, which runs before any handler and knows nothing of the store, so the boundary is
//! told to leave the member alone and the handler is the one place the value is judged.
//!
//! Which sentence EC2 words for the cause is a fact of the operation's SURFACE, recorded by its
//! callers, and each is defined once in `crate::state` so two operations cannot word it
//! differently:
//!
//! * the instance, volume, VPC, network-interface and AFI attribute surfaces answer EC2's
//!   per-parameter refusal, naming the value the request sent and nothing else
//!   ([`crate::state::unknown_attribute_parameter_value`]);
//! * the snapshot attribute WRITERS answer the same code over the sentence that names no value
//!   at all ([`crate::state::unrecognized_attribute`]);
//! * the AMI attribute surface — the read and the reset alike — answers EC2's generic
//!   invalid-request refusal ([`crate::state::attribute_request_is_invalid`]);
//! * the reset of an Elastic IP address's attribute resolves the allocation and the reverse DNS
//!   record first, so an address carrying no record is answered the record's own not-found
//!   refusal whatever the attribute was spelled, and the attribute is judged after it
//!   (`crate::ops::reset_address_attribute`);
//! * the paginated REPORT of the attributes of an account's Elastic IP addresses answers no
//!   refusal at all: that member NARROWS the report, so a value outside the catalog selects no
//!   attribute and the read answers an empty `addressSet`
//!   (`crate::ops::describe_addresses_attribute`).
//!
//! The exception is declared where each shape is, as the `skip_validation = ["Attribute"]` on
//! that operation's input in `crate::ops::types`, which drops the constraint traits of that one
//! member and of nothing else — `@required` is untouched, so a request that names no attribute
//! at all is still refused `MissingParameter` by the framework's own reader
//! ([`super::parameter_refusals`]).
//!
//! One member keeps the boundary's judgement: `ResetFpgaImageAttribute`'s, whose handler holds no
//! EC2 answer for a value outside its catalog (the only refusal recorded for it is for an ABSENT
//! member).
//!
//! This module holds no logic: it is where a reader of this front door finds the reason a
//! refusal that would otherwise be worded here is deliberately absent, and the test below pins
//! BOTH halves of it against the generated schemas, so a regenerated shape that lost the
//! exception — or one that gained it where the boundary still has to judge — fails here rather
//! than silently changing what this service refuses.

#[cfg(test)]
mod tests {
    use crate::ops::types::*;

    /// A value no `*AttributeName` enum of this model publishes, in the form a client sends
    /// one: a catalog member with a letter added, which is how a misspelling arrives.
    const UNPUBLISHED_ATTRIBUTE: &str = "instanceTypes";

    /// The member every row below is about, as the model spells it.
    const ATTRIBUTE_MEMBER: &str = "Attribute";

    /// The paths the boundary walk reports a violation on for `input`, as the member names the
    /// model spells.
    fn violated_members<S: ::aws_smithy_schema::serde::SerializableStruct>(
        input: &S,
        schema: &'static ::aws_smithy_schema::Schema,
    ) -> Vec<String> {
        ::aws_smithy_schema_server::constraints::validate(input, schema)
            .into_iter()
            .map(|violation| violation.path)
            .collect()
    }

    /// Whether any of `members` is the `Attribute` member of the shape being walked.
    fn names_the_attribute(members: &[String]) -> bool {
        members.iter().any(|member| {
            member
                .rsplit('.')
                .next()
                .is_some_and(|segment| segment.eq_ignore_ascii_case(ATTRIBUTE_MEMBER))
        })
    }

    /// Every input of this model whose `Attribute` member the boundary is told to leave alone,
    /// each walked with an attribute no catalog publishes.
    ///
    /// One row per operation that judges the member itself, so an input that loses its
    /// `skip_validation` — and would start answering a model-constraint report where EC2
    /// answers its own refusal — fails here.
    #[test]
    fn the_boundary_leaves_every_judged_attribute_parameter_alone() {
        // (case, the members the walk reported)
        let rows: Vec<(&str, Vec<String>)> = vec![
            (
                "DescribeInstanceAttribute",
                violated_members(
                    &DescribeInstanceAttributeInput {
                        instance_id: "i-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeInstanceAttributeInput::default()
                    },
                    DESCRIBE_INSTANCE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetInstanceAttribute",
                violated_members(
                    &ResetInstanceAttributeInput {
                        instance_id: "i-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..ResetInstanceAttributeInput::default()
                    },
                    RESET_INSTANCE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ModifyInstanceAttribute",
                violated_members(
                    &ModifyInstanceAttributeInput {
                        instance_id: "i-0123456789abcdef0".to_string(),
                        attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                        ..ModifyInstanceAttributeInput::default()
                    },
                    MODIFY_INSTANCE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeVolumeAttribute",
                violated_members(
                    &DescribeVolumeAttributeInput {
                        volume_id: "vol-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeVolumeAttributeInput::default()
                    },
                    DESCRIBE_VOLUME_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeSnapshotAttribute",
                violated_members(
                    &DescribeSnapshotAttributeInput {
                        snapshot_id: "snap-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeSnapshotAttributeInput::default()
                    },
                    DESCRIBE_SNAPSHOT_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetSnapshotAttribute",
                violated_members(
                    &ResetSnapshotAttributeInput {
                        snapshot_id: "snap-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..ResetSnapshotAttributeInput::default()
                    },
                    RESET_SNAPSHOT_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ModifySnapshotAttribute",
                violated_members(
                    &ModifySnapshotAttributeInput {
                        snapshot_id: "snap-0123456789abcdef0".to_string(),
                        attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                        ..ModifySnapshotAttributeInput::default()
                    },
                    MODIFY_SNAPSHOT_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeVpcAttribute",
                violated_members(
                    &DescribeVpcAttributeInput {
                        vpc_id: "vpc-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeVpcAttributeInput::default()
                    },
                    DESCRIBE_VPC_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeNetworkInterfaceAttribute",
                violated_members(
                    &DescribeNetworkInterfaceAttributeInput {
                        network_interface_id: "eni-0123456789abcdef0".to_string(),
                        attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                        ..DescribeNetworkInterfaceAttributeInput::default()
                    },
                    DESCRIBE_NETWORK_INTERFACE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeFpgaImageAttribute",
                violated_members(
                    &DescribeFpgaImageAttributeInput {
                        fpga_image_id: "afi-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeFpgaImageAttributeInput::default()
                    },
                    DESCRIBE_FPGA_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ModifyFpgaImageAttribute",
                violated_members(
                    &ModifyFpgaImageAttributeInput {
                        fpga_image_id: "afi-0123456789abcdef0".to_string(),
                        attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                        ..ModifyFpgaImageAttributeInput::default()
                    },
                    MODIFY_FPGA_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeImageAttribute",
                violated_members(
                    &DescribeImageAttributeInput {
                        image_id: "ami-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..DescribeImageAttributeInput::default()
                    },
                    DESCRIBE_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetImageAttribute",
                violated_members(
                    &ResetImageAttributeInput {
                        image_id: "ami-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..ResetImageAttributeInput::default()
                    },
                    RESET_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetAddressAttribute",
                violated_members(
                    &ResetAddressAttributeInput {
                        allocation_id: "eipalloc-0123456789abcdef0".to_string(),
                        attribute: UNPUBLISHED_ATTRIBUTE.to_string(),
                        ..ResetAddressAttributeInput::default()
                    },
                    RESET_ADDRESS_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeAddressesAttribute",
                violated_members(
                    &DescribeAddressesAttributeInput {
                        attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                        ..DescribeAddressesAttributeInput::default()
                    },
                    DESCRIBE_ADDRESSES_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
        ];

        for (case, members) in &rows {
            assert!(
                !names_the_attribute(members),
                "case {case:?}: the attribute parameter is judged by the handler, in EC2's own \
                 refusal, so the boundary must report no violation on it — got the violations \
                 {members:?}"
            );
        }
        assert_eq!(
            rows.len(),
            15,
            "every input whose attribute parameter its handler judges must have a row here, \
             got {count}",
            count = rows.len()
        );
    }

    /// The other half: a member the boundary is told to leave alone is left alone for that ONE
    /// member only — every other member of the same input is still judged there, so the exception
    /// is not a hole in the walk.
    #[test]
    fn every_other_member_of_a_skipped_input_is_still_judged_at_the_boundary() {
        let members = violated_members(
            &DescribeAddressesAttributeInput {
                attribute: Some(UNPUBLISHED_ATTRIBUTE.to_string()),
                // Above the maximum `AddressMaxResults` publishes (1..1000).
                max_results: Some(1001),
                ..DescribeAddressesAttributeInput::default()
            },
            DESCRIBE_ADDRESSES_ATTRIBUTE_INPUT_SCHEMA,
        );
        assert!(
            !names_the_attribute(&members),
            "the attribute that narrows a report is left to the handler, got {members:?}"
        );
        assert!(
            members
                .iter()
                .any(|member| member.eq_ignore_ascii_case("maxResults")),
            "the page size of the same input is still held to its published range at the \
             boundary, got the violations {members:?}"
        );
    }

    /// And the third half: an attribute the catalog DOES publish passes the boundary, so the
    /// exception costs the covered inputs nothing when the request is well formed.
    #[test]
    fn a_published_attribute_passes_the_boundary_everywhere() {
        // (case, the members the walk reported) — one per attribute catalog, each named by a
        // value the generated value set publishes rather than one written here.
        let rows: Vec<(&str, Vec<String>)> = vec![
            (
                "DescribeInstanceAttribute",
                violated_members(
                    &DescribeInstanceAttributeInput {
                        instance_id: "i-0123456789abcdef0".to_string(),
                        attribute: INSTANCE_ATTRIBUTE_NAME_VALUES[0].to_string(),
                        ..DescribeInstanceAttributeInput::default()
                    },
                    DESCRIBE_INSTANCE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeVolumeAttribute",
                violated_members(
                    &DescribeVolumeAttributeInput {
                        volume_id: "vol-0123456789abcdef0".to_string(),
                        attribute: VOLUME_ATTRIBUTE_NAME_VALUES[0].to_string(),
                        ..DescribeVolumeAttributeInput::default()
                    },
                    DESCRIBE_VOLUME_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeImageAttribute",
                violated_members(
                    &DescribeImageAttributeInput {
                        image_id: "ami-0123456789abcdef0".to_string(),
                        attribute: IMAGE_ATTRIBUTE_NAME_VALUES[0].to_string(),
                        ..DescribeImageAttributeInput::default()
                    },
                    DESCRIBE_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetImageAttribute",
                violated_members(
                    &ResetImageAttributeInput {
                        image_id: "ami-0123456789abcdef0".to_string(),
                        attribute: RESET_IMAGE_ATTRIBUTE_NAME_VALUES[0].to_string(),
                        ..ResetImageAttributeInput::default()
                    },
                    RESET_IMAGE_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "ResetAddressAttribute",
                violated_members(
                    &ResetAddressAttributeInput {
                        allocation_id: "eipalloc-0123456789abcdef0".to_string(),
                        attribute: ADDRESS_ATTRIBUTE_NAME_VALUES[0].to_string(),
                        ..ResetAddressAttributeInput::default()
                    },
                    RESET_ADDRESS_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
            (
                "DescribeAddressesAttribute",
                violated_members(
                    &DescribeAddressesAttributeInput {
                        attribute: Some(ADDRESS_ATTRIBUTE_NAME_VALUES[0].to_string()),
                        ..DescribeAddressesAttributeInput::default()
                    },
                    DESCRIBE_ADDRESSES_ATTRIBUTE_INPUT_SCHEMA,
                ),
            ),
        ];

        for (case, members) in &rows {
            assert!(
                members.is_empty(),
                "case {case:?}: an attribute the catalog publishes must pass the boundary \
                 whole, got the violations {members:?}"
            );
        }
    }
}
