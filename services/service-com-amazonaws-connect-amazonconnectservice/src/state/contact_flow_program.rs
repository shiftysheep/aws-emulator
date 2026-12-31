// SPDX-License-Identifier: CC0-1.0

//! The flow DOCUMENT a contact is run through, read as the program it is: the actions it
//! declares, the transition each one hands the contact on through, and the references a
//! parameter resolves against while the contact is inside it.
//!
//! One concern, so one file. `ContactFlowContent` is "The JSON string that represents the
//! content of the flow" (`smithy_query(query="doc",shape="ContactFlow",member="Content")`) —
//! a document of the published Amazon Connect Flow language, whose `StartAction` names the
//! action a contact enters at and whose `Actions` each carry a `Type`, the `Parameters` that
//! type takes, and a `Transitions` object naming where the contact goes next: `NextAction`
//! when the action succeeded, and one `Errors` entry per failure the action can report.
//!
//! Only the shape of the document lives here: parsing it, picking the branch a failure takes,
//! and resolving a parameter written as a reference into another namespace. WHAT each action
//! type does — and everything that reaches another service to do it — belongs to the runtime
//! that walks the program ([`super::contact_flow_execution`]), so the document model can be
//! judged on its own.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// The members of a flow document this model reads, spelled as the flow language spells
/// them. [`super::contact_flow_content`] holds a published content to declaring the first
/// three, so a stored flow that was published always carries them.
const START_ACTION: &str = "StartAction";
/// See [`START_ACTION`].
const ACTIONS: &str = "Actions";
/// See [`START_ACTION`].
const IDENTIFIER: &str = "Identifier";
/// See [`START_ACTION`].
const TYPE: &str = "Type";
/// See [`START_ACTION`].
const PARAMETERS: &str = "Parameters";
/// See [`START_ACTION`].
const TRANSITIONS: &str = "Transitions";
/// See [`START_ACTION`].
const NEXT_ACTION: &str = "NextAction";
/// See [`START_ACTION`].
const ERRORS: &str = "Errors";
/// See [`START_ACTION`].
const ERROR_TYPE: &str = "ErrorType";

/// The `ErrorType` the flow language gives the catch-all error branch of an action: the
/// branch a failure the action declares no branch of its own for is handed to.
pub const GENERIC_ERROR_TYPE: &str = "NoMatchingError";

/// How many actions one run of a flow may execute before it is abandoned.
///
/// The EMULATOR's own bound: a flow document a caller controls can name itself in a cycle
/// (`a -> b -> a`), so the walk is counted rather than trusted to reach an end. Set well
/// above any flow a contact center runs.
pub const MAX_FLOW_ACTIONS: usize = 200;

/// Where a failing action hands the contact on: the `Errors` entry's own `ErrorType`, and the
/// action it transitions to.
#[derive(Debug, Clone)]
pub struct FlowErrorBranch {
    /// `ErrorType`: which failure this branch catches, or `None` for an entry that names
    /// none and therefore catches whatever the action reported.
    pub error_type: Option<String>,
    /// `NextAction`: the action the contact continues at.
    pub next_action: String,
}

/// One ACTION of a flow document: what it is, what it was parameterised with, and where it
/// hands the contact on.
///
/// The action's own `Identifier` is not kept on the action: it is the key the program holds
/// the action under ([`FlowProgram::actions`]), which is what every transition names it by.
#[derive(Debug, Clone)]
pub struct FlowAction {
    /// `Type`: which action this is, and therefore what executing it does.
    pub kind: String,
    /// `Parameters`, as the document carries them — an object for every action that takes
    /// any, and `Value::Null` for one that takes none.
    pub parameters: Value,
    /// `Transitions.NextAction`: where a SUCCEEDING action hands the contact on, or `None`
    /// for an action that ends the flow.
    pub next_action: Option<String>,
    /// `Transitions.Errors`, in the order the document declares them.
    pub error_branches: Vec<FlowErrorBranch>,
}

impl FlowAction {
    /// The value the parameter `name` carries, or `None` for an action that does not carry
    /// it.
    #[must_use]
    pub fn parameter(&self, name: &str) -> Option<&Value> {
        self.parameters.get(name)
    }

