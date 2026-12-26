// SPDX-License-Identifier: CC0-1.0

//! Which resource-based policy documents this service ATTACHES, and what it says about one it
//! refuses.
//!
//! A `Policy` is "the resource policy. It must include the identity of the principal and the
//! actions allowed on this resource. This is formatted as a JSON string"
//! (`PutResourcePolicyInput$Policy`): the document is an authorization document this service
//! would have to enforce on one of ITS resources, so what it may say is narrower than what the
//! IAM JSON policy language admits in general, and a document outside that is refused rather
//! than stored. The clauses, each stated in this service's own policy-validation wording:
//!
//! * the ELEMENTS a statement must carry — a version string, an effect, an action, a principal
//!   and the resource the grant is about — each refused by the name of the element that is
//!   missing ([`missing_element_message`]), and the one element a resource policy of this
//!   service may not carry at all, the action's complement ([`prohibited_element_message`]);
//! * an `Action` element that is there and names nothing ([`EMPTY_ACTION_MESSAGE`]), and a
//!   `Statement` that is there and holds no statement ([`EMPTY_STATEMENT_MESSAGE`]);
//! * a `Version` outside the versions the language defines
//!   ([`INVALID_POLICY_VERSION_MESSAGE`]);
//! * and what one STATEMENT says, refused with the place that statement begins at in the
//!   document as it was sent ([`invalid_statement_message`]): the actions a resource policy of
//!   this service may grant are its own, named one by one — a wildcard names actions this
//!   service cannot enumerate a grant from ([`invalid_actions_fault`]) and another service's
//!   action names a grant this service could never enforce ([`FOREIGN_VENDOR_FAULT`]) — and the
//!   resource a statement names is the resource the document is being attached to
//!   ([`RESOURCE_MUST_MATCH_FAULT`]).
//!
//! Everything the clauses above do not name is left to the ONE reading of the policy language
//! this tree holds (`service_common::iam_policy`), whose refusal this service states as its own
//! fixed "this policy contains invalid Json" sentence ([`super::POLICY_INVALID_JSON_MESSAGE`]) —
//! with the statement EFFECT the one exception, because this API reads the two effects the
//! language defines WITHOUT REGARD TO CASE and refuses any other with the effect the statement
//! declared ([`super::policy_invalid_effect_message`]).
//!
//! Nothing is attached while any clause is broken, so a resource a refused attach named carries
//! the policy it carried before — for the reader, the empty document where it carried none.

use ::serde_json::Value;
use ::service_common::iam_policy;

/// The fixed text every sentence this validation states opens with: the service states WHICH
/// document validation refused the attach ahead of the clause that was broken, so a caller
/// branching on the prose has one prefix for the whole class.
const POLICY_VALIDATION_PREFIX: &str = "Policy validation error: ";

/// The element every statement of a resource policy of this service must declare, in the order
/// a document is read for them.
///
/// `Version` is the document's own; the rest are one statement's. The language itself lets a
/// document omit `Version` and a resource-based document omit `Resource` — the resource it is
/// attached to being the implicit one — so this is the narrower set this API applies, which is
/// what makes each of them a required FIELD here rather than a clause of the language.
const POLICY_VERSION_ELEMENT: &str = "Version";

/// The statement element naming whether the grant allows or denies.
const EFFECT_ELEMENT: &str = "Effect";

/// The statement element naming the actions granted.
const ACTION_ELEMENT: &str = "Action";

/// The statement element naming who the grant reaches.
const PRINCIPAL_ELEMENT: &str = "Principal";

/// The statement element naming the resource the grant is about.
const RESOURCE_ELEMENT: &str = "Resource";

/// The statement element a resource policy of this service may not carry: the complement of the
/// action, which grants every action EXCEPT the ones it names — a grant this service cannot
/// enumerate from the actions it can enforce.
const NOT_ACTION_ELEMENT: &str = "NotAction";

/// The document element holding the statements.
const STATEMENT_ELEMENT: &str = "Statement";

