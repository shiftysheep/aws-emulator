// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the TYPE a template parameter declaration names.
//!
//! The rule the rows below pin, in one sentence: an operation that declares the template
//! parameters of a managed permission version refuses a declaration whose `type` is outside
//! the value set `PermissionTemplateParameterType` admits as HTTP 400
//! `InvalidParameterException`, with a sentence naming THAT declaration — its own `name` and
//! the type it carried, both as the request wrote them — and the types that are admitted;
//! nothing is stored for a refused request, and a declaration typed inside the set (or
//! typed at all) is accepted and reads back.
//!
//! So the rows vary along what the rule generalises over:
//!
//! * WHICH value is outside the set: a type of another kind entirely, a case variant of an
//!   admitted value (lower and mixed), a value that only looks like one, and the empty
//!   string;
//! * WHERE the offending declaration stands in the list and HOW MANY well-typed
//!   declarations stand beside it, so the sentence names the declaration at fault rather
//!   than the first or the last;
//! * WHICH operation declares the parameters — the permission create and the version
//!   create;
//! * WHAT the admitted set is: every value the model declares, each accepted and read back,
//!   beside a declaration that names no type at all, which the optional member admits.
//!
//! And the half that is NOT relaxed: a request breaking any OTHER modelled requirement is
//! still refused, whether or not a declaration's type is wrong too — with the sentence this
//! service words that requirement with where it has one (the name a managed permission may
//! carry), and otherwise with the clause the framework's own constraint walk raises.
//!
//! A refused create stores nothing, which this suite reads back through `GetPermission`:
//! an ARN no permission answers to is the `UnknownResourceException` Resource Access
//! Manager words as "The permission `<arn>` does not exist."

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::ops::types::PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES;
use service_com_amazonaws_ram_amazonresourcesharing::state::{
    permission_arn, permission_name_too_long_message, EMPTY_NAME_MESSAGE,
    INVALID_PERMISSION_NAME_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// A resource type a customer managed permission can be created for.
const RESOURCE_TYPE: &str = "codebuild:Project";

/// An action that resource type's service supports, so every template below is a policy the
/// permission may carry.
const ACTION: &str = "codebuild:BatchGetProjects";

/// The types a declaration may name, as the sentence lists them. Written out rather than
/// read from the crate under test, and pinned against the model's own value set by
/// [`the_admitted_types_are_the_models_own`]; source:
/// `smithy_query(query="shape",shape="PermissionTemplateParameterType")`, whose values are
/// `STRING` and `STRING_LIST`.
const ADMITTED_TYPES: &str = "STRING, STRING_LIST";

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn create_permission_version(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermissionversion", Some(body)).await
}

async fn get_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/getpermission", Some(body)).await
}

/// A policy template allowing [`ACTION`] where `placeholders` stand for the declared
/// parameters, so a declaration below belongs to the template that uses it.
fn template(placeholders: &[String]) -> String {
    let condition: Value = placeholders
        .iter()
        .map(|name| {
            (
                format!("aws:PrincipalTag/{name}"),
                Value::String(format!("@{{{name}}}")),
            )
        })
        .collect::<serde_json::Map<String, Value>>()
        .into();
    json!({
        "Effect": "ALLOW",
        "Action": [ACTION],
        "Condition": {"StringEquals": condition},
    })
    .to_string()
}

/// One declaration, as a request writes one.
fn declaration(name: &str, parameter_type: &str) -> Value {
    json!({"name": name, "type": parameter_type, "description": format!("the {name} value")})
}

/// The sentence the service words a declaration typed outside the admitted set with.
fn refusal(name: &str, parameter_type: &str) -> String {
    format!("Parameter '{name}' has invalid type '{parameter_type}'. Allowed types: [{ADMITTED_TYPES}]")
}

