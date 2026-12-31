// SPDX-License-Identifier: CC0-1.0

//! The INSTANCE TYPE SPECIFICATION one AMI carries: the stored reading of
//! `Image$InstanceTypeSpecification` that `ReplaceImageInstanceTypeSpecification` writes and
//! takes away again, the constraints its request members publish, and the one evaluation a
//! launch asks it.
//!
//! "Describes the instance type compatibility rules for an AMI, including lists of supported
//! and unsupported instance type patterns" (`InstanceTypeSpecification`) is a fact OF the
//! image, so it is held on the stored [`Image`] itself
//! ([`ComAmazonawsEc2Amazonec2State::set_image_instance_type_specification`], the one writer
//! of that member) rather than in a second map beside it: every read of the image —
//! `DescribeImages` clones the stored shape — then reports what the last such call left, and
//! a request that omits the specification takes the member away again.
//!
//! What a request may ASK for is bounded here too, because the write and the launch read the
//! same entries: each entry is held to the form its member publishes
//! ([`instance_type_entry_is_well_formed`]), no entry may carry consecutive wildcards, and no
//! entry may repeat within a list or across the two
//! ([`requested_instance_type_specification`], which reads the request into the shape the
//! store holds).
//!
//! What the specification DECIDES is the one question a launch asks
//! ([`instance_type_specification_admits`]): "when you launch an instance using RunInstances,
//! Amazon EC2 validates the requested instance type against the AMI's instance type
//! specification" (`ReplaceImageInstanceTypeSpecification`), so the rule lives beside the
//! write rather than in the launch, and the entries are matched with the wildcard the member
//! documents through this crate's one wildcard matcher ([`super::filter_value_matches`]).
//!
//! The entries are caller-chosen text, so a stored specification is charged against the byte
//! budget this crate's stores share ([`super::MAX_STORED_BYTES`], through
//! [`instance_type_specification_bytes`]) and given back when the specification is replaced
//! or removed: without that charge a caller could rewrite one image's specification without
//! bound.

use std::collections::BTreeSet;

use crate::ops::types::{
    Image, InstanceTypeItem, InstanceTypeSpecification, InstanceTypeSpecificationRequest,
};
use crate::scaffolded::Scaffolded;

use super::{
    ComAmazonawsEc2Amazonec2State, INVALID_PARAMETER, echoed_resource_id, invalid_parameter_value,
};

/// How the entries a request sends for the SUPPORTED list are named back to the caller: the
/// path the request-parameter layer of this service already names that member by — the
/// specification's own member and the list's, each with a lower-case initial
/// ([`super::parameter_path`]) — so the clause a handler words and the clause the boundary
/// words for the same member cannot be spelled two ways.
pub const SUPPORTED_INSTANCE_TYPES_PARAMETER: &str =
    "instanceTypeSpecification.supportedInstanceTypes";

/// How the entries of the UNSUPPORTED list are named back to the caller, pathed the same way
/// (`InstanceTypeSpecificationRequest$UnsupportedInstanceTypes`).
pub const UNSUPPORTED_INSTANCE_TYPES_PARAMETER: &str =
    "instanceTypeSpecification.unsupportedInstanceTypes";

/// The fewest characters one instance type entry may carry: "each entry must be 1-24
/// characters" (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`).
///
/// The model's own `@length` on the entry admits an EMPTY string (`InstanceTypeItemRequest`,
/// `min` 0), so the lower bound the member documents is the operation's to enforce: an empty
/// entry names no instance type and no pattern. The UPPER bound the model does declare, so a
/// longer entry is refused by the request walk before this handler runs.
pub const MIN_INSTANCE_TYPE_ENTRY_CHARS: usize = 1;

/// The most characters one instance type entry may carry (see
/// [`MIN_INSTANCE_TYPE_ENTRY_CHARS`]), which is also the entry's modelled `@length` maximum.
pub const MAX_INSTANCE_TYPE_ENTRY_CHARS: usize = 24;