/// The service prefix every action a Kinesis resource policy may grant carries.
///
/// A resource-based policy of this service governs access to one of ITS resources, and the
/// actions that can be exercised on a data stream, a consumer or a channel are Amazon Kinesis
/// Data Streams' own — so a statement naming another service's action describes a grant this
/// service could never enforce, whatever resource the document names.
const KINESIS_ACTION_PREFIX: &str = "kinesis:";

/// The character an action name uses to stand for more than one action, which a resource policy
/// of this service may not name: each action it grants is named in full.
const ACTION_WILDCARD: char = '*';

/// How an attach refuses a document that does not declare an element this API requires: the
/// fixed text and the ELEMENT's own name, as the policy language spells it.
pub fn missing_element_message(element: &str) -> String {
    format!("{POLICY_VALIDATION_PREFIX}Missing required field {element}")
}

/// How an attach refuses a document declaring an element this API does not support at all: the
/// fixed text and the ELEMENT's own name.
pub fn prohibited_element_message(element: &str) -> String {
    format!("{POLICY_VALIDATION_PREFIX}Has prohibited field {element}")
}

/// How an attach refuses a statement whose `Action` element is there and names no action: the
/// element is required to NAME something, which is a different fault from leaving it out.
pub const EMPTY_ACTION_MESSAGE: &str =
    "Policy validation error: Missing required field Action cannot be empty!";

/// How an attach refuses a document whose `Statement` element is there and holds no statement:
/// the document says nothing at all, which the reading of it reports as the document it could
/// not parse into statements.
pub const EMPTY_STATEMENT_MESSAGE: &str =
    "Policy validation error: Could not parse the policy: Statement is empty!";

/// How an attach refuses a document whose `Version` is not one the policy language defines. The
/// sentence is the language's own ([`iam_policy::INVALID_POLICY_VERSION_MESSAGE`]) under this
/// service's policy-validation prefix, so one rejected version string reads the same wherever a
/// document is judged.
pub fn invalid_version_message() -> String {
    format!(
        "{POLICY_VALIDATION_PREFIX}{}",
        iam_policy::INVALID_POLICY_VERSION_MESSAGE
    )
}

/// How an attach refuses what one STATEMENT says: the fixed text, WHERE that statement begins in
/// the document as it was sent, and the fault.
///
/// The location is the statement's own place in the caller's text — the line and the column its
/// opening brace sits at ([`first_statement_position`]) — because the document is judged as it
/// was written, and that is the only way to point a document's author at one statement of it.
pub fn invalid_statement_message(line: usize, column: usize, fault: &str) -> String {
    format!(
        "{POLICY_VALIDATION_PREFIX}Resource policy contains invalid statement at line {line}, \
         column {column}: {fault}"
    )
}

/// The fault of a statement naming a resource other than the one the document is being attached
/// to: a resource policy governs access to THAT resource, so the resource element names it.
pub const RESOURCE_MUST_MATCH_FAULT: &str =
    "The resource policy's resource must be the same as the resource ARN.";

/// The fault of a statement naming another service's actions, which is a grant this service
/// could never enforce on one of its own resources.
pub const FOREIGN_VENDOR_FAULT: &str =
    "Action field includes AWS services that are inconsistent with specified vendor";

/// The fault of a statement naming actions this service cannot grant from a resource policy —
/// the wildcard spellings — listing them as the statement named them.
pub fn invalid_actions_fault(actions: &[String]) -> String {
    format!(
        "The resource policy cannot contain invalid actions: [{}].",
        actions.join(", ")
    )
}

