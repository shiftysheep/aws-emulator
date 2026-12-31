// SPDX-License-Identifier: CC0-1.0

//! The ITEM actions of the Amazon SimpleDB 2009-04-15 API: `PutAttributes`,
//! `GetAttributes` and `DeleteAttributes`.
//!
//! All three are about ONE item of one domain, named by `DomainName` and `ItemName`, and
//! all three read and write the items on that domain's own record
//! ([`crate::state::simpledb_domains`]) — so what one writes is what the next reads, and
//! what they write is what an export of the domain counts.
//!
//! # An attribute holds a SET of values
//!
//! "Attributes can have multiple values": `PutAttributes` without `Replace` adds a value
//! to the name it already has, with `Replace` the pair replaces what that name held, and
//! `GetAttributes` reports one `<Attribute>` element per value. `DeleteAttributes`
//! deletes one value, a whole attribute, or the whole item, depending on how precisely
//! the request names what goes.
//!
//! # Conditional writes
//!
//! A write may carry `Expected.N.Name` with either `Expected.N.Value` (the attribute must
//! hold exactly that one value) or `Expected.N.Exists=false` (the attribute must not
//! exist). ONE condition is what a call carries — a call naming a second attribute to hold
//! the write to is refused rather than evaluated — and the condition is evaluated BEFORE
//! anything is written, so a refused call leaves the item exactly as it was.
//!
//! Which of the two forms a condition takes is read off the members the request STATED: a
//! member it carries with no characters states nothing on this wire, so it is read exactly
//! as one the request left out ([`stated_member`]).

use aws_smithy_runtime_api::http::Response as RtResponse;

use super::envelope::{self, QueryApiError};
use super::parameters::{is_true, states_nothing, QueryParameters};
use super::{
    required_domain_name, required_item_name, within_text_bound, write_refusal, SimpleDbQueryApi,
};
use crate::state::simpledb_domains::{
    AttributeTarget, AttributeWrite, ItemAttributes, MAX_SUBMITTED_ATTRIBUTES,
};

/// The indexed parameter group carrying the attributes a call is about.
const ATTRIBUTE_GROUP: &str = "Attribute";

/// The indexed parameter group carrying the attribute names `GetAttributes` asks for.
const ATTRIBUTE_NAME_GROUP: &str = "AttributeName";

/// The indexed parameter group carrying a write's conditions.
const EXPECTED_GROUP: &str = "Expected";

/// The member of an indexed group naming the attribute.
const NAME_MEMBER: &str = "Name";

/// The member of an indexed group carrying the attribute's value.
const VALUE_MEMBER: &str = "Value";

/// The member of an `Attribute.N` group saying the pair replaces what the name held.
const REPLACE_MEMBER: &str = "Replace";

/// The member of an `Expected.N` group saying whether the attribute has to exist.
const EXISTS_MEMBER: &str = "Exists";