/// The form one instance type entry has to take: "each entry must be 1-24 characters and
/// match the pattern `^[A-Za-z0-9_.*-]+$`"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`), published in the refusal of an
/// entry outside it so a caller is told which form the value has to satisfy.
pub const INSTANCE_TYPE_ENTRY_PATTERN: &str = "^[A-Za-z0-9_.*-]+$";

/// The wildcard an entry may carry: "you can specify instance type names or use wildcard
/// patterns (for example, `t3.*`)"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`).
pub const INSTANCE_TYPE_ENTRY_WILDCARD: char = '*';

/// Two wildcards in a row, which no entry may carry: "consecutive wildcard characters (`**`)
/// are not allowed" (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`).
pub const INSTANCE_TYPE_ENTRY_CONSECUTIVE_WILDCARDS: &str = "**";

/// Whether `entry` is inside the form an instance type entry takes: between
/// [`MIN_INSTANCE_TYPE_ENTRY_CHARS`] and [`MAX_INSTANCE_TYPE_ENTRY_CHARS`] characters, every
/// one of them inside [`INSTANCE_TYPE_ENTRY_PATTERN`]'s class — an ASCII letter or digit, an
/// underscore, a dot, the wildcard or a hyphen.
///
/// The pattern is read CHARACTER BY CHARACTER rather than compiled: its class is a fixed set
/// of ASCII characters, so a reading of it cannot drift from the published pattern the refusal
/// quotes.
pub fn instance_type_entry_is_well_formed(entry: &str) -> bool {
    instance_type_entry_length_is_admitted(entry)
        && entry.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '_' | '.' | '-' | INSTANCE_TYPE_ENTRY_WILDCARD)
        })
}

/// Whether `entry` carries a number of characters an instance type entry takes: between
/// [`MIN_INSTANCE_TYPE_ENTRY_CHARS`] and [`MAX_INSTANCE_TYPE_ENTRY_CHARS`] of them.
///
/// The LENGTH half of the form above, asked on its own because EC2 words that half of the rule
/// in ONE sentence of its own ([`instance_type_name_length_message`]), whichever end of the
/// bound an entry falls outside: the upper bound is the one the model declares, so the
/// boundary's walk refuses a longer entry before a handler runs and answers the same sentence,
/// while the lower bound the member documents is left to the reader below (the model's own
/// `@length` admits an empty entry).
pub fn instance_type_entry_length_is_admitted(entry: &str) -> bool {
    let length = entry.chars().count();
    (MIN_INSTANCE_TYPE_ENTRY_CHARS..=MAX_INSTANCE_TYPE_ENTRY_CHARS).contains(&length)
}

/// Whether the member the constraint walk reports at `path` is one ENTRY of an AMI's instance
/// type specification — of either list, pathed through its 1-based position.
///
/// The LIST's own path is not one of them: a list given more entries than its own `@length`
/// admits is a different rule, and keeps its own answer ([`is_image_instance_type_list`]).
pub fn is_image_instance_type_entry(path: &str) -> bool {
    [
        SUPPORTED_INSTANCE_TYPES_PARAMETER,
        UNSUPPORTED_INSTANCE_TYPES_PARAMETER,
    ]
    .iter()
    .any(|list| path.starts_with(&format!("{list}.")))
}

/// How many entries ONE list of a specification may carry: "maximum 100 entries"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`), which is also the `@length`
/// maximum the member declares — so a request past it is refused by the boundary's walk before
/// this handler runs, over the sentence below.
pub const MAX_INSTANCE_TYPE_ENTRIES: usize = 100;

/// Whether `path` names one of the two LISTS of an AMI's instance type specification itself,
/// rather than an entry of one ([`is_image_instance_type_entry`]): the member a count bound is
/// reported against.
pub fn is_image_instance_type_list(path: &str) -> bool {
    [
        SUPPORTED_INSTANCE_TYPES_PARAMETER,
        UNSUPPORTED_INSTANCE_TYPES_PARAMETER,
    ]
    .contains(&path)
}