/// The sentence the `Policy` `policy`, being attached to the resource `resource_arn`, is refused
/// with, and `None` for a document this service attaches.
///
/// The clauses are read in the order the module documents them: the document's own elements, then
/// each statement's elements, then the grammar of the policy language for anything they do not
/// name, and last what the statements SAY. So one broken document earns one sentence, and the
/// first clause it breaks is the one stated.
pub fn resource_policy_refusal(policy: &str, resource_arn: &str) -> Option<String> {
    let invalid_json = || super::POLICY_INVALID_JSON_MESSAGE.to_string();
    let Ok(document) = ::serde_json::from_str::<Value>(policy) else {
        return Some(invalid_json());
    };
    // A document that is not an object, and one declaring no statement at all, is no policy for
    // this reading to state a clause about: the policy language's own refusal stands.
    if !document.is_object() {
        return Some(invalid_json());
    }
    match document.get(STATEMENT_ELEMENT) {
        None => return Some(invalid_json()),
        Some(Value::Array(entries)) if entries.is_empty() => {
            return Some(EMPTY_STATEMENT_MESSAGE.to_string())
        }
        _ => {}
    }
    match document.get(POLICY_VERSION_ELEMENT) {
        None => return Some(missing_element_message(POLICY_VERSION_ELEMENT)),
        Some(Value::String(version)) if iam_policy::POLICY_VERSIONS.contains(&version.as_str()) => {}
        Some(_) => return Some(invalid_version_message()),
    }
    for statement in iam_policy::statements(&document) {
        if let Some(stated) = statement_element_refusal(statement) {
            return Some(stated);
        }
    }
    // What the clauses above do not name is left to the policy language's own reading of a
    // resource-based document ([`iam_policy::resource_policy_defect_of`]) — a statement that is
    // no object, and a principal element that names nothing — stated as the SERVICE states such
    // a document: the one fixed sentence its policy-document validation has, because the reading
    // that rejected the document, the offending bytes and the offset are details of that reading
    // and not of this API. The EFFECT is read above instead, because this API reads it without
    // regard to case and words its own refusal for it.
    match iam_policy::resource_policy_defect_of(&document) {
        None | Some(iam_policy::PolicyDefect::MissingEffect) => {}
        Some(_) => return Some(invalid_json()),
    }
    // The document IS a policy; what it SAYS is judged last, against the actions this service can
    // enforce on one of its own resources and the resource the attach addresses.
    let fault = statement_fault(&document, resource_arn)?;
    let (line, column) = first_statement_position(policy);
    Some(invalid_statement_message(line, column, &fault))
}

/// The sentence one statement's own ELEMENTS earn, and `None` for a statement declaring each of
/// them.
///
/// A statement that is not an object at all is no statement for this reading to name an element
/// of, so this service's one fixed sentence for a text its policy reading cannot read stands for
/// it — as it does for an `Effect` that is no string, which names no effect for the refusal to
/// carry.
fn statement_element_refusal(statement: &Value) -> Option<String> {
    let invalid_json = || super::POLICY_INVALID_JSON_MESSAGE.to_string();
    let Some(members) = statement.as_object() else {
        return Some(invalid_json());
    };
    if members.contains_key(NOT_ACTION_ELEMENT) {
        return Some(prohibited_element_message(NOT_ACTION_ELEMENT));
    }
    // "The `Effect` element is required and specifies whether the statement results in an allow
    // or an explicit deny", so the two values the policy language defines
    // ([`iam_policy::POLICY_EFFECTS`]) are the only ones a statement is read with — read WITHOUT
    // REGARD TO CASE, which is how this API reads the name of an effect, and refused with the
    // effect the statement declared, the one clause of a document whose refusal names a value.
    match members.get(EFFECT_ELEMENT) {
        None => return Some(missing_element_message(EFFECT_ELEMENT)),
        Some(Value::String(effect))
            if iam_policy::POLICY_EFFECTS
                .iter()
                .any(|defined| defined.eq_ignore_ascii_case(effect)) => {}
        Some(Value::String(effect)) => {
            return Some(super::policy_invalid_effect_message(effect))
        }
        Some(_) => return Some(invalid_json()),
    }
    match members.get(ACTION_ELEMENT) {
        None => return Some(missing_element_message(ACTION_ELEMENT)),
        Some(action) if names_nothing(action) => return Some(EMPTY_ACTION_MESSAGE.to_string()),
        Some(_) => {}
    }
    if !members.contains_key(PRINCIPAL_ELEMENT) {
        return Some(missing_element_message(PRINCIPAL_ELEMENT));
    }
    match members.get(RESOURCE_ELEMENT) {
        None => return Some(missing_element_message(RESOURCE_ELEMENT)),
        Some(resource) if names_nothing(resource) => {
            return Some(missing_element_message(RESOURCE_ELEMENT))
        }
        Some(_) => {}
    }
    None
}

