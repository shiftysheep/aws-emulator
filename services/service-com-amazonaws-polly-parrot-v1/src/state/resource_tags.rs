// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a caller-supplied ARN addresses, and what a tag set has to satisfy.
//!
//! The three tagging operations (`TagResource`, `UntagResource`,
//! `ListTagsForResource`) and the two operations that take `Tags` at creation time
//! (`PutLexicon`, `CreateVoice`) all answer by the same rules, so the rules live here
//! once rather than in five handlers:
//!
//! * an `AmazonResourceName` the model constrains by LENGTH alone has to be read as an
//!   ARN by the service, and reading it has TWO stages, which answer differently:
//!   * its FORM is a fact of the value alone, so it is judged as INPUT. A value that is
//!     not a well-formed ARN ([`service_common::arn`]) of this vendor naming a resource
//!     type these operations address ([`TAGGED_RESOURCE_TYPES`]) with an id could address
//!     nothing in any account, and is refused as a request-shape failure — the modelled
//!     `ValidationException`, worded [`malformed_resource_arn`];
//!   * one that IS such an ARN still has to name the account and Region of the request,
//!     and the model's own words for one that does not are
//!     `InvalidTagParameterException`: "Specify the ARN of a supported resource in the
//!     Amazon Web Services account and Region of the request."
//!
//!   Only an ARN that passes both reaches the store, where a resource that does not
//!   exist is `ResourceNotFoundException` — the third answer, and the distinction
//!   [`addressed_resource`] draws;
//! * a tag key may not sit in the prefix AWS reserves for its own tags
//!   ([`RESERVED_TAG_KEY_PREFIX`]); the model states the same rule for the one other
//!   key-value map it declares ("Don't use keys that start with `aws:`, which are
//!   reserved" — `CustomerManagedEncryption$EncryptionContext`). The key and value
//!   LENGTHS are modelled (`TagKey` is 1..128, `TagValue` 0..256), so the request
//!   boundary refuses those before a handler runs;
//! * a resource carries at most [`MAX_TAGS_PER_RESOURCE`] tags, which is the number
//!   `TooManyTagsException` states.
//!
//! Nothing here reads or writes the store: a resource's tags live on the resource
//! itself, so one read of a lexicon or a voice answers both what it is and how it is
//! tagged.

use std::collections::BTreeMap;

/// The `ResourceType` of a pronunciation lexicon.
pub const RESOURCE_TYPE_LEXICON: &str = "lexicon";
/// The `ResourceType` of a custom voice.
pub const RESOURCE_TYPE_VOICE: &str = "voice";

/// The ARN namespace of this service — the `arnNamespace` its model publishes, which is
/// the third field of every ARN it mints and the only one it addresses a resource
/// through.
pub const ARN_VENDOR: &str = "polly";

/// The most tags one resource carries.
///
/// Not a number this emulator chooses: `TooManyTagsException` states it — "The maximum
/// number of tags that can be applied to a resource is 50" — so a request that would
/// leave a resource holding more than this is refused with that error.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The tag-key prefix AWS reserves for its own tags.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The resource types the three tagging operations ADDRESS: the pronunciation lexicon.
///
/// OBSERVED: a well-formed custom-voice ARN — the `voice/<id>` form `Voice$Arn`'s own
/// pattern states — is not looked up by these operations at all but refused as a
/// malformed tagging ARN (recorded trace `polly-unknown-voice-arn-tagging-refused`,
/// which earns the request-shape refusal [`malformed_resource_arn`] states), while a
/// lexicon ARN of the same account and Region naming no stored lexicon IS looked up and
/// comes back as a lookup miss. So the lexicon is the resource whose ARN these
/// operations read, whatever `TagResource$ResourceArn`'s documentation says about custom
/// voices: a custom voice's tags are the ones its `CreateVoice` call set, and they live
/// on the voice ([`crate::state::StoredCustomVoice`]) as a lexicon's live on the
/// lexicon.
pub const TAGGED_RESOURCE_TYPES: [&str; 1] = [RESOURCE_TYPE_LEXICON];

