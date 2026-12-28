// SPDX-License-Identifier: CC0-1.0

//! WHERE in a submitted policy document a refusal of that document is.
//!
//! S3 states the condition of such a refusal in its `<Message>` — a fixed sentence per error
//! class, naming nothing of the request — and locates the part of the document it is about in
//! the `<Detail>` of the same error document: for a refusal about one ACTION of a statement, an
//! `Action` that statement carries beside the statement itself
//! (`Action "s3:GetObject" in Statement "AllowTheRead"`); for one about an ELEMENT a statement
//! owes, that statement and the element (`Statement "NO_ID-0" is missing "Resource" element`);
//! for one about a PRINCIPAL, the principal type the value stands under beside the value itself
//! (`"SERVICE" : "<value>"`).
//!
//! A statement is named by the `Sid` it states and, when it states none, by the placeholder S3
//! mints from its POSITION in the document ([`policy_statement_name`]) — so every `<Detail>`
//! about a statement names it the one way.
//!
//! One locator per part of a document, so every reading that faults one
//! ([`super::policy_action_fault`], the grammar's clause about a statement that owes an element
//! [`super::BucketPolicyDefect`], the principal readings) says where it is the same way and a
//! client parses one shape.

#[allow(unused_imports)]
use super::*;

/// The statement a policy-document refusal is about, as its `<Detail>` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyStatementLocation {
    /// The `Action` the statement is named by — the faulted one for a refusal about an
    /// action, and otherwise the first the statement carries. `None` for a statement naming
    /// none, which the grammar refuses before any of this is read.
    pub action: Option<String>,
    /// The statement itself, as a `<Detail>` calls it ([`policy_statement_name`]): the `Sid` it
    /// states, or the placeholder minted from its position when it states none.
    pub statement: String,
}

impl PolicyStatementLocation {
    /// Where the statement at `index` of the submitted document is: the first `Action` it
    /// names, and the name a `<Detail>` calls that statement by.
    #[must_use]
    pub fn of(
        statement: &::serde_json::Map<String, ::serde_json::Value>,
        index: usize,
    ) -> Self {
        Self {
            action: statement
                .get(ACTION_ELEMENT)
                .map(super::element_values)
                .unwrap_or_default()
                .first()
                .cloned(),
            statement: policy_statement_name(
                statement
                    .get(SID_ELEMENT)
                    .and_then(::serde_json::Value::as_str),
                index,
            ),
        }
    }

    /// The same statement, named by `action` rather than by the first action it carries —
    /// what a refusal ABOUT one action of a statement names it by.
    #[must_use]
    pub fn naming(self, action: &str) -> Self {
        Self {
            action: Some(action.to_string()),
            ..self
        }
    }

    /// The `<Detail>` of a refusal about one ACTION of the statement: the action and the
    /// statement, the action as the submitted document spells it and the statement as a
    /// `<Detail>` names it.
    #[must_use]
    pub fn detail(&self) -> String {
        let action = self.action.as_deref().unwrap_or_default();
        format!(
            "{ACTION_ELEMENT} \"{action}\" in Statement \"{}\"",
            self.statement
        )
    }

    /// The `<Detail>` of a refusal about an ELEMENT the statement OWES: the statement and the
    /// element it does not state.
    ///
    /// A refusal about a missing element cannot be located the way one about an action is:
    /// there is no faulted value to quote, and the statement may state no action either — so
    /// what this `<Detail>` carries is the statement's own name and the element.
    #[must_use]
    pub fn missing_element(&self, element: &str) -> String {
        format!(
            "Statement \"{}\" is missing \"{element}\" element",
            self.statement
        )
    }
}

/// The `Action` element, as a `<Detail>` names it.
pub const ACTION_ELEMENT: &str = "Action";

/// The name a `<Detail>` calls one statement of a submitted policy by: the `Sid` it states, and
/// — for a statement that states none — the placeholder S3 mints from the statement's POSITION
/// in the document ([`NO_ID_PLACEHOLDER_PREFIX`] and the index, counted from zero).
///
/// A statement is named by its `Sid` ("you can provide a `Sid` (statement ID) as an optional
/// identifier for the policy statement", the IAM policy language's own grammar), so a document
/// whose statements state none leaves a refusal nothing to quote — which is why S3 names such a
/// statement by where it is instead, and why the placeholder counts the statements as the
/// document writes them.
#[must_use]
pub fn policy_statement_name(sid: Option<&str>, index: usize) -> String {
    match sid.filter(|sid| !sid.is_empty()) {
        Some(sid) => sid.to_string(),
        None => format!("{NO_ID_PLACEHOLDER_PREFIX}{index}"),
    }
}