    /// The action a failure reported as `error_type` hands the contact on to, or `None` when
    /// this action declares no branch that catches it — which ends the flow there.
    ///
    /// The branch whose `ErrorType` IS that failure is the one the flow language names for
    /// it; a document that declares none for it falls back to the catch-all branch
    /// ([`GENERIC_ERROR_TYPE`]), then to an entry naming no error type at all. So an action
    /// that declares one error branch catches every failure it can report, and one that
    /// distinguishes them routes each failure where it says.
    #[must_use]
    pub fn error_branch(&self, error_type: &str) -> Option<&str> {
        let named = |wanted: Option<&str>| {
            self.error_branches
                .iter()
                .find(|branch| branch.error_type.as_deref() == wanted)
                .map(|branch| branch.next_action.as_str())
        };
        named(Some(error_type))
            .or_else(|| named(Some(GENERIC_ERROR_TYPE)))
            .or_else(|| named(None))
    }
}

/// A flow document read as the program a contact runs through.
#[derive(Debug, Clone)]
pub struct FlowProgram {
    /// `StartAction`: the identifier of the action a contact enters the flow at.
    start: String,
    /// Every declared action, by its own identifier. The FIRST declaration under an
    /// identifier is the one the rest of the document refers to, which is the same reading
    /// [`super::contact_flow_content`] holds a published content to.
    actions: BTreeMap<String, FlowAction>,
}

impl FlowProgram {
    /// The program `content` declares, or `None` for a content that declares no runnable
    /// program: one that is not a JSON object, names no start action, or declares no actions.
    ///
    /// Nothing here can fail on a content a caller controls: every member is reached through
    /// `get`, and a member of the wrong kind leaves the action without that part rather than
    /// ending the parse.
    #[must_use]
    pub fn parse(content: &str) -> Option<Self> {
        let Ok(Value::Object(document)) = serde_json::from_str::<Value>(content) else {
            return None;
        };
        let start = document.get(START_ACTION)?.as_str()?.to_string();
        let mut actions: BTreeMap<String, FlowAction> = BTreeMap::new();
        for declared in document.get(ACTIONS)?.as_array()? {
            let Some(declared) = declared.as_object() else {
                continue;
            };
            let Some(identifier) = declared.get(IDENTIFIER).and_then(Value::as_str) else {
                continue;
            };
            let Some(kind) = declared.get(TYPE).and_then(Value::as_str) else {
                continue;
            };
            let transitions = declared.get(TRANSITIONS);
            let action = FlowAction {
                kind: kind.to_string(),
                parameters: declared.get(PARAMETERS).cloned().unwrap_or(Value::Null),
                next_action: transitions
                    .and_then(|transitions| transitions.get(NEXT_ACTION))
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                error_branches: error_branches(transitions),
            };
            actions.entry(identifier.to_string()).or_insert(action);
        }
        (!actions.is_empty()).then_some(Self { start, actions })
    }

    /// The identifier of the action a contact enters this flow at.
    #[must_use]
    pub fn start(&self) -> &str {
        &self.start
    }

    /// The action this program declares under `identifier`, or `None` for an identifier it
    /// declares none under — which ends a walk that reached it.
    #[must_use]
    pub fn action(&self, identifier: &str) -> Option<&FlowAction> {
        self.actions.get(identifier)
    }
}

