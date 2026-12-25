// SPDX-License-Identifier: CC0-1.0

//! Whether a profile is a MEMBER of a segment: the reading of the criteria a segment
//! definition persisted, against the profile its domain holds.
//!
//! A segment is its CRITERIA, not a stored list of profiles: `SegmentGroup` "[c]ontains all
//! groups of the segment definition" and a `Group` "[c]ontains dimensions that determine
//! what to segment on", so membership is DERIVED — on every read — from the definition the
//! domain stores and the profile the domain stores, and nothing about a profile's membership
//! is persisted anywhere.
//!
//! The reading has three levels, each combined by one of the `IncludeOptions` values
//! (`ALL`, `ANY`, `NONE`) the member at that level carries:
//!
//! * the definition's groups, combined by `SegmentGroup$Include` ("[d]efines whether to
//!   include or exclude the profiles that fit the segment criteria");
//! * within one group, its dimensions, combined by `Group$Type` ("[d]efines how to interact
//!   with the profiles found in the current filtering"), and its source segments, combined
//!   by `Group$SourceType` ("[d]efines how to interact with the source data") — a group that
//!   names both selects a profile only when BOTH sides hold of it, because the source
//!   segments are the data the dimensions then filter;
//! * within one dimension, the condition each profile member it names states, every one of
//!   which has to hold: a dimension says one thing per member it mentions.
//!
//! A condition is a `DimensionType` applied to the `Values` beside it and to what the
//! PROFILE carries for the member the condition is stated on — the string comparisons of
//! `StringDimensionType`, the date comparisons of `DateDimensionType`, and, for an entry of
//! the profile's own `Attributes` map, the numeric and list comparisons
//! `AttributeDimensionType` adds to both. A value may also be stated in the handlebar
//! notation `Values` documents (`{{_profile.ProfileAttributeName}}`), in which case the
//! value compared against is the one the profile carries for THAT member.
//!
//! Some criteria cannot be read off the profile at all, and those are reported as such
//! (`None`) rather than answered with a guess: a definition built from a SQL query
//! (`SegmentSqlQuery`), a dimension on a CALCULATED attribute — whose value is an aggregate
//! over the OBJECTS of the profile's domain ([`super::calculated_attribute_values`]), which
//! this reading, made against the stored profile alone, does not have in hand — and a value
//! stated as a handlebar reference to one. A reading is bounded in both the depth of the
//! source-segment chain it follows ([`MAX_SOURCE_SEGMENT_DEPTH`]) and the number of criteria
//! it reads ([`MAX_MEMBERSHIP_CRITERIA`]), and one that runs past either bound is reported
//! the same way, so no stored set of criteria can make one read cost unbounded work.

use std::collections::{BTreeMap, HashMap};

use ::chrono::NaiveDate;

use crate::ops::types::{
    Address, AddressDimension, AttributeDimension, DateDimension, Dimension,
    ExtraLengthValueProfileDimension, Group, Profile, ProfileAttributes, ProfileDimension,
    ProfileTypeDimension, SegmentGroup, SourceSegment,
};

use super::segment_definitions::StoredSegmentDefinition;

/// `QueryResult` for a profile the segment's criteria hold of — "[d]escribes whether the
/// profile was absent or present in the segment".
pub const QUERY_RESULT_PRESENT: &str = "PRESENT";

/// `QueryResult` for a profile the segment's criteria do not hold of.
pub const QUERY_RESULT_ABSENT: &str = "ABSENT";

/// The `IncludeOptions` value satisfied by a profile at least one of the combined criteria
/// holds of.
const COMBINE_ANY: &str = "ANY";

/// The `IncludeOptions` value satisfied by a profile NONE of the combined criteria hold of
/// — how a definition excludes the profiles that fit its criteria.
const COMBINE_NONE: &str = "NONE";

/// How deep a chain of `SourceSegments` references this reading follows.
///
/// A group's source segments name other definitions of the same domain, each of which may
/// name further ones, so the chain is walked rather than looked up once. The depth is an
/// emulator guard, NOT an AWS quota: it bounds the walk so a definition that (directly or
/// through others) names itself is reported as unreadable instead of recursing forever.
pub const MAX_SOURCE_SEGMENT_DEPTH: u8 = 8;