/// Every resource type of this service that HOLDS tags, whoever set them: the lexicon and
/// the custom voice.
///
/// Wider than [`TAGGED_RESOURCE_TYPES`], which is the set the three tagging operations read
/// an ARN as, and for a different question: what a resource's tags ANSWER, rather than which
/// ARN those operations address. The authorization gate asks the wider question, because
/// `aws:ResourceTag/<key>` is answered from the tags a resource holds whichever operation
/// addresses it ([`crate::service::authorization`]).
pub const TAGGABLE_RESOURCE_TYPES: [&str; 2] = [RESOURCE_TYPE_LEXICON, RESOURCE_TYPE_VOICE];

/// How the model spells the member every tagging operation carries the ARN in, which is
/// the name its refusal states and the name the modelled `fields` list carries.
pub const RESOURCE_ARN_MEMBER: &str = "ResourceArn";

/// What is wrong with a `ResourceArn` that is not an ARN of a resource these operations
/// address: one fixed sentence with no variable part.
///
/// The value could not be READ, so there is nothing of it to report back — what the
/// caller has to correct is the form of the input rather than which resource it named.
pub const MALFORMED_RESOURCE_ARN: &str = "Invalid ARN format.";

/// Why a tagging operation cannot address the resource a `ResourceArn` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaddressableResourceArn {
    /// The value is not an ARN of a resource these operations address: not a well-formed
    /// ARN, not this service's namespace, or naming no resource type they tag. A fact of
    /// the VALUE, so it holds in every account — a request-shape failure
    /// ([`malformed_resource_arn`]).
    Malformed,
    /// Such an ARN, naming another account or another Region than the request's. The
    /// form is right and the resource is simply not one this request can address, which
    /// is what `InvalidTagParameterException` states.
    OtherAccountOrRegion,
}

/// The resource `arn` addresses in `region`, or why it addresses none.
///
/// The two refusals are deliberately different answers, and neither says anything about
/// whether a resource EXISTS: an ARN that passes here still has to be looked up, and a
/// lookup that finds nothing is `ResourceNotFoundException`.
pub fn addressed_resource(
    arn: &str,
    region: &str,
) -> Result<AddressedResource, UnaddressableResourceArn> {
    addressed_resource_of_type(arn, region, &TAGGED_RESOURCE_TYPES)
}

/// The same reading, over the resource types `types` rather than the ones the tagging
/// operations address.
///
/// The ONE reading of an ARN of this service, so a caller asking about a wider set of
/// resource types ([`TAGGABLE_RESOURCE_TYPES`]) reads the account, the Region, the vendor
/// and the id by the same rules the tagging operations do.
pub fn addressed_resource_of_type(
    arn: &str,
    region: &str,
    types: &[&'static str],
) -> Result<AddressedResource, UnaddressableResourceArn> {
    let parsed = ::service_common::arn::parse(arn).ok_or(UnaddressableResourceArn::Malformed)?;
    if parsed.vendor != ARN_VENDOR {
        return Err(UnaddressableResourceArn::Malformed);
    }
    let resource_type = types
        .iter()
        .copied()
        .find(|tagged| *tagged == parsed.resource_type())
        .ok_or(UnaddressableResourceArn::Malformed)?;
    // Every ARN this service mints writes the resource as `<type>/<id>`, so the id is
    // what follows the one separator; an ARN carrying the type alone addresses no
    // single resource.
    let id = parsed
        .resource
        .strip_prefix(resource_type)
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|id| !id.is_empty())
        .ok_or(UnaddressableResourceArn::Malformed)?;
    if parsed.region != region || parsed.account != ::engine::emulator_account_id() {
        return Err(UnaddressableResourceArn::OtherAccountOrRegion);
    }
    Ok(AddressedResource {
        resource_type,
        id: id.to_string(),
    })
}

/// How a tagging operation refuses a `ResourceArn` whose FORM it could not read: the
/// modelled `ValidationException`, in the envelope this service words a refusal of one
/// unreadable member with ([`crate::service::validation::unreadable_member_refusal`]).
///
/// Stated before the account's resources are consulted, because it rests on the value
/// alone. All three tagging operations state it, so a reader and the two writers refuse
/// one value identically.
#[must_use]
pub fn malformed_resource_arn() -> crate::ops::types::ValidationException {
    crate::service::validation::unreadable_member_refusal(
        RESOURCE_ARN_MEMBER,
        MALFORMED_RESOURCE_ARN,
    )
}

