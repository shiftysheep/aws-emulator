// SPDX-License-Identifier: CC0-1.0

//! The ONE evaluation of a caller-supplied JSON path that has to name a SINGLE
//! value, for every service whose API takes such a path as a string.
//!
//! Several AWS APIs carry one: the JSON path an EventBridge target extracts its
//! Kinesis partition key with, the paths the Amazon States Language reads and
//! writes a state's data through. In each case the path names ONE place in a
//! document, so what a service needs is the value at that place — not a node
//! list, and not a language in which a caller can ask for the whole document
//! several times over.
//!
//! That is why the path is BOUNDED before anything evaluates it. A path is
//! accepted only as a REFERENCE path — `$`, `.name`, `['name']`, `[index]`, at
//! most [`MAX_SEGMENTS`] of them within [`MAX_PATH_BYTES`] — so its cost is its
//! segment count and does NOT grow with the size of the document: a descendant
//! (`..`), a wildcard, a union or a filter would walk the whole document, or
//! multiply the node list by its own length, and so is refused here rather than
//! evaluated and then rejected. The bound is STRUCTURAL: the engine is handed
//! [`canonical`]'s rendering of the segments this module produced, never the
//! caller's own text, so no syntax the validator does not produce can reach it
//! however the caller's text would otherwise have parsed.
//!
//! A SLICE (`[start:end]`), a WILDCARD (`[*]`) and a DESCENDANT (`..name`) name a
//! list of places rather than one, so the single-value entry points
//! ([`segments`], [`select`]) refuse them as before. An API whose path may name a
//! list of elements — an EventBridge input transformation's `InputPathsMap` —
//! reads it through [`selection_segments`] and [`select_many`] instead, which
//! admit ONE slice or wildcard anywhere in the path: the segments after it name a
//! place within each element it spans, so the node list is as long as that
//! selector's own span and no longer, bounded by [`MAX_SELECTED_ELEMENTS`].
//!
//! A DESCENDANT is admitted by one entry point alone,
//! [`descending_selection_segments`] — the `Selector` of an AWS Systems Manager
//! Automation step's output, whose published runbooks carry
//! `$.Reservations..Instances..InstanceId`. It is the one selector whose cost is
//! the DOCUMENT's size rather than the path's segment count, so it carries two
//! bounds of its own: at most [`MAX_DESCENDANT_SEGMENTS`] per path, and the
//! working node list is measured against [`MAX_SELECTED_ELEMENTS`] AFTER EVERY
//! SEGMENT ([`select_many`] carries it forward segment by segment), so a path of
//! several descendants cannot multiply one walk's node list by the next's before
//! the bound is reached.
//!
//! The evaluation itself is [`serde_json_path`], the maintained RFC 9535 engine
//! the workspace already depends on — this module restricts WHICH paths are
//! evaluated, it does not interpret the query language itself.
//!
//! NOTE: `services/service-com-amazonaws-sfn-awsstepfunctions/src/state/asl.rs`
//! holds an equivalent span of its own (its `select_path`, with the Amazon States
//! Language's extra `$$` context paths and its own refusal wording). It is to be
//! MOVED onto this module rather than copied again, and nothing new should write
//! another.

use serde_json::Value;
use serde_json_path::JsonPath;

/// The most bytes a reference path this module evaluates may carry.
///
/// A path names a place in a document, so it is SHORT: the API members that
/// carry one are modelled far below this (an EventBridge `PartitionKeyPath` at
/// 256 characters), and this is the bound that holds for a caller that reaches
/// the evaluation another way.
pub const MAX_PATH_BYTES: usize = 1024;

/// The most segments a reference path this module evaluates may carry.
///
/// Each segment is one lookup, so the segment count IS the cost of the
/// evaluation; a path naming a place deeper than this is refused rather than
/// walked.
pub const MAX_SEGMENTS: usize = 32;

/// The most elements a selector naming MANY places ([`Segment::Slice`],
/// [`Segment::Wildcard`], [`Segment::Descendant`]) may select before the
/// selection is refused.
///
/// Such a selector's cost IS the number of elements it selects, which is the one
/// thing a reference path's segment count does not bound; one naming more places
/// than this selects nothing rather than copying an unbounded list out of the
/// document. It is measured after EVERY segment ([`select_many`]), so it bounds
/// the working node list a path carries forward and not only its answer.
pub const MAX_SELECTED_ELEMENTS: usize = 100;

