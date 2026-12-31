// SPDX-License-Identifier: CC0-1.0

//! The ENVELOPE a member-constraint failure is answered in, for a member a HANDLER
//! judges itself, and the value its clauses quote.
//!
//! The framework's own constraint walk is run over the members an operation hands over
//! ([`validate_members`], against the shadow member schemas declared beside it), so a
//! member refused here is checked by the same code the request boundary checks one
//! with; this module owns only what the walk leaves open:
//!
//! * the value a clause QUOTES — the value the request carried at that member, whole,
//!   restored over the walk's own byte-bounded elision of it and held to the share of
//!   one message's quoting budget each clause gets ([`quoted_value_shared_by`]), and
//! * the two envelopes whose clause a collection's ELEMENTS or a map's KEYS earn, which
//!   the walk reports per offending element and WAF states once per member
//!   ([`collection_constraint_envelope`], [`map_key_constraint_envelope`]).
//!
//! How a clause is WORDED and the order a member's clauses are stated in belong to
//! [`super::constraint_clauses`]; the envelope sentence and each requirement are the
//! framework's own.

use super::*;

/// `TokenDomain`'s constraints as the aggregated clause lists them — every
/// constraint of the element shape, in one set, whichever of them an element
/// failed.
///
/// Spelled out because the framework's `Violation::requirement` wording is not
/// public: each sentence here is that function's own
/// (`Member must have length less than or equal to …`,
/// `Member must satisfy regular expression pattern: …`) and each bound is
/// `TokenDomain`'s, declared once in [`TOKEN_DOMAIN_TRAITS`] above. The ORDER is
/// the order WAF's request validator lists them: the length ceiling, the length
/// floor, then the pattern.
pub const TOKEN_DOMAIN_CONSTRAINTS: &[&str] = &[
    "Member must have length less than or equal to 253",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: ^[\w\.\-/]+$",
];

/// `VersionKeyString`'s constraints as the aggregated clause lists them.
///
/// The counterpart of [`TOKEN_DOMAIN_CONSTRAINTS`] for a MAP KEY: the same
/// framework wording for each requirement, each bound `VersionKeyString`'s own
/// (declared once in [`VERSION_KEY_TRAITS`] above), in the order WAF's request
/// validator lists them — the length ceiling, the length floor, then the pattern.
pub const VERSION_KEY_CONSTRAINTS: &[&str] = &[
    "Member must have length less than or equal to 64",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: ^[\w#:\.\-/]+$",
];

/// The root of the shadow input the walk is driven over. Its member list is empty
/// on purpose: the walk visits what [`ConstrainedMembers`] WRITES, which is
/// whichever members the calling operation handed over, and a root struct schema
/// carries no member name so it contributes no path segment.
static CONSTRAINED_INPUT_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.wafv2#ConstrainedInput",
        NAMESPACE,
        "ConstrainedInput",
    ),
    ShapeType::Structure,
    &[],
);

/// One value handed to the validating walk, written the way the codec writes that
/// shape so the walk builds the same path and runs the same checks.
pub enum ConstrainedValue<'a> {
    /// A string leaf.
    Text(&'a str),
    /// A list of strings; the walk names each element `<member>.<n>.member`.
    Texts(&'a [String]),
}

/// The members of ONE request whose constraints their operation handed over,
/// written for [`::aws_smithy_schema_server::constraints::validate`].
pub struct ConstrainedMembers<'a> {
    members: &'a [(&'static Schema, ConstrainedValue<'a>)],
}

impl SerializableStruct for ConstrainedMembers<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        for (schema, value) in self.members {
            match value {
                // A scalar list element is written against the COLLECTION member
                // schema, which is what `vendor/smithy-macros` emits and what lets
                // the walk tell the collection's element-count bound from the
                // elements' own bounds (the latter travel in
                // `ElementConstraintsTrait`).
                ConstrainedValue::Text(text) => s.write_string(schema, text)?,
                ConstrainedValue::Texts(texts) => s.write_list(schema, &|sl| {
                    for text in texts.iter() {
                        sl.write_string(schema, text)?;
                    }
                    Ok(())
                })?,
            }
        }
        Ok(())
    }
}