/// How EC2 states a specification list given more entries than the member admits: `The number of
/// instance types exceeds the maximum limit. You can specify up to <maximum> instance types in a
/// single request.`
///
/// The whole sentence pair is fixed text and the one variable part is the LIMIT, which is the
/// maximum the member's own `@length` publishes — read off the violation where the boundary
/// words this refusal, so a member with another bound is refused with its own and no count the
/// request sent is written into it.
pub fn instance_type_list_limit_message(maximum: usize) -> String {
    format!(
        "The number of instance types exceeds the maximum limit. You can specify up to \
         {maximum} instance types in a single request."
    )
}

/// Refuse a specification list carrying more entries than the member admits: HTTP 400
/// [`INVALID_PARAMETER`] — the code EC2 answers for this member's rules — over the sentence
/// above.
pub fn too_many_instance_type_entries<E>(maximum: usize) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        instance_type_list_limit_message(maximum),
    )
}

/// How EC2 states an instance type name outside the length an entry takes: `Invalid instance
/// type name length. Ensure each instance type name is between <min> and <max> characters.`
///
/// The sentence states the RULE rather than the value, so nothing of the request is echoed into
/// it, and `maximum` is the bound the member's own `@length` publishes — read off the violation
/// where the boundary words this refusal, so a member with another bound is refused with its
/// own.
pub fn instance_type_name_length_message(maximum: usize) -> String {
    format!(
        "Invalid instance type name length. Ensure each instance type name is between \
         {MIN_INSTANCE_TYPE_ENTRY_CHARS} and {maximum} characters."
    )
}

/// Refuse an instance type entry whose LENGTH is outside what the member takes: HTTP 400
/// [`INVALID_PARAMETER`] — the code EC2 answers for this parameter rather than the
/// model-constraint code the framework's walk would report — with the sentence above.
///
/// The one definition of that refusal, so the entry a handler reads and the entry the boundary's
/// walk refuses carry one code and one wording.
pub fn invalid_instance_type_name_length<E>(maximum: usize) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        instance_type_name_length_message(maximum),
    )
}

/// How EC2 states an instance type name whose CHARACTERS fall outside the set its member
/// publishes: `The instance type name isn't valid. Names can contain only alphanumeric
/// characters ( A-Za-z0-9 ), underscores ( _ ), periods ( . ), asterisks ( * ), and hyphens
/// ( - ).`
///
/// Entirely FIXED text: the sentence states the set the name is held to — the one
/// [`INSTANCE_TYPE_ENTRY_PATTERN`] publishes, spelled out character class by character class —
/// and names neither the value the request sent nor the member it arrived under, so nothing of
/// the request is echoed into it.
pub const INVALID_INSTANCE_TYPE_NAME_CHARACTERS_MESSAGE: &str =
    "The instance type name isn't valid. Names can contain only alphanumeric characters \
     ( A-Za-z0-9 ), underscores ( _ ), periods ( . ), asterisks ( * ), and hyphens ( - ).";

/// How EC2 states an instance type name carrying two wildcards in a row: `The instance type
/// name isn't valid. Consecutive wildcards ( * ) are not allowed.`
///
/// Entirely fixed text as well, stating the clause the member words that rule in
/// ("consecutive wildcard characters (`**`) are not allowed" —
/// `InstanceTypeSpecificationRequest$SupportedInstanceTypes`) and echoing no part of the
/// request.
pub const CONSECUTIVE_INSTANCE_TYPE_WILDCARDS_MESSAGE: &str =
    "The instance type name isn't valid. Consecutive wildcards ( * ) are not allowed.";