impl<Eng: Send + Sync + 'static> SimpleDbQueryApi<Eng> {
    /// `PutAttributes`: store the submitted pairs on one item of one domain.
    pub(super) fn put_attributes(
        &self,
        parameters: &QueryParameters,
        now: ::std::time::SystemTime,
        request_id: &str,
    ) -> Result<RtResponse, QueryApiError> {
        let domain_name = required_domain_name(parameters)?;
        let item_name = required_item_name(parameters)?;
        let writes = submitted_writes(parameters)?;
        let condition = submitted_condition(parameters)?;
        let store = self.store()?;
        let mut store = store.lock();
        // The domain is resolved, then the conditions are judged against what the item
        // holds NOW, and only then is anything written — so a refusal on either leaves
        // the store as it was.
        let held = store
            .domain(domain_name)
            .ok_or_else(envelope::no_such_domain)?
            .attributes_of(item_name);
        check_condition(condition.as_ref(), held)?;
        store
            .put_item_attributes(domain_name, item_name, &writes, now)
            .map_err(write_refusal)?;
        Ok(envelope::response("PutAttributes", None, request_id))
    }

    /// `GetAttributes`: report one item's attribute name-value pairs.
    ///
    /// "If the item does not exist ... an empty set is returned", so an item the domain
    /// does not hold is an empty result rather than an error; only a domain the account
    /// does not hold is refused. `AttributeName.N` filters the report to the names asked
    /// for, and a request naming none asks for all of them; each name asked for is held to
    /// the same bytes every attribute name of this API is ([`requested_names`]).
    ///
    /// `ConsistentRead` is accepted and changes nothing: this store is the single copy
    /// every call of this emulator reads, so every read here is already the consistent
    /// one the parameter asks for.
    pub(super) fn get_attributes(
        &self,
        parameters: &QueryParameters,
        request_id: &str,
    ) -> Result<RtResponse, QueryApiError> {
        let domain_name = required_domain_name(parameters)?;
        let item_name = required_item_name(parameters)?;
        let requested = requested_names(parameters)?;
        let store = self.store()?;
        let store = store.lock();
        let domain = store
            .domain(domain_name)
            .ok_or_else(envelope::no_such_domain)?;
        let mut result = String::new();
        if let Some(attributes) = domain.attributes_of(item_name) {
            for (name, values) in attributes {
                if !requested.is_empty() && !requested.contains(&name.as_str()) {
                    continue;
                }
                for value in values {
                    result.push_str(&format!(
                        "<{ATTRIBUTE_GROUP}>{}{}</{ATTRIBUTE_GROUP}>",
                        envelope::element(NAME_MEMBER, name),
                        envelope::element(VALUE_MEMBER, value),
                    ));
                }
            }
        }
        Ok(envelope::response(
            "GetAttributes",
            Some(result),
            request_id,
        ))
    }

    /// `DeleteAttributes`: delete pairs, whole attributes, or the whole item.
    ///
    /// "If all attributes of an item are deleted, the item is deleted", and a request
    /// naming no attribute at all deletes the item. Deleting what an item does not hold
    /// removes nothing and is not an error — the state the caller asked for is the state
    /// it is already in — so only a domain the account does not hold is refused.
    pub(super) fn delete_attributes(
        &self,
        parameters: &QueryParameters,
        now: ::std::time::SystemTime,
        request_id: &str,
    ) -> Result<RtResponse, QueryApiError> {
        let domain_name = required_domain_name(parameters)?;
        let item_name = required_item_name(parameters)?;
        let targets = submitted_targets(parameters)?;
        let condition = submitted_condition(parameters)?;
        let store = self.store()?;
        let mut store = store.lock();
        let held = store
            .domain(domain_name)
            .ok_or_else(envelope::no_such_domain)?
            .attributes_of(item_name);
        check_condition(condition.as_ref(), held)?;
        store
            .delete_item_attributes(domain_name, item_name, &targets, now)
            .map_err(write_refusal)?;
        Ok(envelope::response("DeleteAttributes", None, request_id))
    }
}

/// The attribute names a `GetAttributes` asked for, in index order.
///
/// A request may ask for no more names than the API admits in one call, and each name it
/// asks for is an attribute name like any other: it is held to the bytes this API admits
/// for one, exactly as a write's `Attribute.N.Name` is, and the refusal names the
/// parameter the request sent it under, index and all.
fn requested_names(parameters: &QueryParameters) -> Result<Vec<&str>, QueryApiError> {
    let requested = parameters.indexed_values(ATTRIBUTE_NAME_GROUP);
    if requested.len() > MAX_SUBMITTED_ATTRIBUTES {
        return Err(envelope::too_many_requested_attributes());
    }
    for (index, name) in &requested {
        within_text_bound(&format!("{ATTRIBUTE_NAME_GROUP}.{index}"), name)?;
    }
    Ok(requested.into_iter().map(|(_, name)| name).collect())
}