/// The most DESCENDANT segments ([`Segment::Descendant`]) one path may carry.
///
/// A descendant walks the subtree of every node the path has reached, so its cost
/// is that subtree's size rather than the path's segment count: this is the bound
/// on how many such walks one path asks for, beside the bound on the node list
/// they carry forward ([`MAX_SELECTED_ELEMENTS`], measured between them). Enough
/// for the selectors that read a value out of a nested answer — an AWS Systems
/// Manager Automation runbook's `$.Reservations..Instances..InstanceId` is two —
/// and far below a path that would walk the document once per segment.
pub const MAX_DESCENDANT_SEGMENTS: usize = 4;

/// One segment of a reference path: a member of an object, an element of an
/// array, or a selector naming many of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// `.name` or `['name']` — the member `name` of an object.
    Key(String),
    /// `[index]` — the element at `index` of an array.
    Index(usize),
    /// `[start:end]` — the elements of an array from `start` up to but not
    /// including `end`, which is the whole remainder of the array when `end` is
    /// `None` (`[start:]`). It names a LIST of places, so only
    /// [`selection_segments`] admits it, and only one many-place selector per
    /// path.
    Slice {
        /// The first element the slice selects.
        start: usize,
        /// The element it stops before, or `None` for the array's end.
        end: Option<usize>,
    },
    /// `[*]` — every element of an array, or every member of an object. Like a
    /// slice it names a LIST of places, under the same rules.
    Wildcard,
    /// `..name` or `..['name']` — the member `name` at ANY depth under the place
    /// the path has reached, which is the DESCENDANT segment RFC 9535 defines.
    ///
    /// It names a LIST of places and WALKS the subtree of every node the path has
    /// reached to find them, so only [`descending_selection_segments`] admits it,
    /// at most [`MAX_DESCENDANT_SEGMENTS`] of them per path. Unlike a slice and a
    /// wildcard, several of them in one path are admitted — a selector that reads
    /// a value out of a nested answer names one per level it descends through —
    /// because the node list they carry forward is measured between them.
    Descendant(String),
}

/// Whether `segment` names MANY places rather than one — a slice, a wildcard or a
/// descendant.
///
/// What tells a path that names ONE value from one that names a list of them: a
/// caller reading a path through [`selection_segments`] decides what to do with a
/// selection by it ([`select_many`] answers the list such a path selects, and the
/// one value every other path names).
#[must_use]
pub fn names_many(segment: &Segment) -> bool {
    matches!(
        segment,
        Segment::Slice { .. } | Segment::Wildcard | Segment::Descendant(_)
    )
}

/// The segments `path` names, or `None` when `path` is not a reference path this
/// module evaluates: one past [`MAX_PATH_BYTES`] or [`MAX_SEGMENTS`], one not
/// rooted at `$`, and one carrying any selector that does not name a single
/// place (a descendant `..`, a wildcard, a union, a slice, a filter).
#[must_use]
pub fn segments(path: &str) -> Option<Vec<Segment>> {
    parse(path, false, false)
}

/// [`segments`] for an API whose path may also name a LIST of places: one
/// `[start:end]` slice or `[*]` wildcard is admitted, anywhere in the path, and
/// every other rule holds unchanged.
///
/// The segments after it name a place within EACH element it spans — the
/// projection a query language answers with a node list — so the list is as long
/// as that selector's own span and no longer, whatever follows it. A DESCENDANT
/// is not admitted here: its cost is the document's rather than the path's, so it
/// is read through [`descending_selection_segments`] by the one API whose paths
/// carry one.
#[must_use]
pub fn selection_segments(path: &str) -> Option<Vec<Segment>> {
    parse(path, true, false)
}

