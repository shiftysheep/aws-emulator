// SPDX-License-Identifier: CC0-1.0

//! The ids this service assigns to the ELEMENTS of an application's configuration.
//!
//! A streaming source (`InputId`), an output destination (`OutputId`), a reference data
//! source (`ReferenceId`), a VPC configuration (`VpcConfigurationId`) and a CloudWatch
//! logging option (`CloudWatchLoggingOptionId`) are all server-assigned: a caller reads one
//! off a create, off an add or off `DescribeApplication` and hands it back to
//! `UpdateApplication` or to the matching delete to address that one element. Kinesis Data
//! Analytics writes every one of them the same way ([`configuration_element_id`]), so one
//! rule decides the form whatever element is being described and whichever operation
//! describes it.

#[cfg(test)]
mod tests;

/// The id the service assigns one element of an application's configuration: the
/// application VERSION the element is attached at, a dot, and the element's 1-based INDEX
/// among the elements of that kind the application then carries — so the first element of
/// version 1 reads `1.1`.
///
/// Both components are part of what a client reads: it learns which application version an
/// element belongs to from the first, and hands the whole value back in the update or the
/// delete that addresses that element. The member is modelled as a plain `Id`
/// (`smithy_query(query="shape",shape="Id")`: `@length` 1..50, `@pattern`
/// `^[a-zA-Z0-9_.-]+$`), which the two decimal components and the dot between them satisfy
/// for every version and index this store can reach.
///
/// Unique within one application by construction, which is what makes an id an address: a
/// version is minted once and never revisited
/// ([`super::ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::advance_version`]),
/// and the elements attached at one version are indexed from 1 upwards. An id is scoped to
/// the application it describes — every operation that takes one names the application
/// beside it — so two applications may well carry equal ids.
pub fn configuration_element_id(version_id: i64, index: usize) -> String {
    format!("{version_id}.{index}")
}

/// The `ApplicationVersionId` a created application is on, and so the version component of
/// every id minted for an element the create itself attached.
pub const INITIAL_VERSION_ID: i64 = 1;
