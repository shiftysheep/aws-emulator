// SPDX-License-Identifier: CC0-1.0

//! A flow's CONTENT: the TWO contents a flow keeps, which one an identifier addresses, the
//! checksum a content is reported with, and the rule a published content is held to.
//!
//! One concern, so one file. The halves follow from the same member: `ContactFlowContent`
//! is documented as "The JSON string that represents the content of the flow", pointing at
//! the published Amazon Connect Flow language, so a content the service accepts is a
//! document of that language and the checksum a read reports is a function of the bytes that
//! were stored. Every operation that writes a flow's content (`CreateContactFlow`,
//! `UpdateContactFlowContent`) judges it here, so the two cannot disagree about what a flow
//! definition is, and every operation that reports one derives the checksum here.
//!
//! A refusal of a content is reported as the modelled `Problems` list, one `ProblemDetail`
//! per offending property, and every one of them is built here too
//! ([`flow_content_problems`]): the words of a refusal are part of the API, so a flow-content
//! write states WHERE the content is wrong — the property's path inside the document — and
//! never a sentence of its own about the rule.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

use crate::ops::types::ProblemDetail;

/// WHICH of the two contents a flow keeps a `ContactFlowId` label addresses.
///
/// Amazon Connect keeps a published content and a saved (draft) content for one flow, and the
/// `$SAVED` qualifier on the identifier is what asks for the draft: "Use the $SAVED alias in
/// the request to describe the SAVED content of a Flow. For example,
/// arn:aws:.../contact-flow/{id}:$SAVED. After a flow is published, $SAVED needs to be
/// supplied to view saved content that has not been published" (`DescribeContactFlow` and
/// `UpdateContactFlowContent`). The qualifier is therefore part of WHAT the label names, so
/// every flow-content read and write carries it rather than discarding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactFlowContentView {
    /// The content an UNQUALIFIED label addresses: the one the flow serves live, which only a
    /// write that publishes replaces. A flow that was never published holds none of it.
    Published,
    /// The saved (draft) content the `$SAVED` qualifier addresses. Every flow has one — a
    /// published flow's draft starts out as the content it published.
    Saved,
}

/// The flow id a `ContactFlowId` path label names and the content of that flow it addresses,
/// or `None` for a label that can name no stored content.
///
/// `DescribeContactFlow` documents three forms for that label: the bare flow id, the flow's
/// ARN, and either of those with a `:$SAVED` (or `:<version>`) suffix. The `$SAVED` qualifier
/// addresses the flow's draft ([`ContactFlowContentView::Saved`]) and an unqualified label its
/// published content, while a numbered version resolves to nothing until flow versions are
/// stored.
///
/// One parse, used by every flow operation's resolution, so the forms a read accepts and the
/// forms a write accepts cannot drift apart.
pub fn contact_flow_label_target(label: &str) -> Option<(&str, ContactFlowContentView)> {
    // An ARN's own colons all precede its resource segment, so taking the last
    // `/`-separated segment first leaves at most the `:<qualifier>` suffix.
    let resource = label.rsplit_once('/').map_or(label, |(_, last)| last);
    match resource.split_once(':') {
        None => Some((resource, ContactFlowContentView::Published)),
        Some((id, qualifier)) if qualifier == super::CONTACT_FLOW_SAVED_ALIAS => {
            Some((id, ContactFlowContentView::Saved))
        }
        Some(_) => None,
    }
}

/// The checksum Connect reports for a flow's content: the SHA-256 of the content
/// bytes, lowercase hex — 64 characters, which is the only form the modelled
/// `FlowContentSha256` (`^[a-zA-Z0-9]{64}$`) can take. Derived from the stored
/// content, so the same content always checksums the same and a changed content
/// always changes the checksum.
pub fn flow_content_sha256(content: &str) -> String {
    hex::encode(Sha256::digest(content.as_bytes()))
}

/// The members a flow document declares, as the Amazon Connect Flow language defines one:
/// the language version, the identifier of the action the contact enters the flow at, and
/// the actions themselves. A document missing any of them is not a flow.
const FLOW_DOCUMENT_MEMBERS: [&str; 3] = ["Version", "StartAction", "Actions"];

/// The members one ACTION of a flow document declares: its identifier, which the flow's
/// `StartAction` and the other actions' transitions refer to it by, and its type.
const FLOW_ACTION_MEMBERS: [&str; 2] = ["Identifier", "Type"];

