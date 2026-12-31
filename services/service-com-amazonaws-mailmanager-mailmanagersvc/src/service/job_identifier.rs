// SPDX-License-Identifier: CC0-1.0

//! WHICH input member each operation of this service addresses one of its RESOURCES by.
//!
//! Every job this service mints is addressed by one member, and the model spells it per
//! resource: an archive export's `ExportId`, an archive search's `SearchId`, an address-list
//! import job's `JobId`. An Add On instance is addressed by `AddonInstanceId`, and a rule set's
//! create and update carry the rule ACTIONS whose role this service reads. Each set is stated
//! once here, so the refusal that names the member ([`super::identifier_refusal`]) and any
//! later reader of it cannot disagree about which member an operation takes which resource by.

/// Every operation that addresses a job of this service by an identifier, against the member
/// it takes that identifier through, as the model spells it
/// (`smithy_query(query="operation",operation="GetArchiveExport,StopArchiveExport,GetArchiveSearch,GetArchiveSearchResults,StopArchiveSearch,GetAddressListImportJob,StartAddressListImportJob,StopAddressListImportJob")`).
///
/// Implemented or still scaffolded: which member addresses the job is a property of the INPUT
/// SHAPE, so it does not wait for the handler. `GetArchiveMessage` and
/// `GetArchiveMessageContent` are not here: their `ArchivedMessageId` declares no constraint
/// at all, so no value of it is outside one and the framework refuses none of them.
const JOB_IDENTIFIER_MEMBERS: [(&str, &str); 8] = [
    ("GetArchiveExport", "ExportId"),
    ("StopArchiveExport", "ExportId"),
    ("GetArchiveSearch", "SearchId"),
    ("GetArchiveSearchResults", "SearchId"),
    ("StopArchiveSearch", "SearchId"),
    ("GetAddressListImportJob", "JobId"),
    ("StartAddressListImportJob", "JobId"),
    ("StopAddressListImportJob", "JobId"),
];

/// The member `operation` addresses its job by, or `None` for an operation that addresses no
/// job of this service — which is every other one, including the creates that MINT a job's id
/// rather than taking one.
pub(super) fn member_of(operation: &str) -> Option<&'static str> {
    JOB_IDENTIFIER_MEMBERS
        .iter()
        .find(|(served, _)| *served == operation)
        .map(|(_, member)| *member)
}

/// Every operation that names an ADD ON resource of this service by an identifier, against the
/// member it takes that identifier through, as the model spells it
/// (`smithy_query(query="operation",operation="GetAddonInstance,DeleteAddonInstance")`).
///
/// An Add On instance is addressed by `AddonInstanceId` (`@length 4..67`, `@pattern
/// ^ai-[a-zA-Z0-9]{1,64}$`), and this surface reads that id ITSELF rather than leaving it to
/// those bounds — which is what [`super::identifier_refusal`] states the refusal of. The
/// SUBSCRIPTION operations are not here: no recording says they answer alike, and a sentence
/// claimed for them would be this emulator's invention rather than the service's.
const ADDON_RESOURCE_MEMBERS: [(&str, &str); 2] = [
    ("GetAddonInstance", "AddonInstanceId"),
    ("DeleteAddonInstance", "AddonInstanceId"),
];

/// The member `operation` names an Add On resource by, or `None` for an operation that names
/// none.
pub(super) fn addon_resource_member_of(operation: &str) -> Option<&'static str> {
    ADDON_RESOURCE_MEMBERS
        .iter()
        .find(|(served, _)| *served == operation)
        .map(|(_, member)| *member)
}

/// Every operation whose input carries the RULES of a rule set, and so the actions whose role
/// this service reads
/// (`smithy_query(query="operation",operation="CreateRuleSet,UpdateRuleSet")`: both take
/// `Rules`, a list of `Rule`, each carrying `Actions`).
///
/// Which member of an action names that role, and what a value that is not one is refused
/// with, is `crate::state::rule_action_role`'s to state; this table is only which operations
/// can carry one.
const RULE_ACTION_OPERATIONS: [&str; 2] = ["CreateRuleSet", "UpdateRuleSet"];

/// Whether `operation` carries rule actions, and so a role this service reads.
pub(super) fn carries_rule_actions(operation: &str) -> bool {
    RULE_ACTION_OPERATIONS.contains(&operation)
}