/// Refuse an instance type entry whose characters fall outside the form its member publishes:
/// HTTP 400 [`INVALID_PARAMETER`] — the code EC2 answers for every way one of these names is
/// not a name — over the one sentence it states that half of the form in
/// ([`INVALID_INSTANCE_TYPE_NAME_CHARACTERS_MESSAGE`]).
///
/// The LENGTH half of that form is refused on its own, in the sentence EC2 words for it
/// ([`invalid_instance_type_name_length`]), so this answers the entries whose characters are at
/// fault and reports no bound the entry did not violate.
pub fn invalid_instance_type_entry<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        INVALID_INSTANCE_TYPE_NAME_CHARACTERS_MESSAGE,
    )
}

/// Refuse an instance type entry carrying two wildcards in a row: HTTP 400
/// [`INVALID_PARAMETER`] — the same code every other way one of these names is not a name
/// carries — over the sentence EC2 states that clause in
/// ([`CONSECUTIVE_INSTANCE_TYPE_WILDCARDS_MESSAGE`]).
pub fn consecutive_instance_type_wildcards<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        CONSECUTIVE_INSTANCE_TYPE_WILDCARDS_MESSAGE,
    )
}

/// How EC2 states an instance type name the request already sent: `The instance type name isn't
/// valid. Duplicate instance type names are not allowed.`
///
/// Fixed text in the family's own opener: "entries must be unique within each list and across
/// both lists; duplicate entries cause the request to fail"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`) is stated as the rule the second
/// mention of a name breaks, with no part of the request in it.
pub const DUPLICATE_INSTANCE_TYPE_NAME_MESSAGE: &str =
    "The instance type name isn't valid. Duplicate instance type names are not allowed.";

/// Refuse an instance type entry the request already sent: HTTP 400 [`INVALID_PARAMETER`] — the
/// code every rule of this member is refused under — over the sentence above.
pub fn duplicate_instance_type_entry<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        DUPLICATE_INSTANCE_TYPE_NAME_MESSAGE,
    )
}

/// Read the specification a request asks to set into the shape the store holds, refusing any
/// entry outside what the members publish.
///
/// The three rules, each asked of the entries of BOTH lists in the order the request carries
/// them, because each is a fact of the request alone: the form
/// ([`instance_type_entry_is_well_formed`]), the consecutive-wildcard clause, and uniqueness
/// "within each list and across both lists" — which is why the entries seen so far are
/// carried across the two lists rather than checked per list.
///
/// `Ok(None)` is a request that sets NO specification: "to remove an existing instance type
/// specification, omit the `InstanceTypeSpecification` parameter or set it to null"
/// (`ReplaceImageInstanceTypeSpecificationRequest$InstanceTypeSpecification`). A
/// specification whose two lists are both empty is the same request on this wire: the EC2
/// query protocol sends a list as its numbered entries, so a specification with no entry at
/// all is indistinguishable from one the request left out, and "no specification set — all
/// instance types are allowed" is what either asks for.
pub fn requested_instance_type_specification<E>(
    requested: Option<&InstanceTypeSpecificationRequest>,
) -> Result<Option<InstanceTypeSpecification>, Scaffolded<E>> {
    let Some(requested) = requested else {
        return Ok(None);
    };
    let supported = requested.supported_instance_types.as_deref().unwrap_or(&[]);
    let unsupported = requested
        .unsupported_instance_types
        .as_deref()
        .unwrap_or(&[]);
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for entries in [supported, unsupported] {
        // How many entries the LIST carries, before any entry of it is read: "maximum 100
        // entries" is a rule about the list rather than about one name, so it is answered in
        // the sentence EC2 words for that rule — the one the boundary's walk answers for a list
        // past the `@length` the member declares, so a caller reads one code and one wording
        // whichever side of dispatch counted the entries.
        if entries.len() > MAX_INSTANCE_TYPE_ENTRIES {
            return Err(too_many_instance_type_entries(MAX_INSTANCE_TYPE_ENTRIES));
        }
        for entry in entries {
            // The LENGTH of the entry first, because EC2 words that half of the form in one
            // sentence of its own at either end of the bound — the one the boundary's walk
            // answers for an entry past the `@length` the model declares
            // ([`invalid_instance_type_name_length`]), so a caller reads one code and one
            // wording whichever side of dispatch measured the entry. Every other way an entry
            // can fall outside the form keeps the clause that states the whole form.
            if !instance_type_entry_length_is_admitted(entry) {
                return Err(invalid_instance_type_name_length(
                    MAX_INSTANCE_TYPE_ENTRY_CHARS,
                ));
            }
            if !instance_type_entry_is_well_formed(entry) {
                return Err(invalid_instance_type_entry());
            }
            if entry.contains(INSTANCE_TYPE_ENTRY_CONSECUTIVE_WILDCARDS) {
                return Err(consecutive_instance_type_wildcards());
            }
            if !seen.insert(entry.as_str()) {
                return Err(duplicate_instance_type_entry());
            }
        }
    }
    if supported.is_empty() && unsupported.is_empty() {
        return Ok(None);
    }
    Ok(Some(InstanceTypeSpecification {
        supported_instance_types: instance_type_items(supported),
        unsupported_instance_types: instance_type_items(unsupported),
    }))
}