/// Whether a policy element that IS declared names no value at all: a list with no entry, an
/// empty string, or a value the language reads no value out of. Read through the language's own
/// reading of "a string or an array of strings"
/// ([`iam_policy::element_values`]), so what counts as a value here is what counts as one
/// wherever an element is read.
fn names_nothing(element: &Value) -> bool {
    let values = iam_policy::element_values(element);
    values.is_empty() || values.iter().all(String::is_empty)
}

/// The fault the first offending statement of `document` carries, and `None` when every statement
/// says only what this service can enforce on the resource `resource_arn`.
///
/// Read in the order the faults are about the statement: the actions it grants first — the
/// wildcard spellings this service cannot enumerate a grant from, then another service's actions
/// — and the resource it names last.
fn statement_fault(document: &Value, resource_arn: &str) -> Option<String> {
    iam_policy::statements(document).into_iter().find_map(|statement| {
        let actions = statement
            .get(ACTION_ELEMENT)
            .map(iam_policy::element_values)
            .unwrap_or_default();
        let wildcards: Vec<String> = actions
            .iter()
            .filter(|action| action.contains(ACTION_WILDCARD))
            .cloned()
            .collect();
        if !wildcards.is_empty() {
            return Some(invalid_actions_fault(&wildcards));
        }
        if actions
            .iter()
            .any(|action| !action.to_ascii_lowercase().starts_with(KINESIS_ACTION_PREFIX))
        {
            return Some(FOREIGN_VENDOR_FAULT.to_string());
        }
        statement
            .get(RESOURCE_ELEMENT)
            .map(iam_policy::element_values)
            .unwrap_or_default()
            .iter()
            .any(|resource| resource != resource_arn)
            .then(|| RESOURCE_MUST_MATCH_FAULT.to_string())
    })
}