/// The pairs a `PutAttributes` submitted.
///
/// A call has to submit at least one pair — there is nothing to write otherwise — and no
/// more than the API admits in one call. Each pair needs both its name and its value, and
/// each of the two is within the bytes the API admits.
fn submitted_writes(parameters: &QueryParameters) -> Result<Vec<AttributeWrite>, QueryApiError> {
    let groups = parameters.indexed_members(ATTRIBUTE_GROUP);
    if groups.is_empty() {
        return Err(envelope::missing_parameter(&format!(
            "{ATTRIBUTE_GROUP}.0.{NAME_MEMBER}"
        )));
    }
    if groups.len() > MAX_SUBMITTED_ATTRIBUTES {
        return Err(envelope::number_submitted_attributes_exceeded());
    }
    let mut writes = Vec::with_capacity(groups.len());
    for (index, group) in groups {
        let name = member(&group, ATTRIBUTE_GROUP, index, NAME_MEMBER)?;
        let value = member(&group, ATTRIBUTE_GROUP, index, VALUE_MEMBER)?;
        writes.push(AttributeWrite {
            name: name.to_string(),
            value: value.to_string(),
            replace: group.get(REPLACE_MEMBER).copied().is_some_and(is_true),
        });
    }
    Ok(writes)
}

/// The attributes a `DeleteAttributes` named: each with its name, and with the one value
/// to delete when it named one.
///
/// An empty list is a request to delete the whole item, which is this action's own
/// meaning for naming no attribute.
fn submitted_targets(parameters: &QueryParameters) -> Result<Vec<AttributeTarget>, QueryApiError> {
    let groups = parameters.indexed_members(ATTRIBUTE_GROUP);
    if groups.len() > MAX_SUBMITTED_ATTRIBUTES {
        return Err(envelope::number_submitted_attributes_exceeded());
    }
    let mut targets = Vec::with_capacity(groups.len());
    for (index, group) in groups {
        let name = member(&group, ATTRIBUTE_GROUP, index, NAME_MEMBER)?;
        let value = optional_member(&group, ATTRIBUTE_GROUP, index, VALUE_MEMBER)?;
        targets.push(AttributeTarget {
            name: name.to_string(),
            value: value.map(str::to_string),
        });
    }
    Ok(targets)
}

/// One member of an indexed group, refused when the request left it out or carried more
/// text than the API admits. The refusal names the parameter the request would have had
/// to send, group, index and all.
fn member<'g>(
    group: &::std::collections::BTreeMap<&str, &'g str>,
    prefix: &str,
    index: u32,
    member: &str,
) -> Result<&'g str, QueryApiError> {
    let parameter = format!("{prefix}.{index}.{member}");
    let value = group
        .get(member)
        .copied()
        .ok_or_else(|| envelope::missing_parameter(&parameter))?;
    within_text_bound(&parameter, value)?;
    Ok(value)
}

/// One OPTIONAL member of an indexed group: a member the request left out is `None`, and
/// one it did send carries no more text than the API admits, exactly as a required member
/// does.
fn optional_member<'g>(
    group: &::std::collections::BTreeMap<&str, &'g str>,
    prefix: &str,
    index: u32,
    member: &str,
) -> Result<Option<&'g str>, QueryApiError> {
    let Some(value) = group.get(member).copied() else {
        return Ok(None);
    };
    within_text_bound(&format!("{prefix}.{index}.{member}"), value)?;
    Ok(Some(value))
}

/// One member of an `Expected.N` condition as the request STATED it: `None` when the
/// request left the member out OR carried it with no characters
/// ([`states_nothing`]), since on this wire a field carrying none states nothing.
///
/// Every member of a condition is read through this: which FORM a condition takes is read
/// off which members the request stated, so a field the request left blank must not be
/// read as a value, a name or a boolean the caller never gave. The characters a stated
/// member does carry are reported as they arrived, untrimmed — a condition's value is
/// compared against what the item holds, and this API holds an attribute value as the
/// bytes the caller wrote.
fn stated_member<'g>(
    group: &::std::collections::BTreeMap<&str, &'g str>,
    index: u32,
    member: &str,
) -> Result<Option<&'g str>, QueryApiError> {
    Ok(optional_member(group, EXPECTED_GROUP, index, member)?
        .filter(|value| !states_nothing(value)))
}

/// One `Expected.N` condition a write has to satisfy.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Condition {
    /// `Expected.N.Name` + `Expected.N.Value`: the attribute holds exactly this one
    /// value.
    HoldsValue { name: String, value: String },
    /// `Expected.N.Name` + `Expected.N.Exists=false`: the item has no such attribute.
    Absent { name: String },
}

