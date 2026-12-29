// SPDX-License-Identifier: CC0-1.0

//! What the TYPE an input member's own model declares makes of the value a caller wrote for
//! it: the text `true` for a member the model declares a boolean is that truth, the text `7`
//! for one it declares a number is that number, and one value for a member it declares a LIST
//! is the list naming it.
//!
//! A caller that writes its request as a document of TEXT — an automation runbook, whose step
//! inputs are the text a YAML or JSON document carries and whose `{{ … }}` references resolve
//! to text — hands every value over as a string, whatever the called API declares it as. The
//! engines that run such a caller convert each value to the declared type before the request
//! is built, which is why a runbook that writes `Overwrite: "true"` or passes one resource id
//! to a list-typed member is served rather than refused.
//!
//! So this answers, for one call, the document the called API's own model types: the
//! declarations are read out of that service's Smithy model — the same file its emulator crate
//! is generated from, read through the ONE reading of it this runtime holds
//! ([`super::sdk_model`]) — so no member name and no type is stated here, and none can drift
//! from the surface the service serves.
//!
//! A value the declaration cannot be read as is left EXACTLY as the caller wrote it: the
//! called service is what judges a value it cannot place, and answers its own refusal for it,
//! rather than this seam guessing one. Nothing here is applied to a call an SDK CLIENT makes
//! ([`super::aws_api::AwsAccess`] dispatches those as the client built them): a client types
//! its caller's values itself and refuses the ones it cannot, so the conversion belongs to the
//! callers that write their requests as text and is asked for by them.

use ::std::collections::BTreeMap;

use ::serde_json::{Map, Value};

/// How deep into one input document the declared types are read.
///
/// The document is the CALLER's, so the descent carries its own bound rather than relying on
/// the model's: a shape that targets itself — a structure holding a list of itself, which
/// several AWS models declare — is read this many levels deep and no further, and anything
/// past it is left as written.
const MAX_DEPTH: usize = 8;

/// The prelude's own shapes a member may target although no service's model declares them.
const PRELUDE_BOOLEANS: [&str; 2] = ["smithy.api#Boolean", "smithy.api#PrimitiveBoolean"];
const PRELUDE_NUMBERS: [&str; 10] = [
    "smithy.api#Integer",
    "smithy.api#PrimitiveInteger",
    "smithy.api#Long",
    "smithy.api#PrimitiveLong",
    "smithy.api#Short",
    "smithy.api#PrimitiveShort",
    "smithy.api#Byte",
    "smithy.api#PrimitiveByte",
    "smithy.api#Float",
    "smithy.api#Double",
];

/// What one value of an input document is DECLARED as, where that declaration decides how the
/// text a caller wrote is read.
///
/// Only the declarations that decide something are held: a member declared a string carries
/// text whatever the caller wrote, so nothing of it is read by type
/// ([`Declared::Opaque`]), and a structure none of whose members decides anything is opaque
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declared {
    /// A `boolean`: the text of a truth is that truth.
    Boolean,
    /// A number of any width: the text of a number is that number.
    Number,
    /// A `list` or a `set`: one value is the list naming it, and every entry is declared as
    /// this.
    List(Box<Declared>),
    /// A `structure` or a `union`: these of its members carry a declaration, held under the
    /// member's own name and under the name `@jsonName` gives it on the wire.
    Members(BTreeMap<String, Declared>),
    /// A `map`: every value of it is declared as this.
    Values(Box<Declared>),
    /// Nothing here is read by type.
    Opaque,
}

/// The input document of `operation` of the service `service` names, with every value stated
/// as that operation's own model declares it; `None` when there is nothing to convert — this
/// emulator holds no model for the service, the operation's input declares nothing that
/// decides a reading, every value is already of the declared type, or the body is not an input
/// document at all.
///
/// `None` means the document travels exactly as the caller wrote it.
#[must_use]
pub fn as_the_api_declares(service: &str, operation: &str, body: &str) -> Option<String> {
    let held = super::sdk_model::client_exports(service);
    let operation = super::sdk_model::operation_named(service, operation)
        .modelled()?
        .to_string();
    let declared = held.input_types.get(&operation)?;
    let mut document = ::serde_json::from_str::<Value>(body).ok()?;
    if !document.is_object() {
        return None;
    }
    stated(&mut document, declared).then(|| document.to_string())
}