/// WHERE the statements of `policy` begin in the text as it was sent: the 1-based line the first
/// statement's opening brace sits on, and the 1-based column inside that line.
///
/// A document written on one line — which is what a serializer emits — places every statement on
/// line 1, so the column is the offset of that brace. The brace is found by reading forward from
/// the `Statement` element's own name, which is where the statements start whichever form they
/// are written in (one object, or a list of them).
///
/// A text carrying neither is the start of the document, so a location is always stated: this is
/// reached only for a document whose statements were already read out of it.
fn first_statement_position(policy: &str) -> (usize, usize) {
    let quoted = format!("\"{STATEMENT_ELEMENT}\"");
    let opening = policy
        .find(&quoted)
        .and_then(|at| policy[at..].find('{').map(|brace| at + brace))
        .unwrap_or_default();
    let line = policy[..opening].matches('\n').count() + 1;
    let column = policy[..opening]
        .rfind('\n')
        .map_or(opening, |newline| opening - newline - 1)
        + 1;
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN every document below is attached to.
    fn resource_arn() -> String {
        super::super::stream_arn("us-east-1", "policed")
    }

    /// A document that is attached as written, which each row below then takes a clause out of.
    fn well_formed(arn: &str) -> Value {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "Readers",
                "Effect": "Allow",
                "Principal": { "AWS": "arn:aws:iam::111122223333:root" },
                "Action": ["kinesis:GetRecords", "kinesis:GetShardIterator"],
                "Resource": arn,
            }],
        })
    }

    /// Every clause this validation states, each over a document breaking exactly that clause.
    #[test]
    fn each_clause_of_an_attached_document_earns_its_own_sentence() {
        let arn = resource_arn();
        let with = |change: fn(&mut Value)| {
            let mut document = well_formed(&arn);
            change(&mut document);
            document.to_string()
        };
        // (case, the document as it is sent, the sentence it earns)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            ("the document as written", well_formed(&arn).to_string(), None),
            (
                "no version element",
                with(|document| {
                    document.as_object_mut().expect("the document").remove("Version");
                }),
                Some(missing_element_message("Version")),
            ),
            (
                "a version the language does not define",
                with(|document| document["Version"] = ::serde_json::json!("2012-10-18")),
                Some(invalid_version_message()),
            ),
            (
                "the legacy version the language does define",
                with(|document| document["Version"] = ::serde_json::json!("2008-10-17")),
                None,
            ),
            (
                "a statement list holding no statement",
                with(|document| document["Statement"] = ::serde_json::json!([])),
                Some(EMPTY_STATEMENT_MESSAGE.to_string()),
            ),
            (
                "a statement declaring no effect",
                with(|document| {
                    document["Statement"][0]
                        .as_object_mut()
                        .expect("the statement")
                        .remove("Effect");
                }),
                Some(missing_element_message("Effect")),
            ),
            (
                "a statement declaring no action",
                with(|document| {
                    document["Statement"][0]
                        .as_object_mut()
                        .expect("the statement")
                        .remove("Action");
                }),
                Some(missing_element_message("Action")),
            ),
            (
                "a statement whose action list is empty",
                with(|document| document["Statement"][0]["Action"] = ::serde_json::json!([])),
                Some(EMPTY_ACTION_MESSAGE.to_string()),
            ),
            (
                "a statement naming no principal",
                with(|document| {
                    document["Statement"][0]
                        .as_object_mut()
                        .expect("the statement")
                        .remove("Principal");
                }),
                Some(missing_element_message("Principal")),
            ),
            (
                "a statement naming no resource",
                with(|document| {
                    document["Statement"][0]
                        .as_object_mut()
                        .expect("the statement")
                        .remove("Resource");
                }),
                Some(missing_element_message("Resource")),
            ),
            (
                "a statement carrying the action's complement",
                with(|document| {
                    document["Statement"][0]["NotAction"] =
                        ::serde_json::json!(["kinesis:PutRecord"]);
                }),
                Some(prohibited_element_message("NotAction")),
            ),
        ];

        for (case, policy, expected) in rows {
            let stated = resource_policy_refusal(&policy, &arn);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// What a statement SAYS is refused with the place that statement begins at in the document
    /// as it was sent, and the fault its own clause names.
    #[test]
    fn a_statement_fault_names_the_place_the_statement_begins_at() {
        let arn = resource_arn();
        let with_action = |action: Value| {
            let mut document = well_formed(&arn);
            document["Statement"][0]["Action"] = action;
            document.to_string()
        };
        // (case, the document, the fault its statement earns)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "every action of this service",
                with_action(::serde_json::json!(["kinesis:*"])),
                invalid_actions_fault(&["kinesis:*".to_string()]),
            ),
            (
                "a prefix of this service's actions",
                with_action(::serde_json::json!("kinesis:Get*")),
                invalid_actions_fault(&["kinesis:Get*".to_string()]),
            ),
            (
                "every action there is",
                with_action(::serde_json::json!(["*"])),
                invalid_actions_fault(&["*".to_string()]),
            ),
            (
                "two wildcard actions, both named",
                with_action(::serde_json::json!(["kinesis:Get*", "kinesis:Put*"])),
                invalid_actions_fault(&["kinesis:Get*".to_string(), "kinesis:Put*".to_string()]),
            ),
            (
                "another service's action",
                with_action(::serde_json::json!(["logs:PutLogEvents"])),
                FOREIGN_VENDOR_FAULT.to_string(),
            ),
            (
                "another service's action beside this service's own",
                with_action(::serde_json::json!(["kinesis:GetRecords", "s3:GetObject"])),
                FOREIGN_VENDOR_FAULT.to_string(),
            ),
            (
                "the resource wildcard",
                {
                    let mut document = well_formed(&arn);
                    document["Statement"][0]["Resource"] = ::serde_json::json!("*");
                    document.to_string()
                },
                RESOURCE_MUST_MATCH_FAULT.to_string(),
            ),
            (
                "another resource of this service",
                {
                    let mut document = well_formed(&arn);
                    document["Statement"][0]["Resource"] =
                        ::serde_json::json!(super::super::stream_arn("us-east-1", "another"));
                    document.to_string()
                },
                RESOURCE_MUST_MATCH_FAULT.to_string(),
            ),
        ];

        for (case, policy, fault) in rows {
            let (line, column) = first_statement_position(&policy);
            let expected = Some(invalid_statement_message(line, column, &fault));
            let stated = resource_policy_refusal(&policy, &arn);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The place a statement begins at is read off the text as it was SENT: the column is the
    /// offset of the first statement's opening brace on its own line, and the line is the line
    /// that brace sits on.
    #[test]
    fn the_statements_place_is_read_off_the_text_as_sent() {
        // (case, the text, the line and column its statements begin at)
        let rows: [(&str, &str, (usize, usize)); 4] = [
            (
                "a document on one line",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow"}]}"#,
                (1, 38),
            ),
            (
                "the same document with the statements first",
                r#"{"Statement":[{"Effect":"Allow"}],"Version":"2012-10-17"}"#,
                (1, 15),
            ),
            (
                "one statement written as the object itself",
                r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow"}}"#,
                (1, 37),
            ),
            (
                "a document written over several lines",
                "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\"Effect\": \"Allow\"}\n  ]\n}",
                (4, 5),
            ),
        ];

        for (case, policy, expected) in rows {
            let stated = first_statement_position(policy);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the statements at {expected:?}, got {stated:?}"
            );
        }
    }

    /// A text that is no policy document at all keeps this service's one fixed sentence for a
    /// document its policy reading cannot read, whatever is wrong with it.
    #[test]
    fn a_text_that_is_no_policy_document_keeps_the_one_fixed_sentence() {
        let arn = resource_arn();
        let invalid_json = Some(super::super::POLICY_INVALID_JSON_MESSAGE.to_string());
        for case in [
            "{not json",
            "\"a string\"",
            "5",
            "[]",
            "{}",
            r#"{"Version":"2012-10-17"}"#,
            r#"{"Version":"2012-10-17","Statement":["kinesis:GetRecords"]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Effect":2012,"Action":"kinesis:GetRecords",
                "Principal":{"AWS":"*"},"Resource":"*"}]}"#,
        ] {
            let stated = resource_policy_refusal(case, &arn);
            assert_eq!(
                stated, invalid_json,
                "case {case:?}: expected {invalid_json:?}, got {stated:?}"
            );
        }
    }

    /// An `Effect` the language does not define is refused with the effect the statement
    /// declared, which is the one clause of a document whose refusal names a value — while the
    /// two it does define are read without regard to case.
    #[test]
    fn an_undefined_effect_is_named_back() {
        let arn = resource_arn();
        for effect in ["Permit", "allow ", "DENY!", ""] {
            let mut document = well_formed(&arn);
            document["Statement"][0]["Effect"] = ::serde_json::json!(effect);
            let stated = resource_policy_refusal(&document.to_string(), &arn);
            let expected = Some(super::super::policy_invalid_effect_message(effect));
            assert_eq!(
                stated, expected,
                "case {effect:?}: expected {expected:?}, got {stated:?}"
            );
        }
        for effect in ["Allow", "allow", "ALLOW", "Deny", "deny", "dEnY"] {
            let mut document = well_formed(&arn);
            document["Statement"][0]["Effect"] = ::serde_json::json!(effect);
            let stated = resource_policy_refusal(&document.to_string(), &arn);
            assert_eq!(
                stated, None,
                "case {effect:?}: expected an effect the language defines to be read, got \
                 {stated:?}"
            );
        }
    }
}