/// Which resource of this service an ARN addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressedResource {
    /// The `ResourceType` the ARN names, one of [`TAGGED_RESOURCE_TYPES`].
    pub resource_type: &'static str,
    /// The resource's own identifier — a lexicon's name, a custom voice's id.
    pub id: String,
}

/// Whether every key of `tags` is one a caller may set.
pub fn tag_keys_are_settable<'a>(keys: impl IntoIterator<Item = &'a String>) -> bool {
    keys.into_iter()
        .all(|key| !key.starts_with(RESERVED_TAG_KEY_PREFIX))
}

/// The tag set a resource already holding `existing` is left with after `incoming` is
/// applied, or `None` when that would pass [`MAX_TAGS_PER_RESOURCE`].
///
/// "Existing tags on a resource are not changed" by a tag that is not in the request
/// (`TagResource`), and a key already on the resource is overwritten rather than added,
/// so what the limit counts is the UNION of the two key sets.
pub fn tags_after_adding(
    existing: &BTreeMap<String, String>,
    incoming: &std::collections::HashMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut merged = existing.clone();
    for (key, value) in incoming {
        merged.insert(key.clone(), value.clone());
    }
    (merged.len() <= MAX_TAGS_PER_RESOURCE).then_some(merged)
}

/// The tags a resource reports: the stored set, or `None` when it carries none.
///
/// `TagMap` is declared with a minimum length of one entry, so the empty tag set is an
/// ABSENT member rather than an empty object — the same rule every optional list member
/// of this service's reported shapes follows ([`crate::state::reported_list`]).
pub fn reported_tags(
    tags: &BTreeMap<String, String>,
) -> Option<std::collections::HashMap<String, String>> {
    (!tags.is_empty()).then(|| {
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an ARN that is not one of a resource these operations address — not a
    /// well-formed ARN, not this vendor's, or naming a resource type they do not tag — is
    /// refused on its FORM; one whose form is right and whose account or Region is not
    /// the request's is refused as a resource this request cannot address; and only an
    /// ARN that passes both addresses a resource.
    ///
    /// The rows span the forms a value can be wrong in and the two refusals: the ARN
    /// grammar, the vendor, the resource type, the id, the Region and the account.
    #[test]
    fn only_a_tagged_resource_arn_of_this_account_and_region_addresses_anything() {
        let region = "eu-west-1";
        let account = ::engine::emulator_account_id();
        let rows: &[(&str, String, Result<AddressedResource, UnaddressableResourceArn>)] = &[
            (
                "a lexicon of this account and Region",
                format!("arn:aws:polly:{region}:{account}:lexicon/Colors"),
                Ok(AddressedResource {
                    resource_type: RESOURCE_TYPE_LEXICON,
                    id: "Colors".to_string(),
                }),
            ),
            (
                "the id is everything after the one separator",
                format!("arn:aws:polly:{region}:{account}:lexicon/Colors/Nested"),
                Ok(AddressedResource {
                    resource_type: RESOURCE_TYPE_LEXICON,
                    id: "Colors/Nested".to_string(),
                }),
            ),
            (
                "a custom voice, whose ARN these operations do not read",
                format!("arn:aws:polly:{region}:{account}:voice/vc-9a8fa85dd3"),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "another Region's lexicon",
                format!("arn:aws:polly:us-east-1:{account}:lexicon/Colors"),
                Err(UnaddressableResourceArn::OtherAccountOrRegion),
            ),
            (
                "another account's lexicon",
                format!("arn:aws:polly:{region}:111122223333:lexicon/Colors"),
                Err(UnaddressableResourceArn::OtherAccountOrRegion),
            ),
            (
                "another vendor's resource",
                format!("arn:aws:s3:{region}:{account}:lexicon/Colors"),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "a resource type this service does not tag",
                format!("arn:aws:polly:{region}:{account}:synthesisTask/abc"),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "the resource type with no id",
                format!("arn:aws:polly:{region}:{account}:lexicon"),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "the resource type with an empty id",
                format!("arn:aws:polly:{region}:{account}:lexicon/"),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "not an ARN at all",
                "Colors".to_string(),
                Err(UnaddressableResourceArn::Malformed),
            ),
            (
                "an ARN missing its fields",
                "arn:aws:polly:lexicon/Colors".to_string(),
                Err(UnaddressableResourceArn::Malformed),
            ),
        ];

        for (case, arn, expected) in rows {
            let actual = addressed_resource(arn, region);
            assert_eq!(
                actual, *expected,
                "case {case:?}: ARN {arn:?} addressed {actual:?}"
            );
        }
    }

    /// RULE: the refusal a value whose form could not be read earns names the member the
    /// model declares, the same name in the sentence and in the modelled `fields` list,
    /// and carries the reason for a field failure.
    #[test]
    fn a_malformed_arn_refusal_names_the_member_and_the_form() {
        let refusal = malformed_resource_arn();
        assert_eq!(
            refusal.message,
            format!(
                "1 validation error detected: Invalid {RESOURCE_ARN_MEMBER} parameter\n\n\
                 {RESOURCE_ARN_MEMBER}: {MALFORMED_RESOURCE_ARN}"
            ),
            "the refusal must state the member and what is wrong with it"
        );
        assert_eq!(
            refusal.reason,
            crate::service::validation::REASON_FIELD_VALIDATION_FAILED,
            "a member that failed validation carries the model's field reason"
        );
        let fields = refusal.fields.expect("the failing field is reported");
        assert_eq!(
            fields
                .iter()
                .map(|field| (field.name.as_str(), field.message.as_str()))
                .collect::<Vec<(&str, &str)>>(),
            vec![(RESOURCE_ARN_MEMBER, MALFORMED_RESOURCE_ARN)],
            "exactly the one failing member is named, got {fields:?}"
        );
    }

    /// RULE: the limit counts the union of the stored and the requested keys, so
    /// overwriting a key adds nothing to the count.
    #[test]
    fn the_tag_limit_counts_the_union_of_the_stored_and_requested_keys() {
        let full: BTreeMap<String, String> = (0..MAX_TAGS_PER_RESOURCE)
            .map(|i| (format!("key{i}"), i.to_string()))
            .collect();

        let overwrite: std::collections::HashMap<String, String> =
            [("key0".to_string(), "new".to_string())].into_iter().collect();
        let merged = tags_after_adding(&full, &overwrite)
            .expect("overwriting a stored key adds no entry, so the limit holds");
        assert_eq!(
            merged.len(),
            MAX_TAGS_PER_RESOURCE,
            "overwriting must not change the count, got {merged:?}"
        );
        assert_eq!(
            merged.get("key0").map(String::as_str),
            Some("new"),
            "the requested value must replace the stored one, got {merged:?}"
        );

        let one_more: std::collections::HashMap<String, String> =
            [("extra".to_string(), String::new())].into_iter().collect();
        assert_eq!(
            tags_after_adding(&full, &one_more),
            None,
            "one key beyond the limit must be refused"
        );
        assert!(
            tags_after_adding(&BTreeMap::new(), &one_more).is_some(),
            "a resource with no tags takes the same key"
        );
    }

    /// RULE: a key in the reserved prefix is not one a caller may set; everything else
    /// is.
    #[test]
    fn a_reserved_key_is_not_settable() {
        for (case, keys, expected) in [
            ("an ordinary key", vec!["Project".to_string()], true),
            ("a key naming aws without the colon", vec!["aws".to_string()], true),
            ("a reserved key", vec!["aws:created-by".to_string()], false),
            (
                "one reserved key among settable ones",
                vec!["Project".to_string(), "aws:cloudformation:stack".to_string()],
                false,
            ),
            ("no keys at all", Vec::new(), true),
        ] {
            assert_eq!(
                tag_keys_are_settable(keys.iter()),
                expected,
                "case {case:?}: wrong verdict for {keys:?}"
            );
        }
    }

    /// RULE: the empty tag set is an absent member, not an empty map.
    #[test]
    fn no_tags_is_an_absent_member() {
        assert_eq!(
            reported_tags(&BTreeMap::new()),
            None,
            "a resource with no tags reports no map at all"
        );
        let one: BTreeMap<String, String> =
            [("Project".to_string(), "Parrot".to_string())].into_iter().collect();
        assert_eq!(
            reported_tags(&one).map(|tags| tags.len()),
            Some(1),
            "a tagged resource reports its tags"
        );
    }
}