/// Run the framework's own constraint walk over the members an operation handed
/// over, and report every violation it found — each quoting the value the request
/// carried at that member.
///
/// The walk stores a value too long to interpolate as a byte-bounded prefix plus
/// `... [<n> bytes]` of its own, which is text no caller sent: a clause quotes the
/// submitted value, so it is restored from the value handed in here
/// ([`::service_common::validation_message::quoting_the_whole_submitted_value`], the
/// same restoring rule the request boundary's own refusal goes through in
/// `crate::service::constraint_gate`), each clause taking its share of what one
/// message may quote ([`quoted_value_shared_by`]). Only the CLAUSE is restored: every
/// check still runs on the value the caller actually sent, and a value too long for
/// that share keeps the walk's own elision, which still names how much was sent.
pub fn validate_members(members: &[(&'static Schema, ConstrainedValue<'_>)]) -> Vec<Violation> {
    let violations = validate(&ConstrainedMembers { members }, &CONSTRAINED_INPUT_SCHEMA);
    // How many of these clauses will quote a value, so each takes its share of the one
    // budget rather than the whole of it.
    let quoting = violations
        .iter()
        .filter(|violation| submitted_at(members, &violation.path).is_some())
        .count();
    violations
        .into_iter()
        .map(|violation| match submitted_at(members, &violation.path) {
            Some(submitted) => {
                let echo = SubmittedEcho::Rendered(quoted_value_shared_by(submitted, quoting));
                quoting_the_whole_submitted_value(violation, &echo)
            }
            None => violation,
        })
        .collect()
}

/// The value one of `members` carried at the path the validating walk reports a
/// violation on, or `None` for a path no member of this walk holds a scalar value at
/// — a collection member's own path, whose value is the collection rather than a
/// scalar.
///
/// The paths mirror the walk's own spelling: a string leaf is reported at its member
/// ([`member_path`]), and a list element at `<member>.<1-based position>.member`.
fn submitted_at<'v>(
    members: &'v [(&'static Schema, ConstrainedValue<'v>)],
    path: &str,
) -> Option<&'v str> {
    members.iter().find_map(|(schema, value)| {
        let member = member_path(schema.member_name()?);
        match value {
            ConstrainedValue::Text(text) => (path == member).then_some(*text),
            ConstrainedValue::Texts(texts) => {
                let position: usize = path
                    .strip_prefix(&format!("{member}."))?
                    .strip_suffix(".member")?
                    .parse()
                    .ok()?;
                texts.get(position.checked_sub(1)?).map(String::as_str)
            }
        }
    })
}