/// The `(name, type)` pairs a reported permission declares.
fn declared(permission: &Value) -> Vec<(String, String)> {
    permission
        .get("permissionTemplateParameters")
        .and_then(Value::as_array)
        .map(|parameters| {
            parameters
                .iter()
                .map(|parameter| {
                    (
                        parameter
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        parameter
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the refusal table: a type outside the admitted set, and how many well-typed
/// declarations stand before and after the declaration that carries it.
struct Row {
    case: &'static str,
    parameter_type: &'static str,
    before: usize,
    after: usize,
}

/// The rows every refusal case below runs: a type of another kind, the lower-case and
/// mixed-case variants of admitted values, a value that only looks like one, and the empty
/// string — each at a different position of a differently sized declaration list.
const ROWS: &[Row] = &[
    Row {
        case: "a type of another kind entirely",
        parameter_type: "NUMBER",
        before: 0,
        after: 0,
    },
    Row {
        case: "the lower-case variant of an admitted value",
        parameter_type: "string",
        before: 1,
        after: 0,
    },
    Row {
        case: "the mixed-case variant of an admitted value",
        parameter_type: "String_List",
        before: 1,
        after: 1,
    },
    Row {
        case: "a value that only looks like an admitted one",
        parameter_type: "STRINGLIST",
        before: 2,
        after: 0,
    },
    Row {
        case: "a boolean type no parameter declares",
        parameter_type: "BOOLEAN",
        before: 0,
        after: 2,
    },
    Row {
        case: "no type at all, written as the empty string",
        parameter_type: "",
        before: 0,
        after: 1,
    },
];

/// The declarations one row sends, and the name of the one it types outside the set.
fn declarations(row: &Row) -> (Vec<Value>, String) {
    let offender = format!("p{}", row.before);
    let mut sent: Vec<Value> = (0..row.before)
        .map(|position| {
            declaration(
                &format!("p{position}"),
                PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
                    [position % PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES.len()],
            )
        })
        .collect();
    sent.push(declaration(&offender, row.parameter_type));
    sent.extend((0..row.after).map(|position| {
        declaration(
            &format!("p{}", row.before + 1 + position),
            PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
                [position % PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES.len()],
        )
    }));
    (sent, offender)
}

/// The placeholder names a row's declarations stand for.
fn placeholders(row: &Row) -> Vec<String> {
    (0..row.before + row.after + 1)
        .map(|position| format!("p{position}"))
        .collect()
}

#[tokio::test]
async fn a_create_naming_a_type_outside_the_set_is_refused_naming_the_declaration() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (sent, offender) = declarations(row);
        let name = format!("TypedOutsideTheSet{index}");
        let body = json!({
            "name": name,
            "resourceType": RESOURCE_TYPE,
            "policyTemplate": template(&placeholders(row)),
            "permissionTemplateParameters": Value::Array(sent),
        });

        let (status, answered) = create_permission(&router, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused with 400, got {status} with \
             {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidParameterException",
            "case {case:?}: expected InvalidParameterException, got {answered:?}"
        );
        assert_eq!(
            error_message(&answered),
            refusal(&offender, row.parameter_type),
            "case {case:?}: expected the sentence naming the declaration, got {answered:?}"
        );

        // Refused before anything was written: no permission holds the name the create
        // asked for, so a read of the ARN it would have had reports it unknown.
        let arn = permission_arn(REGION, &name);
        let (read_status, read) = get_permission(&router, &json!({"permissionArn": arn})).await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the refused permission to be unknown, got {read_status} \
             with {read:?}"
        );
        assert_eq!(
            error_code(&read),
            "UnknownResourceException",
            "case {case:?}: expected UnknownResourceException for {arn}, got {read:?}"
        );
        assert_eq!(
            error_message(&read),
            format!("The permission {arn} does not exist."),
            "case {case:?}: expected the sentence naming the ARN that resolves to nothing, got \
             {read:?}"
        );

        // And the name is still free: the same create, typed inside the set, is taken.
        let good = json!({
            "name": name,
            "resourceType": RESOURCE_TYPE,
            "policyTemplate": template(std::slice::from_ref(&offender)),
            "permissionTemplateParameters": [
                declaration(&offender, PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES[0]),
            ],
        });
        let (retry_status, created) = create_permission(&router, &good).await;
        assert_eq!(
            retry_status, 200,
            "case {case:?}: expected the well-typed create to be taken, got {retry_status} with \
             {created:?}"
        );
    }
}

#[tokio::test]
async fn a_version_create_naming_a_type_outside_the_set_is_refused_naming_the_declaration() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (sent, offender) = declarations(row);
        let name = format!("VersionTypedOutsideTheSet{index}");
        let first = json!({
            "name": name,
            "resourceType": RESOURCE_TYPE,
            "policyTemplate": template(&["kept".to_string()]),
            "permissionTemplateParameters": [
                declaration("kept", PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES[0]),
            ],
        });
        let (status, created) = create_permission(&router, &first).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the permission to be created, got {status} with {created:?}"
        );
        let arn = permission_arn(REGION, &name);

        let (status, answered) = create_permission_version(
            &router,
            &json!({
                "permissionArn": arn,
                "policyTemplate": template(&placeholders(row)),
                "permissionTemplateParameters": Value::Array(sent),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the version create to be refused with 400, got {status} \
             with {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidParameterException",
            "case {case:?}: expected InvalidParameterException, got {answered:?}"
        );
        assert_eq!(
            error_message(&answered),
            refusal(&offender, row.parameter_type),
            "case {case:?}: expected the sentence naming the declaration, got {answered:?}"
        );

        // Refused before anything was written: the permission still declares what its
        // first version declared.
        let (read_status, read) =
            get_permission(&router, &json!({"permissionArn": arn.clone()})).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the permission to read back, got {read_status} with {read:?}"
        );
        let permission = read
            .get("permission")
            .unwrap_or_else(|| panic!("case {case:?}: the read reported no permission: {read:?}"));
        assert_eq!(
            declared(permission),
            vec![(
                "kept".to_string(),
                PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES[0].to_string(),
            )],
            "case {case:?}: expected the refused version to have changed nothing, got {read:?}"
        );
    }
}

#[tokio::test]
async fn every_admitted_type_is_accepted_and_reads_back() {
    let router = emulator();

    // One declaration per value the model admits, plus one that names no type at all:
    // `PermissionTemplateParameterDeclaration$type` is optional, so a declaration without
    // one names no type outside the set.
    let mut sent: Vec<Value> = PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
        .iter()
        .enumerate()
        .map(|(position, parameter_type)| declaration(&format!("p{position}"), parameter_type))
        .collect();
    sent.push(json!({"name": "untyped"}));
    let mut names: Vec<String> = PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
        .iter()
        .enumerate()
        .map(|(position, _)| format!("p{position}"))
        .collect();
    names.push("untyped".to_string());
    let expected: Vec<(String, String)> = PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
        .iter()
        .enumerate()
        .map(|(position, parameter_type)| {
            (format!("p{position}"), (*parameter_type).to_string())
        })
        .chain([("untyped".to_string(), String::new())])
        .collect();

    let case = "every admitted type";
    let name = "EveryAdmittedType";
    let (status, created) = create_permission(
        &router,
        &json!({
            "name": name,
            "resourceType": RESOURCE_TYPE,
            "policyTemplate": template(&names),
            "permissionTemplateParameters": Value::Array(sent),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create to be taken, got {status} with {created:?}"
    );

    let arn = permission_arn(REGION, name);
    let (read_status, read) = get_permission(&router, &json!({"permissionArn": arn})).await;
    assert_eq!(
        read_status, 200,
        "case {case:?}: expected the permission to read back, got {read_status} with {read:?}"
    );
    let permission = read
        .get("permission")
        .unwrap_or_else(|| panic!("case {case:?}: the read reported no permission: {read:?}"));
    assert_eq!(
        declared(permission),
        expected,
        "case {case:?}: expected every declaration to read back as declared, got {read:?}"
    );
}

#[tokio::test]
async fn every_other_modelled_requirement_keeps_the_walks_own_refusal() {
    let router = emulator();

    // Each row breaks a requirement the model declares on another member — alone, and
    // beside a declaration typed outside the set — so admitting the one request the
    // handler words cannot be read as admitting any other. A requirement this service words
    // a sentence for states that sentence when it is all the request broke, and the walk's
    // own clause when the request broke something else too.
    let cases: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a name shorter than the declared minimum",
            json!({"name": ""}),
            Some(EMPTY_NAME_MESSAGE.to_string()),
        ),
        (
            // 36 is `PermissionName`'s declared maximum, the bound the rows above exceed.
            "a name longer than the declared maximum",
            json!({"name": "N".repeat(37)}),
            Some(permission_name_too_long_message(36)),
        ),
        (
            "a name outside the declared pattern",
            json!({"name": "no spaces allowed"}),
            Some(INVALID_PERMISSION_NAME_MESSAGE.to_string()),
        ),
    ];

    for (case, overlay, stated_alone) in &cases {
        for (declared_type, with) in [
            (None, "alone"),
            (Some("NUMBER"), "beside a type outside the set"),
        ] {
            let case = format!("{case} {with}");
            let mut body = json!({
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": template(&["p0".to_string()]),
            });
            for (member, value) in overlay.as_object().expect("the overlay is an object") {
                body[member] = value.clone();
            }
            if let Some(declared_type) = declared_type {
                body["permissionTemplateParameters"] =
                    json!([declaration("p0", declared_type)]);
            }

            let (status, answered) = create_permission(&router, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused with 400, got {status} with \
                 {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {answered:?}"
            );
            let message = error_message(&answered);
            match stated_alone.as_deref().filter(|_| declared_type.is_none()) {
                Some(sentence) => assert_eq!(
                    message, sentence,
                    "case {case:?}: expected this service's own sentence, got {message:?}"
                ),
                None => assert!(
                    message.contains("validation error") && message.contains("failed to satisfy"),
                    "case {case:?}: expected the constraint walk's own refusal, got {message:?}"
                ),
            }
        }
    }
}

/// The types the sentence lists are the model's own value set, in the order the service
/// states it: the one list, so neither this suite nor the service can list a set the model
/// does not declare.
#[test]
fn the_admitted_types_are_the_models_own() {
    assert_eq!(
        PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES.join(", "),
        ADMITTED_TYPES,
        "case the admitted set: expected the model's value set, got {:?}",
        PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
    );
}