/// The ONE condition a write submitted, or `None` for a write that submitted none.
///
/// A conditional write of this API is about ONE attribute: the API publishes
/// `MultipleExpectedNames` for a call that names a second one, so a second condition is
/// refused rather than evaluated beside the first. Every condition names its attribute (a
/// condition stating no `Expected.N.Name` is `MissingParameter`), so a second condition IS
/// a second `Expected.N.Name`, and the group is read in index order, so the condition a
/// call keeps is the lowest-numbered one it sent. Each group's name is read — bytes and
/// all — before the call is refused for carrying a second condition, so a name this API
/// does not admit is refused on the bound whichever position in the group carried it.
///
/// The two forms are exclusive, which is what the API's own refusals say: a condition
/// that both names a value and expects the attribute to be absent is
/// `ExistsAndExpectedValue`, and one that expects it to exist without saying what it
/// holds is `IncompleteExpectedExpression`.
///
/// A condition names an attribute and, in one form, the value that attribute holds, so
/// both are held to the bytes this API admits for an attribute name and an attribute
/// value, exactly as the pairs the same call writes are.
///
/// Which form a condition takes is read off the members the request STATED
/// ([`stated_member`]): a member the request carries with no characters states nothing, so
/// it is read exactly as one the request left out — an empty `Exists` states no boolean (a
/// condition that stated a value is that value condition, and one that stated none is the
/// `IncompleteExpectedExpression` this API publishes for an `Exists` it was not told was
/// false), an empty `Value` states no value, and an empty `Name` names no attribute, which
/// is the `MissingParameter` an absent one is.
fn submitted_condition(parameters: &QueryParameters) -> Result<Option<Condition>, QueryApiError> {
    let mut submitted: Option<Condition> = None;
    for (index, group) in parameters.indexed_members(EXPECTED_GROUP) {
        let name = stated_member(&group, index, NAME_MEMBER)?.ok_or_else(|| {
            envelope::missing_parameter(&format!("{EXPECTED_GROUP}.{index}.{NAME_MEMBER}"))
        })?;
        if submitted.is_some() {
            return Err(envelope::multiple_expected_names());
        }
        let value = stated_member(&group, index, VALUE_MEMBER)?;
        let exists = stated_member(&group, index, EXISTS_MEMBER)?;
        submitted = Some(match (value, exists) {
            (Some(_), Some(exists)) if !is_true(exists) => {
                return Err(envelope::exists_and_expected_value())
            }
            (None, Some(exists)) if !is_true(exists) => Condition::Absent {
                name: name.to_string(),
            },
            (None, _) => return Err(envelope::incomplete_expected_expression()),
            (Some(value), _) => Condition::HoldsValue {
                name: name.to_string(),
                value: value.to_string(),
            },
        });
    }
    Ok(submitted)
}

/// Judge the condition a write carries against what the item holds, refusing the write
/// when it does not hold. A write carrying no condition has nothing to judge.
///
/// `held` is `None` for an item the domain does not hold, which holds no attribute at
/// all: an `Absent` condition is satisfied by it and a `HoldsValue` condition is not.
fn check_condition(
    condition: Option<&Condition>,
    held: Option<&ItemAttributes>,
) -> Result<(), QueryApiError> {
    match condition {
        None => Ok(()),
        Some(Condition::Absent { name }) => {
            if held.is_some_and(|attributes| attributes.contains_key(name.as_str())) {
                return Err(envelope::conditional_check_failed_exists(name));
            }
            Ok(())
        }
        Some(Condition::HoldsValue { name, value }) => {
            let values = held
                .and_then(|attributes| attributes.get(name.as_str()))
                .ok_or_else(|| envelope::attribute_does_not_exist(name))?;
            let mut held_values = values.iter();
            let (Some(only), None) = (held_values.next(), held_values.next()) else {
                return Err(envelope::multi_valued_attribute(name));
            };
            if only != value {
                return Err(envelope::conditional_check_failed_value(name, only, value));
            }
            Ok(())
        }
    }
}
