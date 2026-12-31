// SPDX-License-Identifier: CC0-1.0

//! The TAGS an application carries, and the ARN a caller names that application
//! by.
//!
//! An application is the one taggable resource of this service: the tagging
//! operations take an `AmazonResourceName` and the model's own documentation
//! names it "the ARN of the application"
//! (`smithy_query(query="operation",operation="TagResource")`). So the ARN is
//! resolved BACK to the application it names here — one reading, shared by every
//! operation that takes a `ResourceARN` — and the tag set itself is held on that
//! application's record, which is what makes a tag a create wrote and a tag a
//! `TagResource` call wrote one set rather than two.
//!
//! A tag key is unique per resource and carries exactly one value
//! (`smithy_query(query="shape",shape="Tag")`), so the set is keyed by key: a
//! second write of one key REPLACES its value instead of adding a second entry,
//! and the order a read reports is the key order the store holds.

use std::collections::BTreeMap;

use crate::ops::types::Tag;

/// The service segment of an application's ARN — this service's own signing
/// name, which is the namespace its resources are named in.
const SERVICE_NAMESPACE: &str = "applicationinsights";

/// What the resource portion of an application's ARN begins with: Application
/// Insights names an application after the resource group it was created over,
/// as `application/resource-group/<ResourceGroupName>`.
const APPLICATION_PATH: &str = "application/resource-group/";

/// How many tags one application holds.
///
/// AWS's own per-resource tag limit for an Application Insights application:
/// fifty. A write that would take an application past it is refused with
/// `TooManyTagsException` — "the number of the provided tags is beyond the
/// limit, or the number of total tags you are trying to attach to the specified
/// resource exceeds the limit"
/// (`smithy_query(query="shape",shape="TooManyTagsException")`) — and both
/// halves of that sentence are the same bound read two ways: a single request
/// carrying more than fifty tags, and a write taking an application beyond fifty.
///
/// The model's `TagList` `@length` 0..200
/// (`smithy_query(query="shape",shape="TagList")`) bounds ONE request's list,
/// not the set a resource holds, so it is the wider of the two and the boundary
/// validator refuses a list past it before a handler runs.
pub const TAG_QUOTA: usize = 50;

/// The ARN of the application created over `resource_group_name` in `region`.
///
/// Minted through the one ARN builder every resource of this emulator is named
/// by, so the ARN a caller tags an application with is the ARN every other
/// surface publishes for it.
pub fn application_arn(region: &str, resource_group_name: &str) -> String {
    ::engine::emulator_arn(
        SERVICE_NAMESPACE,
        region,
        &format!("{APPLICATION_PATH}{resource_group_name}"),
    )
}

/// The `ResourceGroupName` whose application `resource_arn` names — the key the
/// store holds that application under — and `None` for an ARN that names no
/// application of this account.
///
/// `arn:<partition>:applicationinsights:<region>:<account>:application/resource-group/<group>`
/// is the form [`application_arn`] mints, so it is the form read back, through
/// the one ARN parse every service reads its own resource ARNs with
/// ([`::service_common::arn::parse_of`]). What is REQUIRED beyond a well-formed
/// ARN of this vendor is what identifies the resource: the account (this
/// emulator serves one, and another account's resources are not the caller's)
/// and a non-empty group after the application path. The PARTITION and the
/// REGION are the deployment's rather than the resource's — the store keys an
/// application by its resource group alone, so nothing here could tell two
/// Regions' applications apart — so an ARN is not refused for naming either; a
/// store that ever keys an application per Region has to require the Region the
/// record was created in here.
pub fn tagged_resource_group(resource_arn: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse_of(resource_arn, SERVICE_NAMESPACE)?;
    if arn.account != ::engine::emulator_account_id() {
        return None;
    }
    let group = arn.resource.strip_prefix(APPLICATION_PATH)?;
    (!group.is_empty()).then_some(group)
}

/// The tag set a request's `Tags` list adds up to: the value each key carries,
/// with a repeated key holding the LAST value the list gave it, because a key
/// has exactly one value on a resource.
pub fn tag_set(tags: Vec<Tag>) -> BTreeMap<String, String> {
    tags.into_iter()
        .map(|tag| (tag.key, tag.value))
        .collect()
}

/// `tags` as the `TagList` every operation that reports an application's tags
/// returns, in key order.
pub fn tag_list(tags: &BTreeMap<String, String>) -> Vec<Tag> {
    tags.iter()
        .map(|(key, value)| Tag {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}

/// What this service answers a tagging request that would take an application
/// past [`TAG_QUOTA`] tags.
///
/// The emulator's OWN wording: no recording of this endpoint in reach carries
/// AWS's sentence for `TooManyTagsException`, and the model publishes none
/// either, so the sentence states the condition the error shape itself
/// documents — "the number of total tags you are trying to attach to the
/// specified resource exceeds the limit"
/// (`smithy_query(query="shape",shape="TooManyTagsException")`) — with the limit
/// [`TAG_QUOTA`] names. The refusal is reported under the modelled error code
/// and status whatever its phrasing; the member that names WHICH resource it is
/// about (`ResourceName`) carries the ARN from the request.
pub fn too_many_tags_message() -> String {
    format!(
        "The number of total tags you are trying to attach to the specified resource exceeds the limit of {TAG_QUOTA}."
    )
}

#[cfg(test)]
mod wire;

#[cfg(test)]
mod tests {
    use super::*;

    /// One submitted tag list and the set it adds up to: the case it names, the
    /// `Tags` a request carried and the `(key, value)` pairs a read reports.
    type TagSetRow<'s> = (&'s str, Vec<Tag>, Vec<(&'s str, &'s str)>);

    /// RULE: a tag key carries exactly one value on a resource, so a list that
    /// repeats a key collapses to that key's last value, and the set reports
    /// back as one tag per key.
    #[test]
    fn a_repeated_tag_key_holds_one_value() {
        let tag = |key: &str, value: &str| Tag {
            key: key.to_string(),
            value: value.to_string(),
        };
        // (case, the submitted list, the tags it reports back)
        let rows: Vec<TagSetRow<'_>> = vec![
            ("no tags at all", Vec::new(), Vec::new()),
            (
                "two distinct keys, reported in key order",
                vec![tag("owner", "team"), tag("env", "prod")],
                vec![("env", "prod"), ("owner", "team")],
            ),
            (
                "one key twice: the last value wins",
                vec![tag("env", "dev"), tag("env", "prod")],
                vec![("env", "prod")],
            ),
            (
                "a key whose value is empty, which the value member admits",
                vec![tag("owner", "")],
                vec![("owner", "")],
            ),
        ];

        for (case, submitted, expected) in rows {
            let reported: Vec<(String, String)> = tag_list(&tag_set(submitted))
                .into_iter()
                .map(|tag| (tag.key, tag.value))
                .collect();
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