/// [`selection_segments`] for the API whose path may also DESCEND: up to
/// [`MAX_DESCENDANT_SEGMENTS`] `..name` segments are admitted beside the slice or
/// wildcard, each naming the member of that name at any depth under the place the
/// path has reached.
///
/// Read by the `Selector` of an AWS Systems Manager Automation step's output,
/// whose published runbooks carry `$.Reservations..Instances..InstanceId`. The
/// walk it asks for is bounded twice: by that count, and by the working node list
/// [`select_many`] measures after every segment.
#[must_use]
pub fn descending_selection_segments(path: &str) -> Option<Vec<Segment>> {
    parse(path, true, true)
}

/// The segments `path` names, admitting a many-place selector only when `many`
/// says the caller evaluates one, and a descendant only when `descending` says it
/// evaluates those too.
fn parse(path: &str, many: bool, descending: bool) -> Option<Vec<Segment>> {
    if path.len() > MAX_PATH_BYTES {
        return None;
    }
    // Every reference path is rooted at the document itself.
    let mut rest = path.strip_prefix('$')?;
    let mut named: Vec<Segment> = Vec::new();
    let mut many_left = many;
    let mut descendants = 0usize;
    while !rest.is_empty() {
        if named.len() >= MAX_SEGMENTS {
            return None;
        }
        if named
            .last()
            .is_some_and(|last| names_many(last) && !matches!(last, Segment::Descendant(_)))
        {
            // ONE slice or wildcard per path: a second would multiply the node
            // list by its own span, which is the one cost a segment count does
            // not bound. A DESCENDANT is bounded by its own count instead
            // ([`MAX_DESCENDANT_SEGMENTS`]), because a selector that reads a
            // value out of a nested answer names one per level.
            many_left = false;
        }
        if let Some(after) = rest.strip_prefix('[') {
            let (inside, tail) = after.split_once(']')?;
            named.push(bracket_segment(inside, many_left)?);
            rest = tail;
            continue;
        }
        // The DESCENDANT form, `..name` or `..['name']`: the member of that name
        // at any depth. Admitted only for a caller that evaluates a path naming
        // many places, and counted, because each one walks the document.
        if let Some(after) = rest.strip_prefix("..") {
            if !descending {
                return None;
            }
            descendants += 1;
            if descendants > MAX_DESCENDANT_SEGMENTS {
                return None;
            }
            let (name, tail) = match after.strip_prefix("['") {
                Some(quoted) => {
                    let (name, tail) = quoted.split_once("']")?;
                    (name, tail)
                }
                None => {
                    let end = after.find(['.', '[']).unwrap_or(after.len());
                    after.split_at(end)
                }
            };
            if !is_member_name(name) {
                return None;
            }
            named.push(Segment::Descendant(name.to_string()));
            rest = tail;
            continue;
        }
        // The shorthand form.
        let after = rest.strip_prefix('.')?;
        let end = after.find(['.', '[']).unwrap_or(after.len());
        let (name, tail) = after.split_at(end);
        if !is_member_name(name) {
            return None;
        }
        named.push(Segment::Key(name.to_string()));
        rest = tail;
    }
    Some(named)
}

/// The segment a `[…]` selector names, or `None` for one that does not name a
/// place this module reads.
fn bracket_segment(inside: &str, many: bool) -> Option<Segment> {
    if let Some(quoted) = inside
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        // A quoted NAME selector, naming one member. A quote, a backslash or a
        // comma inside it is either an escape this module does not read or a
        // union of several names, so neither is one place.
        if quoted.is_empty() || quoted.contains(['\'', '\\', ',']) {
            return None;
        }
        return Some(Segment::Key(quoted.to_string()));
    }
    if many {
        if inside == WILDCARD_SELECTOR {
            return Some(Segment::Wildcard);
        }
        if let Some(slice) = slice_segment(inside) {
            return Some(slice);
        }
    }
    // An INDEX selector: digits only, which is what rules out a slice (`:`), a
    // union (`,`), a wildcard, a filter and a negative index (whose place
    // depends on the array's length).
    if inside.is_empty() || !inside.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    inside.parse::<usize>().ok().map(Segment::Index)
}

/// The selector naming every element of an array and every member of an object.
const WILDCARD_SELECTOR: &str = "*";