/// What S3 names a statement stating no `Sid` by, before the statement's own position.
const NO_ID_PLACEHOLDER_PREFIX: &str = "NO_ID-";

/// The element a statement states its own name under.
const SID_ELEMENT: &str = "Sid";

/// The PRINCIPAL a policy-document refusal is about, as its `<Detail>` names it: the principal
/// TYPE the value stands under, and the value itself.
///
/// A `Principal` element names its values under the TYPE that says how each is read (`AWS`,
/// `Service`, `Federated`, `CanonicalUser`), and the same text names different identities under
/// different types — so a refusal about one value says which type it was read as, in the one
/// shape this `<Detail>` carries ([`Self::detail`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyPrincipalLocation {
    /// The principal type the value stands under, as the document wrote the key.
    pub principal_type: String,
    /// The value itself, as the document spelled it.
    pub value: String,
}

impl PolicyPrincipalLocation {
    /// Where `value` is in `policy`: the principal type the document names it under.
    ///
    /// The statements are walked in the order the document writes them, so the pair reported is
    /// the first place the value is named. A value the document names as the untyped shorthand
    /// (`"Principal": "<value>"`) stands under the type S3 reads a shorthand as
    /// ([`UNTYPED_PRINCIPAL_TYPE`]), and a value that is itself a type KEY — the way a map
    /// keyed by a type the language does not define is reported — stands under itself.
    #[must_use]
    pub fn of(policy: &str, value: &str) -> Self {
        let named = |principal_type: &str| Self {
            principal_type: principal_type.to_string(),
            value: value.to_string(),
        };
        let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(policy) else {
            return named(UNTYPED_PRINCIPAL_TYPE);
        };
        super::policy_statements(&parsed)
            .unwrap_or_default()
            .into_iter()
            .filter_map(::serde_json::Value::as_object)
            .flat_map(|statement| {
                PRINCIPAL_ELEMENTS
                    .into_iter()
                    .filter_map(|element| statement.get(element))
            })
            .flat_map(typed_principal_values)
            .find(|(principal_type, named)| {
                named.as_str() == value || principal_type.as_str() == value
            })
            .map_or_else(
                || named(UNTYPED_PRINCIPAL_TYPE),
                |(principal_type, named)| Self {
                    principal_type,
                    value: named,
                },
            )
    }

    /// The `<Detail>` of the refusal: the principal type and the value, the type spelled the
    /// way S3's own document spells it — in capitals, because the `<Detail>` names the KIND of
    /// principal rather than quoting the document's key.
    #[must_use]
    pub fn detail(&self) -> String {
        format!(
            "\"{}\" : \"{}\"",
            self.principal_type.to_uppercase(),
            self.value
        )
    }
}

/// Every value one `Principal`/`NotPrincipal` element names, each beside the TYPE it stands
/// under: the values of a map keyed by principal type, and — for the two forms that name no
/// type — the values themselves under the type a shorthand is read as.
fn typed_principal_values(element: &::serde_json::Value) -> Vec<(String, String)> {
    match element {
        ::serde_json::Value::String(value) => {
            vec![(UNTYPED_PRINCIPAL_TYPE.to_string(), value.clone())]
        }
        ::serde_json::Value::Array(entries) => {
            entries.iter().flat_map(typed_principal_values).collect()
        }
        ::serde_json::Value::Object(types) => types
            .iter()
            .flat_map(|(principal_type, named)| {
                super::element_values(named)
                    .into_iter()
                    .map(|value| (principal_type.clone(), value))
                    .collect::<Vec<(String, String)>>()
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The statement elements that name PRINCIPALS: the element itself and its complement.
const PRINCIPAL_ELEMENTS: [&str; 2] = ["Principal", "NotPrincipal"];

/// The principal type S3 reads a value naming none as — the type an account and an IAM
/// identity stand under, which is what the untyped shorthand is read as.
const UNTYPED_PRINCIPAL_TYPE: &str = "AWS";