/// The error branches a `Transitions` object declares, in document order; empty for an action
/// that declares none or whose `Errors` is not a list of objects naming a next action.
fn error_branches(transitions: Option<&Value>) -> Vec<FlowErrorBranch> {
    let Some(errors) = transitions
        .and_then(|transitions| transitions.get(ERRORS))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    errors
        .iter()
        .filter_map(|branch| {
            Some(FlowErrorBranch {
                error_type: branch
                    .get(ERROR_TYPE)
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                next_action: branch.get(NEXT_ACTION)?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// The prefix a parameter value carries when it is a REFERENCE into one of the flow's
/// namespaces rather than a literal: `$.<Namespace>.<member>`.
pub const REFERENCE_PREFIX: &str = "$.";

/// The namespaces a running contact resolves a reference against: the contact's own
/// attributes, the customer profile a Customer Profiles block loaded, and whatever else the
/// runtime publishes while the contact is inside the flow.
///
/// "The attributes are standard Amazon Connect attributes, and can be accessed in flows just
/// like any other contact attributes" (`StartTaskContactRequest$Attributes`): the attributes a
/// contact carries are reachable from the flow, which is what a namespace is. Each namespace
/// is a flat map, because a reference names one member of one namespace.
#[derive(Debug, Clone, Default)]
pub struct FlowNamespaces {
    members: BTreeMap<String, BTreeMap<String, String>>,
}

impl FlowNamespaces {
    /// Publish `values` as the namespace `namespace`, replacing whatever it held — a block
    /// that loads a profile replaces the profile the flow can see rather than merging it.
    pub fn set(&mut self, namespace: &str, values: BTreeMap<String, String>) {
        self.members.insert(namespace.to_string(), values);
    }

    /// The members the namespace `namespace` holds, empty when nothing published it.
    #[must_use]
    pub fn namespace(&self, namespace: &str) -> BTreeMap<String, String> {
        self.members.get(namespace).cloned().unwrap_or_default()
    }

    /// `raw` with a reference resolved: the member of the namespace it names, EMPTY when it
    /// names one nothing published, and `raw` itself when it is not a reference at all.
    ///
    /// A reference that resolves to nothing is empty rather than left as its own text,
    /// because the text is the address of a value and not a value — a contact attribute set
    /// from an unresolved reference would otherwise read as the reference.
    #[must_use]
    pub fn resolved(&self, raw: &str) -> String {
        let Some(path) = raw.strip_prefix(REFERENCE_PREFIX) else {
            return raw.to_string();
        };
        let Some((namespace, member)) = path.split_once('.') else {
            return String::new();
        };
        self.members
            .get(namespace)
            .and_then(|values| values.get(member))
            .cloned()
            .unwrap_or_default()
    }
}

/// The text a JSON value carries as a flow parameter, or `None` for one that carries none.
///
/// A flow document is JSON, so a parameter a flow author wrote as a number or a boolean
/// arrives as that kind; the flow language passes every parameter on as text, so each is read
/// as the text it stands for. A structure or a list is not one value and carries no text.
#[must_use]
pub fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Every `(member, text)` pair the parameter object `data` carries, with each value's
/// references resolved against `namespaces`, in the order a JSON object declares them.
///
/// Members carrying neither text nor a nested object are left out: they name no value the
/// flow language can pass on.
#[must_use]
pub fn resolved_members(
    data: Option<&Map<String, Value>>,
    namespaces: &FlowNamespaces,
) -> Vec<(String, String)> {
    data.into_iter()
        .flatten()
        .filter_map(|(member, value)| {
            Some((member.clone(), namespaces.resolved(&value_text(value)?)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flow document that declares two actions, a success transition and two error
    /// branches — the shape every assertion below reads.
    fn two_step_flow() -> String {
        r#"{"Version":"2019-10-30","StartAction":"look-up","Actions":[
            {"Identifier":"look-up","Type":"GetCustomerProfile",
             "Parameters":{"ProfileRequestData":{"PhoneNumber":"$.Attributes.phone"}},
             "Transitions":{"NextAction":"found",
                            "Errors":[{"NextAction":"none","ErrorType":"NoneFoundError"},
                                      {"NextAction":"failed","ErrorType":"NoMatchingError"}]}},
            {"Identifier":"found","Type":"UpdateContactAttributes",
             "Parameters":{"Attributes":{"outcome":"found"}},
             "Transitions":{"NextAction":"stop"}},
            {"Identifier":"stop","Type":"DisconnectParticipant","Parameters":{}}]}"#
            .to_string()
    }

    /// A document of the flow language is read as the program it declares: its start action,
    /// every action under its own identifier, each one's type, parameters and success
    /// transition, and the error branches it declares in document order.
    #[test]
    fn a_document_is_read_as_the_program_it_declares() {
        let program = FlowProgram::parse(&two_step_flow()).expect("the document is a program");
        assert_eq!(
            program.start(),
            "look-up",
            "case two_step_flow: the start action is the one StartAction names, got {:?}",
            program.start()
        );
        let look_up = program.action("look-up").expect("the start action is declared");
        assert_eq!(
            look_up.kind, "GetCustomerProfile",
            "case two_step_flow: expected the declared type, got {:?}",
            look_up.kind
        );
        assert_eq!(
            look_up.next_action.as_deref(),
            Some("found"),
            "case two_step_flow: expected the declared NextAction, got {:?}",
            look_up.next_action
        );
        assert_eq!(
            look_up.error_branches.len(),
            2,
            "case two_step_flow: expected both error branches, got {:?}",
            look_up.error_branches
        );
        assert!(
            program.action("nowhere").is_none(),
            "case two_step_flow: an identifier the document does not declare names no action"
        );
    }

    /// The contents that declare no runnable program at all, each left unrun rather than
    /// half-run.
    #[test]
    fn a_content_that_declares_no_program_is_not_one() {
        let cases: Vec<(&str, &str)> = vec![
            ("not JSON at all", "this is not a flow"),
            ("a JSON array", "[]"),
            ("an empty object", "{}"),
            (
                "no StartAction",
                r#"{"Version":"2019-10-30","Actions":[{"Identifier":"a","Type":"X"}]}"#,
            ),
            ("no Actions", r#"{"Version":"2019-10-30","StartAction":"a"}"#),
            (
                "an Actions declaring nothing usable",
                r#"{"Version":"2019-10-30","StartAction":"a","Actions":[{"Type":"X"},"a",7]}"#,
            ),
        ];
        for (case, content) in cases {
            let parsed = FlowProgram::parse(content);
            assert!(
                parsed.is_none(),
                "case {case:?}: expected no program, got {parsed:?}"
            );
        }
    }

    /// Which branch a failure takes: the branch named for that failure, else the catch-all
    /// branch, else a branch naming no error type, else nothing — which ends the flow.
    #[test]
    fn a_failure_takes_the_branch_its_action_declares_for_it() {
        // (case, the Errors list, the failure, the action it transitions to)
        let cases: Vec<(&str, &str, &str, Option<&str>)> = vec![
            (
                "the branch named for the failure",
                r#"[{"NextAction":"none","ErrorType":"NoneFoundError"},
                    {"NextAction":"many","ErrorType":"MultipleFoundError"}]"#,
                "MultipleFoundError",
                Some("many"),
            ),
            (
                "the catch-all branch for a failure with none of its own",
                r#"[{"NextAction":"none","ErrorType":"NoneFoundError"},
                    {"NextAction":"failed","ErrorType":"NoMatchingError"}]"#,
                "MultipleFoundError",
                Some("failed"),
            ),
            (
                "the one branch an action declares",
                r#"[{"NextAction":"failed","ErrorType":"NoMatchingError"}]"#,
                "NoneFoundError",
                Some("failed"),
            ),
            (
                "a branch naming no error type",
                r#"[{"NextAction":"failed"}]"#,
                "NoneFoundError",
                Some("failed"),
            ),
            (
                "no branch that catches it",
                r#"[{"NextAction":"none","ErrorType":"NoneFoundError"}]"#,
                "MultipleFoundError",
                None,
            ),
            ("no branches at all", "[]", "NoneFoundError", None),
        ];
        for (case, errors, failure, expected) in cases {
            let content = format!(
                r#"{{"Version":"2019-10-30","StartAction":"a","Actions":[{{"Identifier":"a",
                   "Type":"GetCustomerProfile","Transitions":{{"Errors":{errors}}}}}]}}"#
            );
            let program = FlowProgram::parse(&content).expect("a test document is a program");
            let taken = program
                .action("a")
                .and_then(|action| action.error_branch(failure))
                .map(ToString::to_string);
            assert_eq!(
                taken.as_deref(),
                expected,
                "case {case:?}: expected {failure} to transition to {expected:?}, got {taken:?}"
            );
        }
    }

    /// A parameter written as a reference resolves to the member of the namespace it names;
    /// one naming nothing published resolves to nothing; anything else is the literal it is.
    #[test]
    fn a_reference_resolves_against_the_namespace_it_names() {
        let mut namespaces = FlowNamespaces::default();
        namespaces.set(
            "Attributes",
            [("phone".to_string(), "+15550100".to_string())]
                .into_iter()
                .collect(),
        );
        namespaces.set(
            "Customer",
            [("FirstName".to_string(), "Ada".to_string())]
                .into_iter()
                .collect(),
        );
        let cases: Vec<(&str, &str, &str)> = vec![
            ("a literal", "success", "success"),
            ("a contact attribute", "$.Attributes.phone", "+15550100"),
            ("a profile member", "$.Customer.FirstName", "Ada"),
            ("a member nothing published", "$.Customer.LastName", ""),
            ("a namespace nothing published", "$.External.x", ""),
            ("a reference naming no member", "$.Customer", ""),
            ("a literal that merely contains $", "a$b", "a$b"),
            ("an empty literal", "", ""),
        ];
        for (case, raw, expected) in cases {
            let resolved = namespaces.resolved(raw);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {raw:?} to resolve to {expected:?}, got {resolved:?}"
            );
        }
    }

    /// Every kind of JSON scalar a flow author can write a parameter as carries the text it
    /// stands for, and a structure or list carries none.
    #[test]
    fn a_parameter_carries_the_text_its_json_value_stands_for() {
        let cases: Vec<(&str, Value, Option<&str>)> = vec![
            ("a string", Value::String("x".to_string()), Some("x")),
            ("an integer", serde_json::json!(7), Some("7")),
            ("a boolean", Value::Bool(true), Some("true")),
            ("a null", Value::Null, None),
            ("an object", serde_json::json!({"a": 1}), None),
            ("a list", serde_json::json!([1]), None),
        ];
        for (case, value, expected) in cases {
            let text = value_text(&value);
            assert_eq!(
                text.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {text:?}"
            );
        }
    }
}