/// How many criteria ONE profile's membership may be read through: every group, dimension
/// and source-segment reference the walk visits costs one.
///
/// An emulator resource guard, NOT an AWS quota, and the bound that caps the WORK of a
/// reading rather than only its shape: the model puts no length on `Groups`, `Dimensions` or
/// `SourceSegments`, so without it the criteria stored across a set of definitions that name
/// one another decide how much work one read performs. Set well above any realistic
/// definition — a segment is a handful of groups over a handful of members — and a reading
/// that exhausts it is reported as unreadable, exactly as any other criteria this service
/// cannot finish reading.
pub const MAX_MEMBERSHIP_CRITERIA: u32 = 4_096;

/// The handlebar prefix a `Values` entry references one of the PROFILE's own members by.
const PROFILE_REFERENCE_PREFIX: &str = "_profile.";

/// The `ResourceNotFoundException` message a MEMBERSHIP read words a segment definition the
/// domain does not hold with.
///
/// The membership read states its own requirement of the name it is addressed by — "[n]eeds
/// to be a valid, and existing segment Id"
/// (`GetSegmentMembershipRequest$SegmentDefinitionName`) — and words that absence its own
/// way, so it is not the sentence the definition surface itself answers with
/// ([`super::segment_definition_not_found`]), exactly as the snapshot surface has its own
/// ([`super::snapshot_segment_definition_not_found`]). This surface's sentence is FIXED and
/// has no variable part: the request named the definition it addressed, so the refusal does
/// not echo the name back.
pub fn membership_segment_definition_not_found() -> String {
    "Segment Definition not found.".to_string()
}

/// The handlebar prefix a `Values` entry references a CALCULATED attribute by.
const CALCULATED_ATTRIBUTE_REFERENCE_PREFIX: &str = "_calculated_attribute.";

/// Whether `definition`'s criteria hold of `profile`, or `None` when the criteria say
/// something this service cannot read off the stored profile (see the module docs).
///
/// `definitions` are the segment definitions of the domain both records belong to, keyed as
/// the domain holds them: a group's `SourceSegments` name other definitions of that domain,
/// so answering for one definition can require reading others.
pub fn profile_membership(
    definitions: &BTreeMap<String, StoredSegmentDefinition>,
    definition: &StoredSegmentDefinition,
    profile: &Profile,
) -> Option<bool> {
    // A definition is created from ONE kind of criteria. The segment-group structure is
    // read here; a SQL query is criteria for an engine this service does not run, so
    // nothing can be said about it.
    let groups = definition.segment_groups.as_ref()?;
    segment_group_membership(definitions, groups, profile)
}

/// Whether the criteria a segment-group structure states hold of `profile`, or `None` when
/// they say something this service cannot read off the stored profile (see the module docs).
///
/// The criteria are read the same way whether a stored definition holds them or a call
/// carried them: a segment IS its criteria, so an operation that states them in the request
/// ([`super::segment_estimates`]) reads them against the domain's profiles exactly as a
/// stored definition's are read. `definitions` are the segment definitions of the domain the
/// profile belongs to, in which a group's `SourceSegments` references are resolved.
pub fn segment_group_membership(
    definitions: &BTreeMap<String, StoredSegmentDefinition>,
    groups: &SegmentGroup,
    profile: &Profile,
) -> Option<bool> {
    let mut walk = Walk {
        definitions,
        profile,
        remaining: MAX_MEMBERSHIP_CRITERIA,
        decided: HashMap::new(),
    };
    walk.segment_group_holds(groups, MAX_SOURCE_SEGMENT_DEPTH)
}