/// `entries` as the stored list of [`InstanceTypeItem`]s, or `None` when the request sent
/// none: a list with no entry is a list the specification does not set, which is what the
/// evaluation below reads an absent member as.
fn instance_type_items(entries: &[String]) -> Option<Vec<InstanceTypeItem>> {
    if entries.is_empty() {
        return None;
    }
    Some(
        entries
            .iter()
            .map(|entry| InstanceTypeItem {
                instance_type: Some(entry.clone()),
            })
            .collect(),
    )
}

/// The entries one list of a stored specification names, leaving out an item that names no
/// instance type at all.
fn specified_entries(items: Option<&[InstanceTypeItem]>) -> Vec<&str> {
    items
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item.instance_type.as_deref())
        .collect()
}

/// The caller-chosen bytes one stored specification retains: the entries of both its lists.
pub fn instance_type_specification_bytes(specification: &InstanceTypeSpecification) -> usize {
    [
        specification.supported_instance_types.as_deref(),
        specification.unsupported_instance_types.as_deref(),
    ]
    .into_iter()
    .flat_map(|items| specified_entries(items))
    .fold(0usize, |total, entry| total.saturating_add(entry.len()))
}

/// Does `specification` admit a launch of `instance_type`?
///
/// The evaluation the operation that writes a specification publishes, in full: "no
/// specification set — all instance types are allowed. Only `UnsupportedInstanceTypes` set —
/// all instance types are allowed except those that match the unsupported list.
/// `SupportedInstanceTypes` set — the instance type must match the supported list and must not
/// match the unsupported list" (`ReplaceImageInstanceTypeSpecification`). So an entry of the
/// unsupported list always excludes, and the supported list restricts only when it holds
/// entries at all.
///
/// Each entry is matched as a PATTERN, "instance type entries support wildcard patterns using
/// `*` (for example, `t3.*` matches all `t3` sizes)", through this crate's one wildcard
/// matcher ([`super::filter_value_matches`]) — an entry with no wildcard is a literal there,
/// so a plain instance type name matches only itself.
pub fn instance_type_specification_admits(
    specification: &InstanceTypeSpecification,
    instance_type: &str,
) -> bool {
    let matches = |entry: &&str| super::filter_value_matches(entry, instance_type);
    if specified_entries(specification.unsupported_instance_types.as_deref())
        .iter()
        .any(matches)
    {
        return false;
    }
    let supported = specified_entries(specification.supported_instance_types.as_deref());
    supported.is_empty() || supported.iter().any(matches)
}