/// What each operation of one model declares its INPUT as, by the operation's own short name —
/// the name a caller names the API by. An operation whose input declares nothing that decides
/// a reading is not held at all.
///
/// Read from the shapes of a model that is ALREADY parsed, so the declarations come from the
/// same one reading of it every other question about the service is answered from
/// ([`super::sdk_model`]).
#[must_use]
pub fn input_types_of(shapes: &Map<String, Value>) -> BTreeMap<String, Declared> {
    let mut held = BTreeMap::new();
    for (id, shape) in shapes {
        if shape.get("type").and_then(Value::as_str) != Some("operation") {
            continue;
        }
        let Some(name) = id.split('#').next_back().filter(|name| !name.is_empty()) else {
            continue;
        };
        let Some(input) = shape
            .get("input")
            .and_then(|input| input.get("target"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let declared = declared_of(shapes, input, MAX_DEPTH);
        if declared != Declared::Opaque {
            held.insert(name.to_string(), declared);
        }
    }
    held
}

/// What the shape `target` declares its values as.
fn declared_of(shapes: &Map<String, Value>, target: &str, depth: usize) -> Declared {
    if depth == 0 {
        return Declared::Opaque;
    }
    if PRELUDE_BOOLEANS.contains(&target) {
        return Declared::Boolean;
    }
    if PRELUDE_NUMBERS.contains(&target) {
        return Declared::Number;
    }
    let Some(shape) = shapes.get(target) else {
        return Declared::Opaque;
    };
    match shape.get("type").and_then(Value::as_str) {
        Some("boolean") => Declared::Boolean,
        Some(
            "integer" | "long" | "short" | "byte" | "float" | "double" | "bigInteger"
            | "bigDecimal",
        ) => Declared::Number,
        Some("list" | "set") => Declared::List(Box::new(targeted(shapes, shape, "member", depth))),
        Some("map") => match targeted(shapes, shape, "value", depth) {
            Declared::Opaque => Declared::Opaque,
            held => Declared::Values(Box::new(held)),
        },
        Some("structure" | "union") => members_of(shapes, shape, depth),
        _ => Declared::Opaque,
    }
}

/// What the shape one member of `shape` targets declares its values as.
fn targeted(
    shapes: &Map<String, Value>,
    shape: &Value,
    member: &str,
    depth: usize,
) -> Declared {
    shape
        .get(member)
        .and_then(|held| held.get("target"))
        .and_then(Value::as_str)
        .map_or(Declared::Opaque, |target| {
            declared_of(shapes, target, depth - 1)
        })
}

/// What the members of one structure or union declare, under the member's own name and under
/// the name `@jsonName` gives it; opaque where none of them declares anything that decides a
/// reading.
fn members_of(shapes: &Map<String, Value>, shape: &Value, depth: usize) -> Declared {
    let mut held: BTreeMap<String, Declared> = BTreeMap::new();
    let members = shape.get("members").and_then(Value::as_object);
    for (member, declaration) in members.into_iter().flatten() {
        let Some(target) = declaration.get("target").and_then(Value::as_str) else {
            continue;
        };
        let declared = declared_of(shapes, target, depth - 1);
        if declared == Declared::Opaque {
            continue;
        }
        if let Some(wire) = declaration
            .get("traits")
            .and_then(|traits| traits.get("smithy.api#jsonName"))
            .and_then(Value::as_str)
        {
            held.insert(wire.to_string(), declared.clone());
        }
        held.insert(member.clone(), declared);
    }
    if held.is_empty() {
        Declared::Opaque
    } else {
        Declared::Members(held)
    }
}

/// State `value` as `declared` declares it, answering whether anything changed.
fn stated(value: &mut Value, declared: &Declared) -> bool {
    match declared {
        Declared::Boolean => match truth_of(value) {
            Some(truth) => {
                *value = Value::Bool(truth);
                true
            }
            None => false,
        },
        Declared::Number => match number_of(value) {
            Some(number) => {
                *value = number;
                true
            }
            None => false,
        },
        Declared::List(entries) => {
            let mut changed = false;
            if !value.is_array() {
                let Some(listed) = listed(value) else {
                    return false;
                };
                *value = Value::Array(listed);
                changed = true;
            }
            for item in value.as_array_mut().into_iter().flatten() {
                changed |= stated(item, entries);
            }
            changed
        }
        Declared::Values(values) => {
            let mut changed = false;
            for (_, held) in value.as_object_mut().into_iter().flatten() {
                changed |= stated(held, values);
            }
            changed
        }
        Declared::Members(members) => {
            let mut changed = false;
            for (member, held) in value.as_object_mut().into_iter().flatten() {
                if let Some(declared) = members.get(member) {
                    changed |= stated(held, declared);
                }
            }
            changed
        }
        Declared::Opaque => false,
    }
}

/// The truth the text of a value states; `None` for a value that is not the text of one —
/// including one that is already a boolean.
fn truth_of(value: &Value) -> Option<bool> {
    let text = value.as_str()?.trim();
    match text {
        _ if text.eq_ignore_ascii_case("true") => Some(true),
        _ if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

/// The number the text of a value states; `None` for a value that is not the text of one —
/// including one that is already a number.
fn number_of(value: &Value) -> Option<Value> {
    let text = value.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(whole) = text.parse::<i64>() {
        return Some(Value::from(whole));
    }
    text.parse::<f64>().ok().map(Value::from)
}

/// The list one value NAMES, for a member declared a list the caller wrote a single value for:
/// the values the text separates by commas — the form a caller that writes its request as text
/// states several values in — and the one value anything else states. `None` for a value that
/// names no list at all, which is left as written.
fn listed(value: &Value) -> Option<Vec<Value>> {
    match value {
        Value::String(text) => Some(
            text.split(',')
                .map(str::trim)
                .filter(|named| !named.is_empty())
                .map(|named| Value::String(named.to_string()))
                .collect(),
        ),
        Value::Number(_) | Value::Bool(_) => Some(vec![value.clone()]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every value of a call's input document travels as the type the called API's own
    /// model declares for that member, whatever form the caller wrote it in, and nothing else
    /// of the document changes.
    ///
    /// The rows span the declarations that decide a reading — a boolean, a number, a list, and
    /// a list inside a structure — each written the way a caller whose request is a document of
    /// text writes it, against the value the model's declaration makes of it. The operations
    /// are Systems Manager's own, which is the service an automation runbook's steps call most.
    #[test]
    fn a_value_written_as_text_travels_as_the_type_the_model_declares() {
        // (case, operation, the document as the caller wrote it, the member, the value it
        // must travel as)
        let rows: &[(&str, &str, Value, &str, Value)] = &[
            (
                "a boolean member written as text",
                "PutParameter",
                ::serde_json::json!({"Name": "/held", "Value": "v", "Overwrite": "true"}),
                "Overwrite",
                Value::Bool(true),
            ),
            (
                "the same member written as false",
                "PutParameter",
                ::serde_json::json!({"Name": "/held", "Overwrite": "false"}),
                "Overwrite",
                Value::Bool(false),
            ),
            (
                "a boolean member a caller already typed",
                "PutParameter",
                ::serde_json::json!({"Name": "/held", "Overwrite": true}),
                "Overwrite",
                Value::Bool(true),
            ),
            (
                "a list member written as one value",
                "GetParameters",
                ::serde_json::json!({"Names": "/held"}),
                "Names",
                ::serde_json::json!(["/held"]),
            ),
            (
                "a list member written as several values",
                "GetParameters",
                ::serde_json::json!({"Names": "/held, /other"}),
                "Names",
                ::serde_json::json!(["/held", "/other"]),
            ),
            (
                "a list member a caller already wrote as a list",
                "GetParameters",
                ::serde_json::json!({"Names": ["/held"]}),
                "Names",
                ::serde_json::json!(["/held"]),
            ),
            (
                "a number member written as text",
                "GetParameterHistory",
                ::serde_json::json!({"Name": "/held", "MaxResults": "7"}),
                "MaxResults",
                Value::from(7),
            ),
        ];

        for (case, operation, written, member, travels) in rows {
            let body = written.to_string();
            let sent = as_the_api_declares("ssm", operation, &body).unwrap_or(body);
            let document: Value = ::serde_json::from_str(&sent)
                .unwrap_or_else(|_| panic!("case {case:?}: expected a document, got {sent}"));
            assert_eq!(
                document.get(*member),
                Some(travels),
                "case {case:?}: expected {member} to travel as {travels}, got {sent}"
            );
            assert_eq!(
                document.get("Name"),
                written.get("Name"),
                "case {case:?}: expected the caller's own text members untouched, got {sent}"
            );
        }
    }

    /// A document with nothing to convert travels exactly as the caller wrote it: a value the
    /// declaration cannot be read as, a service this emulator holds no model for, a name that
    /// is no operation of it, and a body that is no input document.
    #[test]
    fn a_document_with_nothing_to_convert_travels_as_written() {
        // (case, service, operation, the body)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a value the declaration cannot be read as",
                "ssm",
                "PutParameter",
                r#"{"Name":"/held","Overwrite":"perhaps"}"#,
            ),
            (
                "a service this emulator holds no model for",
                "nonesuch",
                "CreateDomain",
                r#"{"DomainName":"held","EBSOptions":{"EBSEnabled":"true"}}"#,
            ),
            (
                "no operation of the service",
                "ssm",
                "Nonesuch",
                r#"{"Overwrite":"true"}"#,
            ),
            ("a body that is no document", "ssm", "PutParameter", "{"),
            (
                "a body that is no input document",
                "ssm",
                "PutParameter",
                "[]",
            ),
        ];

        for (case, service, operation, body) in rows {
            let answered = as_the_api_declares(service, operation, body);
            assert!(
                answered.is_none(),
                "case {case:?}: expected the document to travel as written, got {answered:?}"
            );
        }
    }

    /// RULE: the declarations are read out of the service's own model, so a member nested
    /// inside a structure of the input is read by its own declared type too.
    #[test]
    fn a_member_nested_in_the_input_is_read_by_its_own_declaration() {
        let shapes = ::serde_json::json!({
            "com.amazonaws.held#Hold": {
                "type": "operation",
                "input": {"target": "com.amazonaws.held#HoldRequest"},
            },
            "com.amazonaws.held#HoldRequest": {
                "type": "structure",
                "members": {
                    "Held": {"target": "com.amazonaws.held#Held"},
                    "Named": {"target": "smithy.api#String"},
                },
            },
            "com.amazonaws.held#Held": {
                "type": "structure",
                "members": {
                    "Enabled": {"target": "smithy.api#Boolean"},
                    "Sizes": {"target": "com.amazonaws.held#Sizes"},
                },
            },
            "com.amazonaws.held#Sizes": {
                "type": "list",
                "member": {"target": "smithy.api#Integer"},
            },
        });
        let shapes = shapes.as_object().expect("the shapes are an object").clone();
        let declared = input_types_of(&shapes);
        let held = declared.get("Hold").expect("the operation is held");
        let mut document = ::serde_json::json!({
            "Named": "as written",
            "Held": {"Enabled": "true", "Sizes": "1, 2"},
        });
        assert!(
            stated(&mut document, held),
            "expected the document to be stated as declared, got {document}"
        );
        assert_eq!(
            document,
            ::serde_json::json!({
                "Named": "as written",
                "Held": {"Enabled": true, "Sizes": [1, 2]},
            }),
            "expected every nested member read by its own declaration, got {document}"
        );
    }
}