/// One reading of one profile's membership: the definitions references are resolved in, the
/// profile every condition is read against, what is left of this reading's criteria budget,
/// and the outcome already read for a definition this reading has visited.
struct Walk<'a> {
    /// The domain's segment definitions, as [`profile_membership`] was handed them.
    definitions: &'a BTreeMap<String, StoredSegmentDefinition>,
    /// The profile this reading is about. One reading is about one profile, which is what
    /// makes [`Walk::decided`] sound.
    profile: &'a Profile,
    /// What is left of [`MAX_MEMBERSHIP_CRITERIA`] for this reading.
    remaining: u32,
    /// `SegmentDefinitionName` -> whether that definition's criteria hold of
    /// [`Walk::profile`], for the definitions this reading has already read.
    ///
    /// A definition reachable through several references states the same criteria about the
    /// same profile each time, so it is read ONCE per reading: a set of definitions naming
    /// one another is therefore walked in the number of definitions, not in the number of
    /// paths through them.
    decided: HashMap<&'a str, bool>,
}

impl<'a> Walk<'a> {
    /// Charge one criterion to this reading's budget, or end the reading when it is spent.
    fn charge(&mut self) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }

    /// Whether a whole segment-group structure holds of the profile: every group read, then
    /// combined by the structure's own `Include`.
    fn segment_group_holds(&mut self, groups: &SegmentGroup, depth: u8) -> Option<bool> {
        let mut outcomes = Vec::new();
        for group in groups.groups.iter().flatten() {
            self.charge()?;
            outcomes.push(self.group_holds(group, depth)?);
        }
        Some(combined(&groups.include, &outcomes))
    }

    /// Whether one group holds of the profile.
    ///
    /// The two sides a group can state — the dimensions to segment on and the source
    /// segments the data comes from — are each combined by the group's own option for that
    /// side, and a group that states both holds only when both sides do. A group that states
    /// NEITHER names no criterion at all, so it selects no profile.
    fn group_holds(&mut self, group: &Group, depth: u8) -> Option<bool> {
        let mut sides = Vec::new();

        let dimensions: Vec<&Dimension> = group.dimensions.iter().flatten().collect();
        if !dimensions.is_empty() {
            let mut outcomes = Vec::new();
            for dimension in dimensions {
                self.charge()?;
                outcomes.push(dimension_holds(dimension, self.profile)?);
            }
            sides.push(combined(&group.r#type, &outcomes));
        }

        let sources: Vec<&SourceSegment> = group.source_segments.iter().flatten().collect();
        if !sources.is_empty() {
            let mut outcomes = Vec::new();
            for source in sources {
                self.charge()?;
                outcomes.push(self.source_segment_holds(source, depth)?);
            }
            sides.push(combined(&group.source_type, &outcomes));
        }

        Some(!sides.is_empty() && sides.iter().all(|side| *side))
    }

    /// Whether the definition a source segment names holds of the profile.
    ///
    /// The reference is resolved among the definitions of the domain the reading started in,
    /// because a segment definition is a resource OF its domain. A reference naming nothing,
    /// or naming a definition the domain does not hold, selects no profile: there is no data
    /// behind it. A definition this reading has already read is answered from
    /// [`Walk::decided`] rather than read again.
    fn source_segment_holds(&mut self, source: &SourceSegment, depth: u8) -> Option<bool> {
        if depth == 0 {
            return None;
        }
        let Some(name) = source.segment_definition_name.as_deref() else {
            return Some(false);
        };
        // Taken out of `self` first, so the records the walk reads are borrowed from the
        // definitions map for as long as this reading lasts rather than from `self`.
        let definitions = self.definitions;
        let Some((stored_name, definition)) = definitions.get_key_value(name) else {
            return Some(false);
        };
        if let Some(decided) = self.decided.get(stored_name.as_str()) {
            return Some(*decided);
        }
        let groups = definition.segment_groups.as_ref()?;
        let held = self.segment_group_holds(groups, depth - 1)?;
        self.decided.insert(stored_name.as_str(), held);
        Some(held)
    }
}

/// Whether one dimension holds of `profile`.
fn dimension_holds(dimension: &Dimension, profile: &Profile) -> Option<bool> {
    match dimension {
        Dimension::ProfileAttributes(attributes) => profile_attributes_hold(attributes, profile),
        // A calculated attribute's value is an aggregate over the objects of the profile's
        // domain, and this reading is made against the stored profile alone, so a condition
        // on one is not a condition that can be read off it.
        Dimension::CalculatedAttributes(_) => None,
    }
}

/// Whether every condition a `ProfileAttributes` dimension states holds of `profile`.
///
/// One condition per member the dimension mentions, each on what the profile carries for
/// that member, and all of them have to hold: a dimension mentioning two members says
/// something about both.
fn profile_attributes_hold(
    attributes: &ProfileAttributes,
    profile: &Profile,
) -> Option<bool> {
    let mut held = true;

    // The members whose condition is a plain string comparison, each paired with what the
    // profile carries for it. `PartyTypeString` and `GenderString` are the string form of
    // the profile's party type and gender, which every write resolves
    // ([`super::string_alternative`]), so the enumerated members are read through them.
    let strings: [(&Option<ProfileDimension>, Option<&str>); 14] = [
        (&attributes.account_number, profile.account_number.as_deref()),
        (&attributes.first_name, profile.first_name.as_deref()),
        (&attributes.middle_name, profile.middle_name.as_deref()),
        (&attributes.last_name, profile.last_name.as_deref()),
        (&attributes.business_name, profile.business_name.as_deref()),
        (&attributes.gender_string, profile.gender_string.as_deref()),
        (
            &attributes.party_type_string,
            profile.party_type_string.as_deref(),
        ),
        (&attributes.phone_number, profile.phone_number.as_deref()),
        (
            &attributes.mobile_phone_number,
            profile.mobile_phone_number.as_deref(),
        ),
        (
            &attributes.home_phone_number,
            profile.home_phone_number.as_deref(),
        ),
        (
            &attributes.business_phone_number,
            profile.business_phone_number.as_deref(),
        ),
        (&attributes.email_address, profile.email_address.as_deref()),
        (
            &attributes.personal_email_address,
            profile.personal_email_address.as_deref(),
        ),
        (
            &attributes.business_email_address,
            profile.business_email_address.as_deref(),
        ),
    ];
    for (dimension, value) in &strings {
        if let Some(dimension) = dimension {
            let values = resolved_values(&dimension.values, profile)?;
            held &= string_condition(&dimension.dimension_type, &values, *value);
        }
    }

    // `AdditionalInformation` states the same two members through its own shape, because
    // the member it is stated on admits a longer value.
    if let Some(dimension) = &attributes.additional_information {
        let ExtraLengthValueProfileDimension {
            dimension_type,
            values,
        } = dimension;
        let values = resolved_values(values, profile)?;
        held &= string_condition(
            dimension_type,
            &values,
            profile.additional_information.as_deref(),
        );
    }

    // `BirthDate` is a date, so its conditions are the date comparisons.
    if let Some(dimension) = &attributes.birth_date {
        let DateDimension {
            dimension_type,
            values,
        } = dimension;
        let values = resolved_values(values, profile)?;
        held &= date_condition(dimension_type, &values, profile.birth_date.as_deref());
    }

    // Each of the four addresses states conditions on its own members.
    for (dimension, address) in [
        (&attributes.address, &profile.address),
        (&attributes.shipping_address, &profile.shipping_address),
        (&attributes.mailing_address, &profile.mailing_address),
        (&attributes.billing_address, &profile.billing_address),
    ] {
        if let Some(dimension) = dimension {
            held &= address_dimension_holds(dimension, address.as_ref(), profile)?;
        }
    }

    // An entry of the profile's own `Attributes` map, whose conditions are the string, date,
    // numeric and list comparisons `AttributeDimensionType` declares.
    for (name, dimension) in attributes.attributes.iter().flatten() {
        let AttributeDimension {
            dimension_type,
            values,
        } = dimension;
        let values = resolved_values(values, profile)?;
        let carried = profile
            .attributes
            .as_ref()
            .and_then(|attributes| attributes.get(name))
            .map(String::as_str);
        held &= attribute_condition(dimension_type, &values, carried);
    }

    // `ProfileType` is an enumerated member, so only the two set comparisons
    // `ProfileTypeDimensionType` declares are stated on it.
    if let Some(dimension) = &attributes.profile_type {
        let ProfileTypeDimension {
            dimension_type,
            values,
        } = dimension;
        held &= string_condition(dimension_type, values, profile.profile_type.as_deref());
    }

    Some(held)
}

/// Whether every member condition an address dimension states holds of the address the
/// profile carries.
fn address_dimension_holds(
    dimension: &AddressDimension,
    address: Option<&Address>,
    profile: &Profile,
) -> Option<bool> {
    let mut held = true;
    for (member, value) in [
        (&dimension.city, address.and_then(|a| a.city.as_deref())),
        (&dimension.country, address.and_then(|a| a.country.as_deref())),
        (&dimension.county, address.and_then(|a| a.county.as_deref())),
        (
            &dimension.postal_code,
            address.and_then(|a| a.postal_code.as_deref()),
        ),
        (
            &dimension.province,
            address.and_then(|a| a.province.as_deref()),
        ),
        (&dimension.state, address.and_then(|a| a.state.as_deref())),
    ] {
        if let Some(member) = member {
            let values = resolved_values(&member.values, profile)?;
            held &= string_condition(&member.dimension_type, &values, value);
        }
    }
    Some(held)
}

/// `outcomes` combined by one `IncludeOptions` value.
///
/// An option the model does not declare cannot reach a stored definition — the boundary
/// refuses a value outside the enum before a handler runs — so the fall-through is the
/// value the model DEFAULTS the member to.
///
/// Shared with the groups and dimensions of a calculated attribute's `Filter`, whose `Type`
/// and `Include` declare the same three options.
pub(super) fn combined(option: &str, outcomes: &[bool]) -> bool {
    match option {
        COMBINE_ANY => outcomes.iter().any(|held| *held),
        COMBINE_NONE => !outcomes.iter().any(|held| *held),
        // `ALL`, which is also the value the model defaults each of the three members
        // carrying one of these options to.
        _ => outcomes.iter().all(|held| *held),
    }
}

/// The values a condition compares against, with every handlebar reference resolved against
/// `profile`, or `None` when one of them references a calculated attribute.
///
/// `Values` documents the notation: "[t]o reference a calculated attribute or profile
/// attribute as a dynamic value, use handlebar notation: `{{_profile.ProfileAttributeName}}`
/// or `{{_calculated_attribute.CalculatedAttributeName}}`". A profile reference the profile
/// carries no value for contributes no value to compare against, so a condition stated only
/// on such a reference holds of nothing.
fn resolved_values(values: &[String], profile: &Profile) -> Option<Vec<String>> {
    let mut resolved = Vec::with_capacity(values.len());
    for value in values {
        match handlebar_reference(value) {
            None => resolved.push(value.clone()),
            Some(reference) => match reference.strip_prefix(PROFILE_REFERENCE_PREFIX) {
                Some(member) => {
                    if let Some(carried) = profile_member_value(profile, member) {
                        resolved.push(carried);
                    }
                }
                // A calculated attribute's value is an aggregate over the objects of the
                // profile's domain, which this reading does not have in hand, so a condition
                // stated against one cannot be read.
                None => {
                    if reference.starts_with(CALCULATED_ATTRIBUTE_REFERENCE_PREFIX) {
                        return None;
                    }
                    resolved.push(value.clone());
                }
            },
        }
    }
    Some(resolved)
}

/// What a value references, when it is stated in the handlebar notation: the text between
/// the braces, trimmed.
fn handlebar_reference(value: &str) -> Option<&str> {
    Some(
        value
            .trim()
            .strip_prefix("{{")?
            .strip_suffix("}}")?
            .trim(),
    )
}

/// What `profile` carries for one of its members, named as the handlebar notation and the
/// object-type mapping name it: a member of the profile, an entry of its `Attributes` map
/// (`Attributes.Name`), or a member of one of its four addresses (`Address.City`).
///
/// The counterpart of [`super::apply_profile_target`], which writes the same member paths.
pub fn profile_member_value(profile: &Profile, member: &str) -> Option<String> {
    if let Some((container, inner)) = member.split_once('.') {
        return match container {
            "Attributes" => profile
                .attributes
                .as_ref()
                .and_then(|attributes| attributes.get(inner))
                .cloned(),
            "Address" => address_member_value(profile.address.as_ref(), inner),
            "ShippingAddress" => address_member_value(profile.shipping_address.as_ref(), inner),
            "MailingAddress" => address_member_value(profile.mailing_address.as_ref(), inner),
            "BillingAddress" => address_member_value(profile.billing_address.as_ref(), inner),
            _ => None,
        };
    }
    match member {
        "ProfileId" => profile.profile_id.clone(),
        "AccountNumber" => profile.account_number.clone(),
        "AdditionalInformation" => profile.additional_information.clone(),
        "BusinessName" => profile.business_name.clone(),
        "FirstName" => profile.first_name.clone(),
        "MiddleName" => profile.middle_name.clone(),
        "LastName" => profile.last_name.clone(),
        "BirthDate" => profile.birth_date.clone(),
        "PhoneNumber" => profile.phone_number.clone(),
        "MobilePhoneNumber" => profile.mobile_phone_number.clone(),
        "HomePhoneNumber" => profile.home_phone_number.clone(),
        "BusinessPhoneNumber" => profile.business_phone_number.clone(),
        "EmailAddress" => profile.email_address.clone(),
        "PersonalEmailAddress" => profile.personal_email_address.clone(),
        "BusinessEmailAddress" => profile.business_email_address.clone(),
        "PartyType" | "PartyTypeString" => profile.party_type_string.clone(),
        "Gender" | "GenderString" => profile.gender_string.clone(),
        "ProfileType" => profile.profile_type.clone(),
        _ => None,
    }
}

/// What one of a profile's addresses carries for one member of `Address`.
fn address_member_value(address: Option<&Address>, member: &str) -> Option<String> {
    let address = address?;
    match member {
        "Address1" => address.address1.clone(),
        "Address2" => address.address2.clone(),
        "Address3" => address.address3.clone(),
        "Address4" => address.address4.clone(),
        "City" => address.city.clone(),
        "County" => address.county.clone(),
        "State" => address.state.clone(),
        "Province" => address.province.clone(),
        "Country" => address.country.clone(),
        "PostalCode" => address.postal_code.clone(),
        _ => None,
    }
}

/// Whether a string condition holds of `carried`, the value the profile carries for the
/// member the condition is stated on.
///
/// The five `StringDimensionType` comparisons. A member the profile carries NO value for
/// satisfies only `EXCLUSIVE`: it is not one of the values the condition names, which is
/// exactly what that comparison asks, while every other comparison asks something OF a
/// value and there is none.
fn string_condition(dimension_type: &str, values: &[String], carried: Option<&str>) -> bool {
    let holds = |test: fn(&str, &str) -> bool| {
        carried.is_some_and(|carried| values.iter().any(|value| test(carried, value)))
    };
    match dimension_type {
        "INCLUSIVE" => holds(|carried, value| carried == value),
        "EXCLUSIVE" => !holds(|carried, value| carried == value),
        "CONTAINS" => holds(|carried, value| carried.contains(value)),
        "BEGINS_WITH" => holds(|carried, value| carried.starts_with(value)),
        "ENDS_WITH" => holds(|carried, value| carried.ends_with(value)),
        _ => false,
    }
}

/// Whether a date condition holds of `carried`.
///
/// The five `DateDimensionType` comparisons, on the calendar date each side reads as. A
/// value neither side reads a date out of satisfies none of them: there is no date to order.
fn date_condition(dimension_type: &str, values: &[String], carried: Option<&str>) -> bool {
    let Some(carried) = carried.and_then(calendar_date) else {
        return false;
    };
    let bounds: Vec<NaiveDate> = values.iter().filter_map(|v| calendar_date(v)).collect();
    match dimension_type {
        "BEFORE" => bounds.first().is_some_and(|bound| carried < *bound),
        "AFTER" => bounds.first().is_some_and(|bound| carried > *bound),
        "ON" => bounds.contains(&carried),
        "BETWEEN" => matches!(bounds.as_slice(), [from, to, ..] if carried >= *from && carried <= *to),
        "NOT_BETWEEN" => {
            matches!(bounds.as_slice(), [from, to, ..] if carried < *from || carried > *to)
        }
        _ => false,
    }
}

/// Whether a condition on an entry of the profile's `Attributes` map holds of `carried`.
///
/// `AttributeDimensionType` declares the string comparisons, the date comparisons, the
/// numeric orderings and the two list comparisons, so which reading applies follows from the
/// comparison that was asked for. `EQUAL` compares the two as NUMBERS when both read as
/// numbers and as text otherwise, because an attribute is stored as text whatever it holds.
///
/// Shared with the objects a calculated attribute aggregates: `FilterDimensionType` declares
/// the same comparisons but the two list ones, so a filter on an object's attribute is read
/// here too ([`super::calculated_attribute_values`]).
pub(super) fn attribute_condition(
    dimension_type: &str,
    values: &[String],
    carried: Option<&str>,
) -> bool {
    match dimension_type {
        "INCLUSIVE" | "EXCLUSIVE" | "CONTAINS" | "BEGINS_WITH" | "ENDS_WITH" => {
            string_condition(dimension_type, values, carried)
        }
        "BEFORE" | "AFTER" | "ON" | "BETWEEN" | "NOT_BETWEEN" => {
            date_condition(dimension_type, values, carried)
        }
        "GREATER_THAN" | "GREATER_THAN_OR_EQUAL" | "LESS_THAN" | "LESS_THAN_OR_EQUAL" => {
            numeric_condition(dimension_type, values, carried)
        }
        "EQUAL" => {
            numeric_condition(dimension_type, values, carried)
                || string_condition("INCLUSIVE", values, carried)
        }
        "LIST_CONTAINS" => list_condition(false, values, carried),
        "LIST_CONTAINS_ALL" => list_condition(true, values, carried),
        _ => false,
    }
}

/// Whether a numeric ordering holds of `carried`. A side that does not read as a number
/// satisfies none of them: there is no number to order.
fn numeric_condition(dimension_type: &str, values: &[String], carried: Option<&str>) -> bool {
    let Some(carried) = carried.and_then(number) else {
        return false;
    };
    let bounds: Vec<f64> = values.iter().filter_map(|value| number(value)).collect();
    match dimension_type {
        "GREATER_THAN" => bounds.first().is_some_and(|bound| carried > *bound),
        "GREATER_THAN_OR_EQUAL" => bounds.first().is_some_and(|bound| carried >= *bound),
        "LESS_THAN" => bounds.first().is_some_and(|bound| carried < *bound),
        "LESS_THAN_OR_EQUAL" => bounds.first().is_some_and(|bound| carried <= *bound),
        "EQUAL" => bounds
            .iter()
            .any(|bound| (carried - *bound).abs() < f64::EPSILON),
        _ => false,
    }
}

/// Whether the items `carried` holds contain ANY of `values`, or ALL of them.
///
/// An attribute is stored as ONE string, so the items it holds are read out of that string:
/// the elements of a JSON array when it holds one, and otherwise the comma-separated parts
/// of it, each trimmed. Both are how a caller writes several values into one attribute.
fn list_condition(all: bool, values: &[String], carried: Option<&str>) -> bool {
    let Some(carried) = carried else {
        return false;
    };
    let items = list_items(carried);
    let holds = |value: &String| items.iter().any(|item| item == value);
    if all {
        !values.is_empty() && values.iter().all(holds)
    } else {
        values.iter().any(holds)
    }
}

/// The items one attribute value holds — see [`list_condition`].
fn list_items(carried: &str) -> Vec<String> {
    if let Ok(::serde_json::Value::Array(elements)) =
        ::serde_json::from_str::<::serde_json::Value>(carried)
    {
        return elements
            .iter()
            .map(|element| match element {
                ::serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect();
    }
    carried
        .split(',')
        .map(|item| item.trim().to_string())
        .collect()
}

/// The calendar date a value reads as, read by the maintained calendar crate: a date on its
/// own, or the date of a full instant, or `None` when the value is neither.
fn calendar_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok().or_else(|| {
        ::chrono::DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|instant| instant.date_naive())
    })
}

/// The number a value reads as, or `None` when it is not one.
pub(super) fn number(value: &str) -> Option<f64> {
    let number: f64 = value.trim().parse().ok()?;
    number.is_finite().then_some(number)
}