/// The fixed text Amazon Connect's flow validation states a problem detail in: this prefix
/// followed by the path of the offending property inside the submitted content.
///
/// The whole message is the prefix plus one variable part — the property's path, taken from
/// the content the request carried — because that is what reads the problem back to a
/// property: a tool parsing `problems[].message` finds the prefix and takes the path after
/// it to point its author at the member. The rule, rather than the place, is never the
/// message.
const INVALID_PROPERTY_PREFIX: &str = "Invalid property value. Path: ";

/// The fixed text the same validation states a REQUIRED property an action does not carry in,
/// followed by that property's own path inside the submitted content.
///
/// The sibling of [`INVALID_PROPERTY_PREFIX`], and the distinction is the one the two
/// sentences draw: a property that is there and wrong is an invalid value, while a property
/// an action's type requires and the action does not carry is a missing one.
const MISSING_PROPERTY_PREFIX: &str = "Action is missing required property. Path: ";

/// The path a problem names when the offending value is the WHOLE content — a content that
/// is not even a JSON object, so no property inside it can be pointed at. The request member
/// that carries the document is then the only property there is to name.
const CONTENT_MEMBER: &str = "Content";

/// The most problem details one refusal reports: the modelled `Problems` list is `@length min
/// 1 max 50` (`com.amazonaws.connect#Problems`), so a content with more offending properties
/// than that reports the first fifty, in the order the document declares them.
const MAX_PROBLEMS: usize = 50;

/// One problem detail, for one offending property of a flow content: Connect's fixed
/// [`INVALID_PROPERTY_PREFIX`] followed by `path`.
///
/// Every path this module builds is a member name, or a member name under an indexed
/// `Actions` element, so the message stays well inside the 256 characters the modelled
/// `ProblemMessageString` admits.
fn invalid_property_problem(path: &str) -> ProblemDetail {
    ProblemDetail {
        message: Some(format!("{INVALID_PROPERTY_PREFIX}{path}")),
    }
}

/// One problem detail, for one required property an action does not carry: Connect's fixed
/// [`MISSING_PROPERTY_PREFIX`] followed by `path`.
fn missing_property_problem(path: &str) -> ProblemDetail {
    ProblemDetail {
        message: Some(format!("{MISSING_PROPERTY_PREFIX}{path}")),
    }
}

/// The properties one ACTION TYPE requires, by the path (or paths) each one can be carried
/// under inside that action.
///
/// An action's type decides what it takes: a block that reads one profile's object of one type
/// has to be told WHICH profile and WHICH type, or there is nothing for it to read — so Amazon
/// Connect refuses a flow whose action does not carry them rather than storing a flow that
/// cannot run. The entry is the Customer Profiles object-read block of the Amazon Connect Flow
/// language (Amazon Connect Administrator Guide, "Customer profiles block"), whose two required
/// properties are the ones that block cannot be run without; a type not named here states no
/// required property this service can check, so an action of it is accepted whatever it
/// carries. A type is added here only once what its own properties are is established, because
/// a property required in error refuses a flow Amazon Connect stores.
///
/// One property may be carried under more than ONE member — the object type under either the
/// flow language's `ObjectType` or the operation's own `ObjectTypeName` — and carrying it under
/// any of them satisfies the requirement, which is the same set the runtime reads it from
/// ([`super::contact_flow_execution`]). The FIRST path is the one a refusal names, so a block
/// carrying the property under none of them is pointed at the member the flow language spells.
///
/// Each path is relative to the action object, so the path a refusal reports is that path
/// under the action's own index in the submitted document.
const REQUIRED_ACTION_PROPERTIES: [(&str, &[&[&str]]); 1] = [(
    "GetCustomerProfileObject",
    &[
        &["Parameters.ProfileRequestData.ProfileId"],
        &[
            "Parameters.ProfileRequestData.ObjectType",
            "Parameters.ProfileRequestData.ObjectTypeName",
        ],
    ],
)];