/// The slice a `[start:end]` selector names, or `None` when `inside` is not one
/// this module evaluates: a step (`[::2]`), a negative bound (whose place
/// depends on the array's length) and anything that is not a bound at all.
fn slice_segment(inside: &str) -> Option<Segment> {
    let (start, end) = inside.split_once(':')?;
    let bound = |text: &str| -> Option<Option<usize>> {
        if text.is_empty() {
            return Some(None);
        }
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        text.parse::<usize>().ok().map(Some)
    };
    Some(Segment::Slice {
        start: bound(start)?.unwrap_or(0),
        end: bound(end)?,
    })
}

/// Whether `name` is a member name the shorthand `.name` form may carry.
///
/// Letters, digits, `_` and `-`: the last because an AWS event's own members
/// carry one (`detail-type`), and the canonical rendering below is what lets
/// such a name be evaluated at all.
fn is_member_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_' || character == '-')
}

/// `segments` rendered as the ONE path text the engine is handed.
///
/// Every member becomes a quoted name selector, whatever form it arrived in, so
/// the rendering is unambiguous for every name [`segments`] accepts and carries
/// no syntax beyond a name and an index selector.
#[must_use]
pub fn canonical(segments: &[Segment]) -> String {
    let mut rendered = String::from("$");
    for segment in segments {
        match segment {
            Segment::Key(name) => {
                rendered.push_str("['");
                rendered.push_str(name);
                rendered.push_str("']");
            }
            Segment::Index(index) => {
                rendered.push('[');
                rendered.push_str(&index.to_string());
                rendered.push(']');
            }
            Segment::Slice { start, end } => {
                rendered.push('[');
                rendered.push_str(&start.to_string());
                rendered.push(':');
                if let Some(end) = end {
                    rendered.push_str(&end.to_string());
                }
                rendered.push(']');
            }
            Segment::Wildcard => rendered.push_str("[*]"),
            Segment::Descendant(name) => {
                rendered.push_str("..['");
                rendered.push_str(name);
                rendered.push_str("']");
            }
        }
    }
    rendered
}

/// The ONE value `path` names in `document`, or `None` when it names no single
/// value: a path this module does not evaluate ([`segments`]), and a place the
/// document does not carry.
#[must_use]
pub fn select<'document>(path: &str, document: &'document Value) -> Option<&'document Value> {
    select_segments(&segments(path)?, document)
}

/// [`select`] for a path whose [`segments`] the caller has already read — the
/// form a caller that judges the path BEFORE it builds the document needs, so a
/// path this module does not evaluate costs nothing but its own length.
#[must_use]
pub fn select_segments<'document>(
    segments: &[Segment],
    document: &'document Value,
) -> Option<&'document Value> {
    let parsed = JsonPath::parse(&canonical(segments)).ok()?;
    let nodes = parsed.query(document);
    // Each accepted segment selects at most one node, so a node list of any
    // other length is defence in depth rather than an expected answer.
    match nodes.len() {
        1 => nodes.first(),
        _ => None,
    }
}

/// What a selection path made of a document: which of the three answers a
/// caller has to tell apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    /// The ONE value at the place a path of single places names, or the LIST of
    /// what a path carrying a many-place selector names.
    Value(Value),
    /// The path named no place in this document — a member it does not carry, an
    /// element past an array, a many-place selector spanning none. The document
    /// is the answer here: the path was evaluated and selected nothing.
    NoMatch,
    /// The path was NOT evaluated against this document: it names more places
    /// than [`MAX_SELECTED_ELEMENTS`], or its canonical rendering is one the
    /// engine declines. This is not "selected nothing" — nothing was asked — so a
    /// caller must not read it as an empty answer.
    NotSelected,
}