/// The envelope WAF's request validator answers for a collection of scalars,
/// given the violations the framework walk found in it — or `None` when it found
/// none.
///
/// WAF reports an ELEMENT that fails the element shape's own constraints against
/// the COLLECTION member's path, with the value rendered as the whole list and
/// every constraint of the element shape listed in one bracketed set: ONE clause
/// for the member, however many elements failed and however many constraints each
/// failed. A violation of the collection ITSELF — its element-count `@length` — is
/// a different constraint about a different value, so it keeps the framework's own
/// clause.
///
/// `member_path` is the collection member's path as the envelope names it (use
/// [`member_path`]), `elements` is the list as the request sent it, and
/// `element_constraints` is the element shape's constraint set (e.g.
/// [`TOKEN_DOMAIN_CONSTRAINTS`]).
pub fn collection_constraint_envelope(
    member_path: &str,
    elements: &[String],
    element_constraints: &[&str],
    violations: &[Violation],
) -> Option<String> {
    let element_prefix = format!("{member_path}.");
    // How many clauses of this envelope will quote the member's value, so each takes
    // its share of what ONE message may quote ([`quoted_value_shared_by`]): the
    // collection's own bound is stated once per violation of it, and every element
    // failure collapses into one clause.
    let quoting = violations
        .iter()
        .filter(|violation| violation.path == member_path)
        .count()
        + usize::from(
            violations
                .iter()
                .any(|violation| violation.path.starts_with(&element_prefix)),
        );
    // The value every clause about this member echoes: the list, the way WAF
    // renders one.
    let rendered = format!(
        "[{}]",
        quoted_value_shared_by(&elements.join(", "), quoting)
    );
    let mut clauses: Vec<String> = Vec::new();
    let mut element_clause_emitted = false;
    for violation in violations {
        // The collection ITSELF (its element-count `@length`): the framework's own
        // requirement wording, restated against the list as the value — the walk
        // renders a count there (`3 items`), and WAF renders the list.
        if violation.path == member_path {
            clauses.push(
                Violation {
                    path: violation.path.clone(),
                    kind: violation.kind.clone(),
                    value: Some(rendered.clone()),
                    sensitive: violation.sensitive,
                }
                .message(),
            );
            continue;
        }
        if !violation.path.starts_with(&element_prefix) {
            clauses.push(violation.message());
            continue;
        }
        // Every element failure of this member collapses into the one clause, so
        // it is emitted at the FIRST of them and skipped thereafter.
        if element_clause_emitted {
            continue;
        }
        element_clause_emitted = true;
        clauses.push(format!(
            "Value '{rendered}' at '{member_path}' failed to satisfy constraint: \
             Member must satisfy constraint: [{}]",
            element_constraints.join(", ")
        ));
    }
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// The envelope WAF's request validator answers for MAP KEYS that fail the key
/// shape's own constraints — or `None` when none of them do.
///
/// The map-key counterpart of [`collection_constraint_envelope`], and it echoes the
/// same thing that one does: a clause about a member reports the MEMBER's value,
/// which for a map is the whole map ([`rendered_map`]), not the one key at fault.
/// A map's keys carry the key shape's constraints, so WAF reports a key that breaks
/// one against the MAP member's path, with every constraint of the key shape listed
/// in one bracketed set — one clause per offending key, since each key breaks the
/// key shape on its own.
///
/// `member_path` is the map member's path as the envelope names it (use
/// [`member_path`]), `rendered_map` is the member's value as the validator renders
/// it (use [`rendered_map`]), `keys` are the keys the request sent,
/// `key_constraints` is the key shape's constraint set (e.g.
/// [`VERSION_KEY_CONSTRAINTS`]) and `key_schema` is the shadow member schema
/// carrying those constraints, over which the framework's own walk decides which
/// keys are at fault.
pub fn map_key_constraint_envelope(
    member_path: &str,
    rendered_map: &str,
    keys: &[String],
    key_constraints: &[&str],
    key_schema: &'static Schema,
) -> Option<String> {
    // One clause per offending key, each quoting the map, so the keys are read before
    // the value is rendered: how many clauses there are decides the share of one
    // message's quoting budget each of them gets ([`quoted_value_shared_by`]).
    let offending = keys
        .iter()
        .filter(|key| {
            !validate_members(&[(key_schema, ConstrainedValue::Text(key.as_str()))]).is_empty()
        })
        .count();
    // The value every clause about this member echoes: the map, the way WAF renders
    // one.
    let rendered = quoted_value_shared_by(rendered_map, offending);
    let clauses: Vec<String> = (0..offending)
        .map(|_offending_key| {
            format!(
                "Value '{rendered}' at '{member_path}' failed to satisfy constraint: \
                 Map keys must satisfy constraint: [{}]",
                key_constraints.join(", ")
            )
        })
        .collect();
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// A MAP member's value as a validation clause renders one: `{<key>=<value>, …}`,
/// and `{}` for a map with no entries.
///
/// A clause reports the value of the MEMBER it names, so a violation about a map —
/// about one of its keys or about the map itself — echoes the whole map. The entries
/// are rendered in KEY order, so a map that came off the wire unordered renders the
/// same way on every call and a caller can act on what the clause quotes.
pub fn rendered_map(entries: &[(String, String)]) -> String {
    let mut entries: Vec<&(String, String)> = entries.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let rendered: Vec<String> = entries
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// A LIST member's value as a refusal renders one: `[<element>, …]`, and `[]` for a
/// list with no elements.
///
/// Delegates to the shared rendering every emulated service quotes a list-valued member
/// with ([`::service_common::validation::rendered_list`]), so a clause this service words
/// cannot spell a list differently from one restored from the framework's own walk; this
/// form takes the owned elements a rendering of a structure's members builds.
pub fn rendered_list(elements: &[String]) -> String {
    let elements: Vec<&str> = elements.iter().map(String::as_str).collect();
    ::service_common::validation::rendered_list(&elements)
}

/// A STRUCTURE as a validation clause renders one:
/// `<ShapeName>(<member>=<value>, …)`, where a member the request left out renders
/// as `null`.
///
/// `shape_name` is the structure shape's own name and `members` are its members in
/// the order the MODEL declares them, each named as a clause names a member (see
/// [`member_path`]) and each carrying the value the request sent, if any. Used to
/// render the values of a map a clause echoes ([`rendered_map`]).
pub fn rendered_structure(shape_name: &str, members: &[(&str, Option<String>)]) -> String {
    let rendered: Vec<String> = members
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                member_path(name),
                value.as_deref().unwrap_or("null")
            )
        })
        .collect();
    format!("{shape_name}({})", rendered.join(", "))
}