/// The paths of the required properties the actions of `content` do not carry, in the order
/// the document declares the actions and [`REQUIRED_ACTION_PROPERTIES`] states the properties;
/// empty for a content whose every action carries what its type requires.
///
/// A path is the property's position inside the submitted content —
/// `Actions[0].Parameters.ProfileRequestData.ProfileId` — so a caller is pointed at its own
/// document and not at a fixed member. A property is carried when the action declares it under
/// any of the members it may travel in, with a value that is not empty: a member present but
/// blank names nothing either.
fn missing_property_paths(content: &str) -> Vec<String> {
    let Ok(::serde_json::Value::Object(document)) =
        ::serde_json::from_str::<::serde_json::Value>(content)
    else {
        return Vec::new();
    };
    let mut paths: Vec<String> = Vec::new();
    let actions = document
        .get("Actions")
        .and_then(::serde_json::Value::as_array);
    for (position, action) in actions.into_iter().flatten().enumerate() {
        let Some(kind) = action.get("Type").and_then(::serde_json::Value::as_str) else {
            continue;
        };
        let Some((_, required)) = REQUIRED_ACTION_PROPERTIES
            .iter()
            .find(|(named, _)| *named == kind)
        else {
            continue;
        };
        for carried_under in *required {
            if carried_under
                .iter()
                .all(|path| !carries_property(action, path))
            {
                let named = carried_under.first().copied().unwrap_or_default();
                paths.push(format!("{}.{named}", action_path(position)));
            }
        }
    }
    paths
}