/// Refuse a launch of an instance type the AMI's own specification does not admit: HTTP 400
/// `InvalidParameterCombination` — "if the instance type is not compatible, the request fails
/// with an `InvalidParameterCombination` error"
/// (`ReplaceImageInstanceTypeSpecification`) — naming the type the launch asked for and the
/// image whose specification refuses it, the two values the caller has to reconcile. The code
/// is that class because each value is valid alone and only the pair cannot be served.
pub fn unsupported_launch_instance_type<E>(image_id: &str, instance_type: &str) -> Scaffolded<E> {
    Scaffolded::invalid_parameter_combination(format!(
        "The instance type '{instance_type}' is not compatible with the instance type \
         specification of image {image}",
        instance_type = echoed_resource_id(instance_type),
        image = echoed_resource_id(image_id),
    ))
}

/// Refuse setting a specification on an AMI that is sold through Amazon Web Services
/// Marketplace: HTTP 400 `InvalidParameterValue`, worded the way the other rule this crate
/// reads off an image's product codes is (`ModifyImageAttribute`'s public-sharing refusal) —
/// "you cannot set an instance type specification on an AMI that is listed in Amazon Web
/// Services Marketplace" (`ReplaceImageInstanceTypeSpecification`), which is a fact of the
/// image rather than of the request.
pub fn image_sells_through_marketplace<E>(image_id: &str) -> Scaffolded<E> {
    invalid_parameter_value(format!(
        "Image {image} has Amazon Web Services Marketplace product codes and cannot have an \
         instance type specification",
        image = echoed_resource_id(image_id),
    ))
}

impl ComAmazonawsEc2Amazonec2State {
    /// Write `specification` onto the AMI `image_id` — `None` takes the specification away —
    /// and answer whether there was such an image to write to.
    ///
    /// The ONE writer of that member, so every change keeps the specification in the same
    /// place and every read of the image reports what the last change left. The entries it
    /// retains are charged against the same budget every other stored string is charged
    /// against, as a NET change: the specification that leaves is refunded and the one that
    /// arrives is charged, so repeated changes cannot leak the budget.
    pub fn set_image_instance_type_specification(
        &mut self,
        image_id: &str,
        specification: Option<InstanceTypeSpecification>,
    ) -> bool {
        let Some(image) = self.images.get_mut(image_id) else {
            return false;
        };
        let refund = image
            .instance_type_specification
            .as_ref()
            .map_or(0, instance_type_specification_bytes);
        let charge = specification
            .as_ref()
            .map_or(0, instance_type_specification_bytes);
        image.instance_type_specification = specification;
        self.release_stored_bytes(refund);
        self.add_stored_bytes(charge);
        true
    }

    /// The `InstanceTypeSpecification` the AMI `image_id` carries, as the store holds it:
    /// `None` for an image with no specification, or no image at all.
    ///
    /// The read-back a change answers from, so what a caller is told is the specification a
    /// later `DescribeImages` of the same image reports.
    pub fn image_instance_type_specification(
        &self,
        image_id: &str,
    ) -> Option<InstanceTypeSpecification> {
        self.images
            .get(image_id)
            .and_then(|image| image.instance_type_specification.clone())
    }

    /// Does the AMI `image_id` admit a launch of `instance_type`?
    ///
    /// THE ONE place a launch's AMI and its instance type are weighed against the image's own
    /// compatibility rules, the way [`Self::launch_architecture_mismatch`] is the one place
    /// they are weighed against its architecture: "when you launch an instance using
    /// RunInstances, Amazon EC2 validates the requested instance type against the AMI's
    /// instance type specification" (`ReplaceImageInstanceTypeSpecification`).
    ///
    /// `true` for an image this store holds no record of and for one carrying no
    /// specification: "no specification set — all instance types are allowed", so a refusal
    /// is grounded in what the store holds.
    pub fn image_admits_launch_instance_type(&self, image_id: &str, instance_type: &str) -> bool {
        match self
            .images
            .get(image_id)
            .and_then(|image: &Image| image.instance_type_specification.as_ref())
        {
            Some(specification) => instance_type_specification_admits(specification, instance_type),
            None => true,
        }
    }
}