/// What `segments` select out of `document`, for a caller that reads a path
/// through [`selection_segments`] or [`descending_selection_segments`].
///
/// The three answers are told apart rather than collapsed, because a path this
/// module did not evaluate is not a path that selected nothing: a caller that
/// substitutes a value for the first would hand its own caller a plausible wrong
/// answer (see [`Selected`]).
///
/// The segments are evaluated ONE AT A TIME, each applied to the nodes the one
/// before it selected, and the working list is measured against
/// [`MAX_SELECTED_ELEMENTS`] as it is built: a path whose selectors span more
/// places than that answers [`Selected::NotSelected`] at the segment that reached
/// the bound rather than after the whole query has run. That is what bounds a
/// DESCENDANT, whose own cost is the subtree it walks — several of them cannot
/// multiply one walk's node list by the next's, because the bound is reached
/// first.
#[must_use]
pub fn select_many(segments: &[Segment], document: &Value) -> Selected {
    let spans_many = segments.iter().any(names_many);
    let mut nodes: Vec<&Value> = vec![document];
    for segment in segments {
        let Ok(parsed) = JsonPath::parse(&canonical(::std::slice::from_ref(segment))) else {
            return Selected::NotSelected;
        };
        let mut reached: Vec<&Value> = Vec::new();
        for node in nodes {
            for selected in parsed.query(node).all() {
                if reached.len() >= MAX_SELECTED_ELEMENTS {
                    return Selected::NotSelected;
                }
                reached.push(selected);
            }
        }
        if reached.is_empty() {
            return Selected::NoMatch;
        }
        nodes = reached;
    }
    if spans_many {
        return Selected::Value(Value::Array(
            nodes.iter().map(|selected| (*selected).clone()).collect(),
        ));
    }
    match nodes.as_slice() {
        [held] => Selected::Value((*held).clone()),
        _ => Selected::NoMatch,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        canonical, descending_selection_segments, segments, select, select_many,
        selection_segments, Segment, Selected, MAX_PATH_BYTES, MAX_SEGMENTS,
        MAX_SELECTED_ELEMENTS,
    };

    use serde_json::{json, Value};

    /// The document the rows below select from: the members an event envelope
    /// carries, including a hyphenated one and an array.
    fn document() -> Value {
        json!({
            "id": "e-1",
            "detail-type": "Order Created",
            "detail": {
                "tenant": "alpha",
                "n": 7,
                "o": { "a": [1, 2] },
                "tags": ["x", "y"],
                "lines": [{ "sku": "s1" }, { "sku": "s2" }],
            },
        })
    }

    /// Which paths name one place, and which value that place holds — over a
    /// TABLE whose rows differ along the FORM of each segment (shorthand,
    /// quoted name, index), along the DEPTH of the path, and along every
    /// selector that names more than one place or no place at all.
    #[test]
    fn a_reference_path_names_one_place_and_every_other_form_names_none() {
        // (case, path, the value it names)
        let rows: Vec<(&str, &str, Option<Value>)> = vec![
            ("the document itself", "$", Some(document())),
            ("a shorthand member", "$.id", Some(json!("e-1"))),
            (
                // RFC 9535's shorthand name excludes `-`, so this path is
                // evaluable only through the canonical rendering.
                "a hyphenated member",
                "$.detail-type",
                Some(json!("Order Created")),
            ),
            (
                "a nested member",
                "$.detail.tenant",
                Some(json!("alpha")),
            ),
            (
                "a quoted member",
                "$['detail']['n']",
                Some(json!(7)),
            ),
            ("an array element", "$.detail.tags[1]", Some(json!("y"))),
            (
                "a member and an element below it",
                "$.detail.o.a[0]",
                Some(json!(1)),
            ),
            ("a member the document does not carry", "$.detail.nope", None),
            ("an element past the array", "$.detail.tags[9]", None),
            // Each of these selects more than one place, or its cost grows with
            // the document rather than with the path.
            ("a descendant segment", "$..tenant", None),
            ("a descendant wildcard", "$..*", None),
            ("a wildcard member", "$.detail.*", None),
            ("a wildcard element", "$.detail.tags[*]", None),
            ("a union of names", "$['id','detail-type']", None),
            ("a union of indices", "$.detail.tags[0,1]", None),
            ("a slice", "$.detail.tags[0:2]", None),
            ("a negative index", "$.detail.tags[-1]", None),
            ("a filter", "$.detail.tags[?@=='x']", None),
            ("a function expression", "$.detail[?match(@.tenant,'a.*')]", None),
            // Not a path at all.
            ("text that is not rooted at the document", "detail.tenant", None),
            ("an empty path", "", None),
            ("a bracket that never closes", "$['detail'", None),
            ("an empty member name", "$..", None),
        ];

        let document = document();
        for (case, path, expected) in rows {
            let actual = select(path, &document).cloned();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {path} to name {expected:?}, got {actual:?}"
            );
        }
    }

    /// A SLICE and a WILDCARD are places only the selection entry points name,
    /// and what each selects is the LIST of what it spans — over a TABLE whose
    /// rows differ along which bounds the slice states, where those bounds fall
    /// relative to the array, what follows the selector, and how many such
    /// selectors the path carries.
    #[test]
    fn a_slice_selects_the_list_of_elements_it_spans_and_only_for_a_selection_path() {
        // (case, path, what the selection names — `None` for a path this module
        // does not read at all)
        let rows: Vec<(&str, &str, Option<Selected>)> = vec![
            (
                "both bounds",
                "$.detail.tags[0:1]",
                Some(Selected::Value(json!(["x"]))),
            ),
            (
                "the whole array",
                "$.detail.tags[0:2]",
                Some(Selected::Value(json!(["x", "y"]))),
            ),
            (
                "an open end",
                "$.detail.tags[1:]",
                Some(Selected::Value(json!(["y"]))),
            ),
            (
                "an open start",
                "$.detail.tags[:1]",
                Some(Selected::Value(json!(["x"]))),
            ),
            (
                "both bounds open",
                "$.detail.tags[:]",
                Some(Selected::Value(json!(["x", "y"]))),
            ),
            (
                // A selector that spans nothing selects nothing — the same
                // answer every other path that names no place gives.
                "a slice past the array",
                "$.detail.tags[5:7]",
                Some(Selected::NoMatch),
            ),
            (
                "a slice of a member that is not an array",
                "$.id[0:1]",
                Some(Selected::NoMatch),
            ),
            (
                // The segments after a slice name a place within each element it
                // spans, so the selection is the projection of them.
                "a member of each element a slice spans",
                "$.detail.lines[0:2].sku",
                Some(Selected::Value(json!(["s1", "s2"]))),
            ),
            (
                "a member of each element of an open slice",
                "$.detail.lines[1:].sku",
                Some(Selected::Value(json!(["s2"]))),
            ),
            (
                // An element the projection does not find contributes nothing to
                // the list, so a projection that finds none selects nothing.
                "a member no element carries",
                "$.detail.lines[0:2].missing",
                Some(Selected::NoMatch),
            ),
            (
                "every element of an array",
                "$.detail.tags[*]",
                Some(Selected::Value(json!(["x", "y"]))),
            ),
            (
                "a member of every element",
                "$.detail.lines[*].sku",
                Some(Selected::Value(json!(["s1", "s2"]))),
            ),
            (
                "every member of an object",
                "$.detail.o[*]",
                Some(Selected::Value(json!([[1, 2]]))),
            ),
            // Not read at all, slices or not: these are no selection path, which
            // is a DIFFERENT answer from one that selected nothing.
            ("a step", "$.detail.tags[0:2:1]", None),
            ("a negative bound", "$.detail.tags[-2:]", None),
            ("two slices", "$.detail.lines[0:2].sku[0:1]", None),
            ("a slice and a wildcard", "$.detail.lines[0:2].sku[*]", None),
        ];

        let document = document();
        for (case, path, expected) in rows {
            let actual = selection_segments(path).map(|named| select_many(&named, &document));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {path} to select {expected:?}, got {actual:?}"
            );
            // The single-value entry point admits no many-place selector at
            // all, whatever the selection entry point makes of it.
            if path.contains(':') || path.contains('*') {
                assert_eq!(
                    segments(path),
                    None,
                    "case {case:?}: a many-place selector is not a reference path, so {path} \
                     names no single place"
                );
            }
        }

        // A path of single places reads the same through either entry point.
        let one = selection_segments("$.detail.tenant")
            .map(|named| select_many(&named, &document));
        assert_eq!(
            one,
            Some(Selected::Value(json!("alpha"))),
            "case \"a path of single places\": expected the one value it names, got {one:?}"
        );

        // The one bound a segment count cannot express: a selection past the
        // elements this module selects is NOT SELECTED rather than empty, and is
        // admitted right up to the bound.
        let wide = json!({ "n": (0..=MAX_SELECTED_ELEMENTS).collect::<Vec<usize>>() });
        for (case, path, expected) in [
            (
                "a slice at the element bound",
                format!("$.n[0:{MAX_SELECTED_ELEMENTS}]"),
                true,
            ),
            (
                "a slice one element past it",
                format!("$.n[0:{}]", MAX_SELECTED_ELEMENTS + 1),
                false,
            ),
        ] {
            let actual = selection_segments(&path).map(|named| select_many(&named, &wide));
            let selects = matches!(actual, Some(Selected::Value(_)));
            assert_eq!(
                selects, expected,
                "case {case:?}: expected {path} to select a list={expected}, got {actual:?}"
            );
            if !expected {
                assert_eq!(
                    actual,
                    Some(Selected::NotSelected),
                    "case {case:?}: a selection past the bound was not evaluated, rather \
                     than evaluated to nothing"
                );
            }
        }
    }

    /// The two bounds: a path longer than [`MAX_PATH_BYTES`] and one carrying
    /// more than [`MAX_SEGMENTS`] segments name nothing, and each is accepted
    /// right up to its published bound.
    #[test]
    fn a_path_is_evaluated_up_to_its_bounds_and_not_past_them() {
        // (case, the segment count, whether it is within the bound)
        let rows = [
            ("one segment", 1, true),
            ("the deepest path evaluated", MAX_SEGMENTS, true),
            ("one segment past the bound", MAX_SEGMENTS + 1, false),
        ];
        for (case, count, within) in rows {
            let path = format!("$.{}", vec!["a"; count].join("."));
            let named = segments(&path);
            assert_eq!(
                named.is_some(),
                within,
                "case {case:?}: expected a path of {count} segments to be evaluated={within}, \
                 got {named:?}"
            );
            if within {
                assert_eq!(
                    named.as_deref().map(<[Segment]>::len),
                    Some(count),
                    "case {case:?}: expected {count} segments, got {named:?}"
                );
            }
        }

        // The length bound is charged on the text, whatever its segments are:
        // `$['…']` wraps a member name in five characters.
        let name = "a".repeat(MAX_PATH_BYTES);
        for (case, path, within) in [
            (
                "a path at the byte bound",
                format!("$['{}']", &name[..MAX_PATH_BYTES - 5]),
                true,
            ),
            (
                "a path one byte past it",
                format!("$['{}']", &name[..MAX_PATH_BYTES - 4]),
                false,
            ),
        ] {
            assert_eq!(
                segments(&path).is_some(),
                within,
                "case {case:?}: expected a path of {} bytes to be evaluated={within}",
                path.len()
            );
        }
    }

    /// Every accepted form renders to the same canonical text, so what the
    /// engine evaluates is this module's rendering and never the caller's text.
    #[test]
    fn every_form_of_one_place_renders_to_one_canonical_path() {
        let rows = [
            ("shorthand", "$.detail.tenant"),
            ("quoted names", "$['detail']['tenant']"),
            ("mixed forms", "$.detail['tenant']"),
        ];
        for (case, path) in rows {
            let rendered = segments(path).as_deref().map(canonical);
            assert_eq!(
                rendered.as_deref(),
                Some("$['detail']['tenant']"),
                "case {case:?}: expected one canonical rendering, got {rendered:?}"
            );
        }
        let indexed = segments("$.tags[2]").as_deref().map(canonical);
        assert_eq!(
            indexed.as_deref(),
            Some("$['tags'][2]"),
            "case \"an index\": expected the index to render as a bracket selector, got \
             {indexed:?}"
        );
        let descended = descending_selection_segments("$.Parameters..Value")
            .as_deref()
            .map(canonical);
        assert_eq!(
            descended.as_deref(),
            Some("$['Parameters']..['Value']"),
            "case \"a descendant\": expected the descendant to render as a quoted name under \
             `..`, got {descended:?}"
        );
    }

    /// A DESCENDANT segment names the member of its own name at any depth, which only the
    /// DESCENDING selection entry point reads — over a TABLE whose rows differ along the form
    /// the descendant is written in, how deep the members it finds lie, what follows it, and
    /// how many descendants the path carries.
    #[test]
    fn a_descendant_selects_the_members_of_its_name_at_every_depth() {
        let nested = json!({
            "Parameters": [
                { "Name": "a", "Value": "one", "Meta": { "Value": "inner" } },
                { "Name": "b", "Value": "two" },
            ],
            "Reservations": [
                { "Instances": [{ "InstanceId": "i-1" }, { "InstanceId": "i-2" }] },
                { "Instances": [{ "InstanceId": "i-3" }] },
            ],
            "InvalidParameters": [],
        });

        // (case, path, what the selection names — `None` for a path this module does not read)
        let rows: Vec<(&str, &str, Option<Selected>)> = vec![
            (
                "the members of a name under one list",
                "$.Parameters..Value",
                Some(Selected::Value(json!(["one", "inner", "two"]))),
            ),
            (
                "the same descendant written as a quoted name",
                "$.Parameters..['Value']",
                Some(Selected::Value(json!(["one", "inner", "two"]))),
            ),
            (
                "a descendant from the document itself",
                "$..InstanceId",
                Some(Selected::Value(json!(["i-1", "i-2", "i-3"]))),
            ),
            (
                "two descendants, one per level the answer nests",
                "$..Instances..InstanceId",
                Some(Selected::Value(json!(["i-1", "i-2", "i-3"]))),
            ),
            (
                "a member below a descendant",
                "$..Meta.Value",
                Some(Selected::Value(json!(["inner"]))),
            ),
            (
                "a descendant of a name nothing carries",
                "$..Absent",
                Some(Selected::NoMatch),
            ),
            (
                "a descendant under a member that holds an empty list",
                "$.InvalidParameters..Value",
                Some(Selected::NoMatch),
            ),
            (
                "a descendant beside a wildcard",
                "$.Reservations[*].Instances..InstanceId",
                Some(Selected::Value(json!(["i-1", "i-2", "i-3"]))),
            ),
            // Not read at all: a descendant naming no member, and more of them than one path
            // may walk the document for.
            ("a descendant wildcard", "$..*", None),
            (
                "one descendant past the bound this module walks for",
                "$..a..b..c..d..e",
                None,
            ),
        ];

        for (case, path, expected) in rows {
            let actual =
                descending_selection_segments(path).map(|named| select_many(&named, &nested));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {path} to select {expected:?}, got {actual:?}"
            );
            // Neither the single-value entry point nor the ordinary selection one reads a
            // descendant at all: its cost is the document's rather than the path's, so only
            // the API whose selectors carry one evaluates it.
            assert_eq!(
                segments(path),
                None,
                "case {case:?}: a descendant is not a reference path, so {path} names no single \
                 place"
            );
            assert_eq!(
                selection_segments(path),
                None,
                "case {case:?}: {path} is read by the descending entry point alone"
            );
        }

        // A descendant at the bound is admitted, so the bound itself is the one thing refused.
        let at_the_bound = "$..a..b..c..d";
        assert!(
            descending_selection_segments(at_the_bound).is_some(),
            "case \"a path at the descendant bound\": expected {at_the_bound} to be read"
        );

        // The bound that makes a nested descendant safe: the working node list is measured
        // after EVERY segment, so a path whose first descendant already spans more places than
        // one selection may carry is NOT SELECTED — the walk the next descendant would have
        // made over each of them never happens.
        let mut wide = ::serde_json::Map::new();
        for index in 0..=MAX_SELECTED_ELEMENTS {
            wide.insert(
                format!("m{index}"),
                json!({ "a": { "b": { "c": "deep" } } }),
            );
        }
        let deep = Value::Object(wide);
        for (case, path, expected) in [
            (
                "a descendant spanning more places than one selection may carry",
                "$..a",
                Selected::NotSelected,
            ),
            (
                "the same span with three more descendants behind it",
                "$..a..b..c",
                Selected::NotSelected,
            ),
        ] {
            let actual = descending_selection_segments(path).map(|named| select_many(&named, &deep));
            assert_eq!(
                actual,
                Some(expected.clone()),
                "case {case:?}: expected {path} to answer {expected:?}, got {actual:?}"
            );
        }
    }
}