/// A member's path as a validation clause names it: the Smithy member name in
/// lowerCamel.
///
/// Delegates to the framework, which owns that casing rule, so a clause a handler
/// writes cannot spell a position differently from one the boundary writes.
pub fn member_path(smithy_name: &str) -> String {
    ::aws_smithy_schema_server::constraints::path::member(smithy_name)
}

/// The rejected value as a clause QUOTES it: the value the request carried, under the
/// one ceiling this tree states for what a single clause may quote.
///
/// A clause quotes the submitted value in full — however long it was — so the only
/// bound left is the tree's own
/// ([`::service_common::validation::quoted_echo`], past which it writes a
/// character-boundary-safe prefix and names the submitted byte count): a caller
/// controls the length of what a clause echoes, and no response is sized by the
/// request. The same ceiling the request boundary's own refusals are restored under
/// (`crate::service::constraint_gate`), so a member refused by a handler and one
/// refused at the boundary quote identically. It is applied to the RENDERING only:
/// every check runs on the value the caller actually sent.
fn quoted_value(value: &str) -> String {
    ::service_common::validation::quoted_echo(value).into_owned()
}

/// What all the clauses of ONE envelope may quote TOGETHER: the same ceiling the tree
/// states for a single clause's echo
/// ([`::service_common::validation::MAX_RESTORED_ECHO`]).
///
/// A message is bounded as a whole and not value by value: a request decides how many
/// clauses an envelope carries — one per offending map key, one per violation of a
/// collection's own bound — so a per-clause ceiling alone would let a request of `n`
/// small parts be answered with `n` times that ceiling.
const MAX_QUOTED_PER_MESSAGE: usize = ::service_common::validation::MAX_RESTORED_ECHO;

/// [`quoted_value`] held to the share of one message's quoting budget that `clauses`
/// clauses each get, so an envelope quotes at most [`MAX_QUOTED_PER_MESSAGE`] bytes of
/// the request however many clauses it states.
///
/// Holding an echo keeps the byte count it names
/// ([`::service_common::validation::echo_held_to`]), so every clause still reports how
/// much was sent and what it quotes is still an elision of the same value.
fn quoted_value_shared_by(value: &str, clauses: usize) -> String {
    ::service_common::validation::echo_held_to(
        &quoted_value(value),
        MAX_QUOTED_PER_MESSAGE / clauses.max(1),
    )
    .into_owned()
}