/// Whether `action` carries the property at `path` — each `.`-separated step reached in turn,
/// and the value it ends at being something rather than nothing.
///
/// Every step goes through `get`, so an action that declares none of the path is reported as
/// not carrying the property rather than reached into: nothing here can fail on a content a
/// caller controls.
fn carries_property(action: &::serde_json::Value, path: &str) -> bool {
    let mut at = action;
    for step in path.split('.') {
        let Some(next) = at.get(step) else {
            return false;
        };
        at = next;
    }
    match at {
        ::serde_json::Value::Null => false,
        ::serde_json::Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

/// The problems a PUBLISHED flow's content is refused with: empty for a content the service
/// accepts, otherwise one [`ProblemDetail`] per offending property of the submitted document.
///
/// A content is accepted when it is a document of the Amazon Connect Flow language — a JSON
/// object declaring [`FLOW_DOCUMENT_MEMBERS`], whose `Actions` is a non-empty list of objects
/// each declaring [`FLOW_ACTION_MEMBERS`] under a distinct identifier, whose `StartAction`
/// names one of those actions, and each of whose actions carries the properties its own type
/// requires ([`REQUIRED_ACTION_PROPERTIES`]).
///
/// "The PUBLISHED status will initiate validation on the content. SAVED does not initiate
/// validation of the content" (the model's `ContactFlowStatus`-carrying members): a caller
/// reaches this only for the writes that publish, so a flow kept in `SAVED` is stored
/// whatever its content says. The checks are bounded by the document the request carried —
/// the flow language's own required members and the required properties of the action types
/// this service knows — so a flow whose actions are all of types stating no required property
/// is still accepted.
///
/// The document's own structure is judged first and the actions' required properties after
/// it, so a content wrong in both ways reports the outermost problems first; the list stays
/// inside the modelled `Problems` maximum ([`MAX_PROBLEMS`]) whichever check filled it.
pub fn flow_content_problems(content: &str) -> Vec<ProblemDetail> {
    let mut problems: Vec<ProblemDetail> = flow_content_problem_paths(content)
        .iter()
        .map(|path| invalid_property_problem(path))
        .collect();
    problems.extend(
        missing_property_paths(content)
            .iter()
            .map(|path| missing_property_problem(path)),
    );
    problems.truncate(MAX_PROBLEMS);
    problems
}

/// The paths of the properties a flow content is wrong at, bounded by [`MAX_PROBLEMS`]; empty
/// for a content the service accepts.
///
/// The order is the order the checks are made in: the document's own required members first,
/// in the order [`FLOW_DOCUMENT_MEMBERS`] states them, then the actions in the order the
/// submitted document declares them, and last the `StartAction` the actions are resolved
/// against — so a content wrong at several properties reports the outermost ones first.
///
/// A path is the property's position inside the submitted content: a top-level member by its
/// name (`StartAction`), a member of one action by its element's index (`Actions[0].Type`).
/// Every path is derived from the content the request carried, so a caller is pointed at its
/// own document and not at a fixed member.
///
/// A defect that only FOLLOWS from one already reported is not a second offending property:
/// the actions are walked only when `Actions` is itself a usable list, and `StartAction` is
/// resolved against the declared identifiers only when there are actions to resolve it
/// against, so one missing member is reported once.
fn flow_content_problem_paths(content: &str) -> Vec<String> {
    let Ok(::serde_json::Value::Object(document)) =
        ::serde_json::from_str::<::serde_json::Value>(content)
    else {
        // Not JSON at all, or JSON that is not an object: there is no property inside the
        // document to name, so the offending value is the content itself.
        return vec![CONTENT_MEMBER.to_string()];
    };

    let mut paths: Vec<String> = Vec::new();

    // Every lookup below goes through `get`, so a member the document does not declare is
    // reported as the problem it is rather than reached for: nothing here can fail on a
    // content a caller controls.
    for member in FLOW_DOCUMENT_MEMBERS {
        if document.get(member).is_none() {
            paths.push(member.to_string());
        }
    }

    let mut identifiers: BTreeSet<&str> = BTreeSet::new();
    let actions = document
        .get("Actions")
        .and_then(::serde_json::Value::as_array);
    match actions {
        // Declared, but not a list, or a list declaring no action at all: `Actions` itself is
        // the offending property. An absent one is already reported above.
        None => {
            if document.contains_key("Actions") {
                paths.push("Actions".to_string());
            }
        }
        Some(actions) if actions.is_empty() => paths.push("Actions".to_string()),
        Some(actions) => {
            for (position, action) in actions.iter().enumerate() {
                // Once the list the refusal can carry is full, nothing a later action says
                // can be reported, so the walk stops there rather than building paths a
                // bounded answer would drop.
                if paths.len() >= MAX_PROBLEMS {
                    break;
                }
                let Some(action) = action.as_object() else {
                    paths.push(action_path(position));
                    continue;
                };
                for member in FLOW_ACTION_MEMBERS {
                    let declared = action
                        .get(member)
                        .and_then(::serde_json::Value::as_str)
                        .filter(|value| !value.is_empty());
                    if declared.is_none() {
                        paths.push(action_member_path(position, member));
                    }
                }
                // An identifier two actions share is the SECOND action's own identifier: the
                // first declaration is what the rest of the document refers to.
                if let Some(identifier) = action
                    .get("Identifier")
                    .and_then(::serde_json::Value::as_str)
                    .filter(|value| !value.is_empty())
                {
                    if !identifiers.insert(identifier) {
                        paths.push(action_member_path(position, "Identifier"));
                    }
                }
            }
        }
    }

    // `StartAction` is the identifier the contact enters the flow at, so it is offending when
    // it is not a string at all or names no action the document declares — judged only once
    // the document declares actions to name.
    let start_action = document
        .get("StartAction")
        .and_then(::serde_json::Value::as_str);
    let resolvable = !identifiers.is_empty();
    match start_action {
        None => {
            if document.contains_key("StartAction") {
                paths.push("StartAction".to_string());
            }
        }
        Some(start_action) if resolvable && !identifiers.contains(start_action) => {
            paths.push("StartAction".to_string())
        }
        Some(_) => {}
    }

    paths.truncate(MAX_PROBLEMS);
    paths
}

/// The path of one element of the content's `Actions` list: `Actions[<index>]`, counting the
/// elements the way the submitted JSON document indexes them.
fn action_path(position: usize) -> String {
    format!("Actions[{position}]")
}

/// The path of one MEMBER of one element of the content's `Actions` list:
/// `Actions[<index>].<member>`.
fn action_member_path(position: usize, member: &str) -> String {
    format!("{}.{member}", action_path(position))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table every rule below is asserted over: a case name, a content, and the paths of
    /// the properties that content is wrong at, in the order they are reported.
    ///
    /// The rows walk the document's own structure: each required member of
    /// [`FLOW_DOCUMENT_MEMBERS`] left out in turn, each required member of
    /// [`FLOW_ACTION_MEMBERS`] left out of an action, an `Actions` of the wrong kind and an
    /// empty one, a repeated identifier, a `StartAction` naming no action, a defect nested
    /// under a LATER action, a content wrong at several properties at once, and the forms a
    /// content can fail to be JSON or an object in.
    fn cases() -> Vec<(&'static str, String, Vec<String>)> {
        let action = r#"{"Identifier":"a1","Type":"DisconnectParticipant"}"#;
        let paths = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        vec![
            (
                "the smallest document there is",
                format!(r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action}]}}"#),
                paths(&[]),
            ),
            (
                "two actions and metadata",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1","Type":"MessageParticipant","Transitions":{"NextAction":"a2"}},{"Identifier":"a2","Type":"DisconnectParticipant"}],"Metadata":{"x":1}}"#.to_string(),
                paths(&[]),
            ),
            (
                "not JSON at all",
                "this is not a flow".to_string(),
                paths(&["Content"]),
            ),
            (
                "a truncated object",
                r#"{"Version":"#.to_string(),
                paths(&["Content"]),
            ),
            ("a JSON array", "[]".to_string(), paths(&["Content"])),
            ("a JSON string", "\"flow\"".to_string(), paths(&["Content"])),
            (
                "an empty object",
                "{}".to_string(),
                paths(&["Version", "StartAction", "Actions"]),
            ),
            (
                "no Version",
                format!(r#"{{"StartAction":"a1","Actions":[{action}]}}"#),
                paths(&["Version"]),
            ),
            (
                "no StartAction",
                format!(r#"{{"Version":"2019-10-30","Actions":[{action}]}}"#),
                paths(&["StartAction"]),
            ),
            (
                "no Actions",
                r#"{"Version":"2019-10-30","StartAction":"a1"}"#.to_string(),
                paths(&["Actions"]),
            ),
            (
                "an Actions that is not a list",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":{}}"#.to_string(),
                paths(&["Actions"]),
            ),
            (
                "no actions at all",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[]}"#.to_string(),
                paths(&["Actions"]),
            ),
            (
                "an action with no Identifier",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Type":"DisconnectParticipant"}]}"#.to_string(),
                paths(&["Actions[0].Identifier"]),
            ),
            (
                "an action with no Type",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1"}]}"#
                    .to_string(),
                paths(&["Actions[0].Type"]),
            ),
            (
                "a LATER action with no Type",
                format!(
                    r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action},{{"Identifier":"a2"}}]}}"#
                ),
                paths(&["Actions[1].Type"]),
            ),
            (
                "an action that is not an object",
                r#"{"Version":"2019-10-30","StartAction":"a1","Actions":["step"]}"#.to_string(),
                paths(&["Actions[0]"]),
            ),
            (
                "an action whose Identifier is empty",
                r#"{"Version":"2019-10-30","StartAction":"","Actions":[{"Identifier":"","Type":"DisconnectParticipant"}]}"#.to_string(),
                paths(&["Actions[0].Identifier"]),
            ),
            (
                "two actions under one identifier",
                format!(r#"{{"Version":"2019-10-30","StartAction":"a1","Actions":[{action},{action}]}}"#),
                paths(&["Actions[1].Identifier"]),
            ),
            (
                "a StartAction naming no action of the document",
                format!(
                    r#"{{"Version":"2019-10-30","StartAction":"nowhere","Actions":[{action}]}}"#
                ),
                paths(&["StartAction"]),
            ),
            (
                "a StartAction that is not a string",
                format!(r#"{{"Version":"2019-10-30","StartAction":7,"Actions":[{action}]}}"#),
                paths(&["StartAction"]),
            ),
            (
                "several offending properties at once",
                format!(
                    r#"{{"Version":"2019-10-30","StartAction":"nowhere","Actions":[{{"Identifier":"a1"}},7,{action}]}}"#
                ),
                paths(&[
                    "Actions[0].Type",
                    "Actions[1]",
                    "Actions[2].Identifier",
                    "StartAction",
                ]),
            ),
        ]
    }

    /// A document of the flow language is accepted, and anything else is refused with the
    /// PATH of every property it is wrong at — taken from the submitted content, one path per
    /// offending property, in the order the document declares them.
    #[test]
    fn the_reported_paths_are_the_offending_properties_of_the_content() {
        for (case, content, expected) in cases() {
            let reported = flow_content_problem_paths(&content);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the offending paths {expected:?}, got {reported:?}"
            );
        }
    }

    /// Every problem a refused content reports is Connect's fixed invalid-property sentence
    /// followed by that property's path, and the list a refusal carries stays inside the
    /// bounds the modelled `Problems` (1..=50) and `ProblemMessageString` (1..=256) declare.
    #[test]
    fn every_problem_states_the_invalid_property_sentence_for_its_path() {
        for (case, content, expected) in cases() {
            let problems = flow_content_problems(&content);
            assert_eq!(
                problems.len(),
                expected.len(),
                "case {case:?}: expected one problem per offending property {expected:?}, got \
                 {problems:?}"
            );
            if expected.is_empty() {
                continue;
            }
            assert!(
                (1..=MAX_PROBLEMS).contains(&problems.len()),
                "case {case:?}: expected 1..={MAX_PROBLEMS} problems, got {}",
                problems.len()
            );
            for (path, problem) in expected.iter().zip(&problems) {
                let message = problem.message.clone().unwrap_or_default();
                assert_eq!(
                    message,
                    format!("Invalid property value. Path: {path}"),
                    "case {case:?}: expected the invalid-property sentence for {path:?}, got \
                     {message:?}"
                );
                assert!(
                    (1..=256).contains(&message.chars().count()),
                    "case {case:?}: expected a message of 1..=256 characters, got {} in \
                     {message:?}",
                    message.chars().count()
                );
            }
        }
    }

    /// A content wrong at more properties than the modelled `Problems` list can carry reports
    /// the first [`MAX_PROBLEMS`] of them, so the refusal stays inside the list's `@length`.
    #[test]
    fn the_reported_problems_stop_at_the_modelled_maximum() {
        for action_count in [MAX_PROBLEMS - 1, MAX_PROBLEMS, MAX_PROBLEMS + 7, 500] {
            // Each action declares an Identifier and no Type, so every action contributes
            // exactly one offending property.
            let actions: Vec<String> = (0..action_count)
                .map(|index| format!(r#"{{"Identifier":"a{index}"}}"#))
                .collect();
            let content = format!(
                r#"{{"Version":"2019-10-30","StartAction":"a0","Actions":[{}]}}"#,
                actions.join(",")
            );
            let problems = flow_content_problems(&content);
            let expected = action_count.min(MAX_PROBLEMS);
            assert_eq!(
                problems.len(),
                expected,
                "case {action_count} actions: expected {expected} problems, got {}",
                problems.len()
            );
            assert_eq!(
                problems.first().and_then(|problem| problem.message.clone()),
                Some("Invalid property value. Path: Actions[0].Type".to_string()),
                "case {action_count} actions: the first problem names the first offending \
                 property, got {problems:?}"
            );
        }
    }

    /// A content whose action does not carry a property its own TYPE requires is refused with
    /// that property's path inside the submitted document, under Connect's missing-property
    /// sentence — and an action carrying everything its type requires is accepted.
    ///
    /// The rows walk every required property of every type [`REQUIRED_ACTION_PROPERTIES`]
    /// names, each left out in turn, including under an action that is not the first; a
    /// property present but blank; and an action of a type stating no required property, which
    /// is accepted whatever it carries.
    #[test]
    fn an_action_missing_a_property_its_type_requires_is_refused_with_that_propertys_path() {
        let whole = r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
            {"ProfileRequestData":{"ProfileId":"$.Customer.ProfileId","ObjectType":"CTR",
            "UseLatest":"true"}}}"#;
        let flow = |actions: &str| {
            format!(r#"{{"Version":"2019-10-30","StartAction":"read","Actions":[{actions}]}}"#)
        };
        let cases: Vec<(&str, String, Vec<&str>)> = vec![
            ("an action carrying everything its type requires", flow(whole), vec![]),
            (
                "no ProfileId",
                flow(
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ObjectType":"CTR","UseLatest":"true"}}}"#,
                ),
                vec!["Actions[0].Parameters.ProfileRequestData.ProfileId"],
            ),
            (
                "no ObjectType",
                flow(
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ProfileId":"abc","UseLatest":"true"}}}"#,
                ),
                vec!["Actions[0].Parameters.ProfileRequestData.ObjectType"],
            ),
            (
                "the object type under the operation's own member name",
                flow(
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ProfileId":"abc","ObjectTypeName":"CTR"}}}"#,
                ),
                vec![],
            ),
            (
                "a ProfileId that is present but blank",
                flow(
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ProfileId":"","ObjectType":"CTR"}}}"#,
                ),
                vec!["Actions[0].Parameters.ProfileRequestData.ProfileId"],
            ),
            (
                "no ProfileRequestData at all",
                flow(
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":{}}"#,
                ),
                vec![
                    "Actions[0].Parameters.ProfileRequestData.ProfileId",
                    "Actions[0].Parameters.ProfileRequestData.ObjectType",
                ],
            ),
            (
                "a LATER action missing one",
                flow(
                    r#"{"Identifier":"first","Type":"UpdateContactAttributes","Parameters":
                       {"Attributes":{"branch":"success"}},
                       "Transitions":{"NextAction":"read"}},
                       {"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ProfileId":"abc"}}}"#,
                ),
                vec!["Actions[1].Parameters.ProfileRequestData.ObjectType"],
            ),
            (
                "an action of a type stating no required property",
                flow(
                    r#"{"Identifier":"read","Type":"DisconnectParticipant","Parameters":{}}"#,
                ),
                vec![],
            ),
        ];
        for (case, content, expected) in cases {
            let reported = missing_property_paths(&content);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the missing paths {expected:?}, got {reported:?}"
            );
            let problems = flow_content_problems(&content);
            let messages: Vec<String> = problems
                .iter()
                .map(|problem| problem.message.clone().unwrap_or_default())
                .collect();
            let wanted: Vec<String> = expected
                .iter()
                .map(|path| format!("Action is missing required property. Path: {path}"))
                .collect();
            assert_eq!(
                messages, wanted,
                "case {case:?}: expected the missing-property sentences {wanted:?}, got \
                 {messages:?}"
            );
        }
    }

    /// One row of the label table: the case, the label, and the flow id and content it names
    /// (or `None` for a label that names no content).
    type LabelRow = (&'static str, String, Option<(&'static str, ContactFlowContentView)>);
    /// A `ContactFlowId` label names a flow id and WHICH of that flow's two contents it
    /// addresses: the bare id and the flow's ARN address the published content, either of them
    /// with the `:$SAVED` qualifier the draft, and any other qualifier — a flow version, which
    /// nothing stores yet — names no content at all.
    #[test]
    fn a_label_names_the_flow_and_the_content_it_addresses() {
        let id = "11111111-2222-3333-4444-555555555555";
        let arn = format!("arn:aws:connect:us-east-1:000000000000:instance/i-1/contact-flow/{id}");
        let cases: Vec<LabelRow> = vec![
            (
                "the bare flow id",
                id.to_string(),
                Some((id, ContactFlowContentView::Published)),
            ),
            (
                "the flow ARN",
                arn.clone(),
                Some((id, ContactFlowContentView::Published)),
            ),
            (
                "the flow id with the $SAVED qualifier",
                format!("{id}:$SAVED"),
                Some((id, ContactFlowContentView::Saved)),
            ),
            (
                "the flow ARN with the $SAVED qualifier",
                format!("{arn}:$SAVED"),
                Some((id, ContactFlowContentView::Saved)),
            ),
            ("a numbered flow version", format!("{id}:3"), None),
            ("the ARN of a flow version", format!("{arn}:12"), None),
            ("an unknown qualifier", format!("{id}:$LATEST"), None),
            ("an empty qualifier", format!("{id}:"), None),
        ];
        for (case, label, expected) in cases {
            let reported = contact_flow_label_target(&label);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {label:?} to name {expected:?}, got {reported:?}"
            );
        }
    }

    /// The checksum is a function of the content bytes: the same content always checksums
    /// the same, a changed content always changes it, and the digest always has the form the
    /// modelled `FlowContentSha256` admits.
    #[test]
    fn the_checksum_follows_the_content() {
        let contents = [
            String::new(),
            "{}".to_string(),
            r#"{"Version":"2019-10-30"}"#.to_string(),
            "x".repeat(100_000),
        ];
        for content in &contents {
            let digest = flow_content_sha256(content);
            assert_eq!(
                digest,
                flow_content_sha256(content),
                "content {}: the same content checksums the same",
                content.len()
            );
            assert!(
                digest.len() == 64 && digest.chars().all(|c| c.is_ascii_alphanumeric()),
                "content {}: expected ^[a-zA-Z0-9]{{64}}$, got {digest:?}",
                content.len()
            );
            for other in &contents {
                assert_eq!(
                    digest == flow_content_sha256(other),
                    content == other,
                    "contents {} and {}: distinct contents checksum differently",
                    content.len(),
                    other.len()
                );
            }
        }
    }
}
