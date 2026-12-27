// SPDX-License-Identifier: CC0-1.0

//! The type `DescribeRuleGroupMetadata` answers a rule group's metadata through: the
//! modelled `DescribeRuleGroupMetadataResponse` and the `ConsumedCapacity` beside it.
//!
//! HAND-WRITTEN, not rendered from the model: the member it adds is not in the model at
//! all, so a model refresh must not be able to drop it. It lives in its own file rather
//! than in `describe_rule_group_metadata_types`, which the next refresh rewrites.
//!
//! RECORDED behaviour, not modelled: `DescribeRuleGroupMetadataResponse` as this model
//! declares it carries no `ConsumedCapacity` member — its members are `RuleGroupArn`,
//! `RuleGroupName`, `Description`, `Type`, `Capacity`, `StatefulRuleOptions`,
//! `LastModifiedTime`, `VendorName`, `ProductId` and `ListingName`
//! (`smithy_query(query="operation",operation="DescribeRuleGroupMetadata",model_path="services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json")`),
//! while Network Firewall reports one on every metadata read, beside `Capacity`: the
//! capacity units the rule group's rules consume of the capacity it reserves, the same
//! count `RuleGroupResponse$ConsumedCapacity` reports for that rule group on the describe
//! path. `#[smithy_macros::smithy(shape = …)]` derives a structure's schema and codecs
//! from the model's member list and admits exactly that list ("Field '…' does not
//! correspond to any Smithy member"), so a member the model omits cannot be declared
//! through the derive: it is written by [`ReportedRuleGroupMetadata`] instead, the way
//! another service's unmodelled response member is. The model's own members keep the
//! indices the derive gives them, so a later model refresh that declares
//! `ConsumedCapacity` only has to move the member onto the response shape and this
//! wrapper disappears.

use super::*;

/// The `ConsumedCapacity` member of a rule group's metadata, appended AFTER the member
/// list the model declares for `DescribeRuleGroupMetadataResponse` (which occupies
/// indices 0..=9).
const M_CONSUMED_CAPACITY: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
    ::aws_smithy_schema::ShapeId::from_static(
        "com.amazonaws.networkfirewall#DescribeRuleGroupMetadataResponse$ConsumedCapacity",
        "com.amazonaws.networkfirewall",
        "ConsumedCapacity",
    ),
    ::aws_smithy_schema::ShapeType::Integer,
    "ConsumedCapacity",
    10,
);

/// A rule group's metadata as the read reports it: the modelled
/// [`DescribeRuleGroupMetadataOutput`] and the `ConsumedCapacity` beside it
/// ([`M_CONSUMED_CAPACITY`]).
#[derive(Debug, Clone, Default)]
pub struct ReportedRuleGroupMetadata {
    /// The metadata, as the model declares it.
    pub metadata: DescribeRuleGroupMetadataOutput,
    /// The capacity units the rule group's rules consume.
    pub consumed_capacity: Option<i32>,
}

impl ReportedRuleGroupMetadata {
    /// The schema of the metadata this type reports, which is the MODEL's own
    /// `DescribeRuleGroupMetadataResponse` schema: the member beside it is written through
    /// [`M_CONSUMED_CAPACITY`], so the shape identity — and with it the name every protocol
    /// gives the response — stays the modelled one.
    pub const SCHEMA: ::aws_smithy_schema::Schema = DescribeRuleGroupMetadataOutput::SCHEMA;
}

/// The schema the operation serializes its output through, the modelled one
/// ([`ReportedRuleGroupMetadata::SCHEMA`]).
pub static REPORTED_RULE_GROUP_METADATA_SCHEMA: &::aws_smithy_schema::Schema =
    &ReportedRuleGroupMetadata::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for ReportedRuleGroupMetadata {
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        ::aws_smithy_schema::serde::SerializableStruct::serialize_members(
            &self.metadata,
            serializer,
        )?;
        if let Some(consumed_capacity) = self.consumed_capacity {
            serializer.write_integer(&M_CONSUMED_CAPACITY, consumed_capacity)?;
        }
        Ok(())
    }
}
