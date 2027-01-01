// SPDX-License-Identifier: CC0-1.0

//! What `PutParameter` refuses a member it may not carry, or a value a constraint forbids,
//! WITH — the error type, the member the sentence travels in, and the sentence itself — end to
//! end over the front door.
//!
//! RULES under test:
//!
//! * **A value that nests another parameter is refused with the `failed to satisfy constraint`
//!   sentence Parameter Store words a broken value constraint in**: fixed text, quoting no
//!   part of the value.
//! * **`aws:ec2:image` may be declared only on a `String` parameter** — it states that the
//!   value is an image id the service resolves, which it resolves for no other parameter type
//!   — so declaring it on any other type is refused and writes nothing.
//! * **A `KeyId` belongs to a `SecureString`**, so naming one on any other parameter type is a
//!   refusal of the REQUEST rather than of the key: it does not travel on the modelled
//!   `InvalidKeyId`, which is what a key id this endpoint cannot seal under earns.
//!
//! The tables' rows differ along what the rules generalise over: the form of the nesting
//! reference and where in the value it sits, every value of the modelled parameter-type enum,
//! whether the type is the request's own or one an overwrite re-types to, and both ways of
//! naming a KMS key. Each rule's accepting side is driven in the same pass — the value, data
//! type and key a parameter MAY carry round-trip — so no row passes against a handler that
//! refuses every put.
//!
//! Every case goes through the front door a client uses: the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.

use serde_json::{json, Value};

use crate::parameter_reserved_name_refusals::member;
use crate::parameter_store::{call, error_code, kms_key_with_alias, router, router_with_kms};

/// What a value nesting another parameter is refused with
/// (`smithy_query(query="doc", shape="PutParameterRequest", member="Value")`: "you can't
/// include values wrapped in double brackets {{}} or {{ssm:parameter-name}} in a parameter
/// value").
const NESTED_VALUE_MESSAGE: &str = concat!(
    r#"Parameter value failed to satisfy constraint: Parameter value can't nest another "#,
    r#"parameter. Do not use "{{}}" in the value."#,
);

/// The data type whose value is an image id
/// (`smithy_query(query="doc", shape="PutParameterRequest", member="DataType")`: "the
/// following data type values are supported. text aws:ec2:image aws:ssm:integration").
const DATA_TYPE_EC2_IMAGE: &str = "aws:ec2:image";

/// What a `KeyId` named on a parameter type that may not carry it is refused with: fixed text
/// naming the member and the one type it belongs to
/// (`smithy_query(query="doc", shape="PutParameterRequest", member="KeyId")`: "to use a custom
/// KMS key, choose the SecureString data type with the Key ID parameter").
const KEY_ID_MESSAGE: &str = "KeyId is required for SecureString type parameter only.";

/// The values of the modelled parameter-type enum
/// (`smithy_query(query="shape", shape="ParameterType")`).
const PARAMETER_TYPES: &[&str] = &["String", "StringList", "SecureString"];

/// A value nesting another parameter is refused with the constraint sentence, whatever form
/// the reference takes, and nothing of the value is in it.
#[tokio::test]
async fn a_nested_parameter_value_states_the_constraint_it_failed() {
    let router = router();
    // (case, the value)
    let rows: &[(&str, &str)] = &[
        ("a bare double-bracket reference", "{{/team/other}}"),
        ("an ssm-scheme reference", "{{ssm:other-parameter}}"),
        ("a reference inside a longer value", "prefix {{other}} suffix"),
        ("a reference with no closing brackets", "{{unclosed"),
    ];
    for (index, (case, value)) in rows.iter().enumerate() {
        let name = format!("/nested/case{index}");
        let (status, body) = call(
            &router,
            "PutParameter",
            &json!({ "Name": name, "Type": "String", "Value": value }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body), member(&body, "message")),
            (
                400,
                "ValidationException".to_string(),
                Some(NESTED_VALUE_MESSAGE.to_string())
            ),
            "case {case:?} ({value}): expected the constraint sentence, got {status} {body}"
        );
        let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&read)),
            (400, "ParameterNotFound".to_string()),
            "case {case:?}: the refused put wrote nothing, got {status} {read}"
        );
    }

    // A value carrying a SINGLE brace is no reference, so it is stored and reads back.
    let name = "/nested/single-brace";
    let value = "{not-a-reference}";
    let (status, body) = call(
        &router,
        "PutParameter",
        &json!({ "Name": name, "Type": "String", "Value": value }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a single brace is no nested parameter, got {status} {body}"
    );
    let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
    assert_eq!(
        (
            status,
            read.pointer("/Parameter/Value").and_then(Value::as_str)
        ),
        (200, Some(value)),
        "the accepted value round-trips, got {status} {read}"
    );
}

/// `aws:ec2:image` is served only on a `String` parameter: on any other parameter type the put
/// is refused and nothing is written.
#[tokio::test]
async fn the_image_data_type_is_refused_on_a_type_that_cannot_carry_it() {
    let router = router();
    // The value is an image id the published catalogue resolves, so the only thing deciding
    // each row is the parameter TYPE (a value that names no image lands nowhere).
    let image = crate::parameter_store::published_image_id(&router).await;
    for type_ in PARAMETER_TYPES {
        let name = format!("/image/{type_}");
        // A `StringList`'s value is a comma-separated list; one item keeps it a single id.
        let (status, body) = call(
            &router,
            "PutParameter",
            &json!({
                "Name": name,
                "Type": type_,
                "Value": image,
                "DataType": DATA_TYPE_EC2_IMAGE,
            }),
        )
        .await;
        if *type_ == "String" {
            assert_eq!(
                status, 200,
                "case {type_}: a String parameter carries the image data type, got {status} \
                 {body}"
            );
            let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
            assert_eq!(
                (
                    status,
                    read.pointer("/Parameter/DataType").and_then(Value::as_str)
                ),
                (200, Some(DATA_TYPE_EC2_IMAGE)),
                "case {type_}: the accepted parameter round-trips, got {status} {read}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body), member(&body, "message")),
            (
                400,
                "ValidationException".to_string(),
                Some(format!(
                    "The {DATA_TYPE_EC2_IMAGE} data type is not supported for the following \
                     input type: {type_}"
                ))
            ),
            "case {type_}: expected the data-type/type refusal, got {status} {body}"
        );
        let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&read)),
            (400, "ParameterNotFound".to_string()),
            "case {type_}: the refused put wrote nothing, got {status} {read}"
        );
    }

    // An overwrite that re-types a `String` image parameter is judged on the type it is being
    // re-typed TO, and leaves the stored version alone.
    let name = "/image/retyped";
    let (status, body) = call(
        &router,
        "PutParameter",
        &json!({
            "Name": name,
            "Type": "String",
            "Value": image,
            "DataType": DATA_TYPE_EC2_IMAGE,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the image parameter is written, got {status} {body}"
    );
    let (status, body) = call(
        &router,
        "PutParameter",
        &json!({ "Name": name, "Type": "SecureString", "Value": image, "Overwrite": true }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException".to_string()),
        "re-typing an image parameter is refused, got {status} {body}"
    );
    let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
    assert_eq!(
        (
            status,
            read.pointer("/Parameter/Version").and_then(Value::as_i64),
            read.pointer("/Parameter/Type").and_then(Value::as_str),
        ),
        (200, Some(1), Some("String")),
        "the refused overwrite burned no version, got {status} {read}"
    );
}

/// A `KeyId` named on a parameter type that cannot carry it is a request-validation refusal —
/// nothing is wrong with the key — and the put writes nothing; a `SecureString` naming a key
/// this endpoint holds is served.
#[tokio::test]
async fn a_key_id_on_a_type_that_cannot_carry_it_is_a_validation_refusal() {
    let router = router_with_kms();
    let alias = "alias/parameter-key";
    let key_id = kms_key_with_alias(&router, alias).await;

    // Both ways of naming the key, over both parameter types that may not carry one, so the
    // rule is about the TYPE rather than about the key.
    for named in [alias, key_id.as_str()] {
        for type_ in PARAMETER_TYPES
            .iter()
            .filter(|type_| **type_ != "SecureString")
        {
            let case = format!("{named} on a {type_}");
            let name = format!("/key-id/{type_}");
            let (status, body) = call(
                &router,
                "PutParameter",
                &json!({
                    "Name": name,
                    "Type": type_,
                    "Value": "plain",
                    "KeyId": named,
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body), member(&body, "message")),
                (
                    400,
                    "ValidationException".to_string(),
                    Some(KEY_ID_MESSAGE.to_string())
                ),
                "case {case:?}: expected the key-id refusal, got {status} {body}"
            );
            let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
            assert_eq!(
                (status, error_code(&read)),
                (400, "ParameterNotFound".to_string()),
                "case {case:?}: the refused put wrote nothing, got {status} {read}"
            );
        }
    }

    // The type the member belongs to takes it, so the rule does not refuse every `KeyId`.
    let name = "/key-id/secure";
    let (status, body) = call(
        &router,
        "PutParameter",
        &json!({
            "Name": name,
            "Type": "SecureString",
            "Value": "seal-me",
            "KeyId": alias,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a SecureString carries the key id, got {status} {body}"
    );
    let (status, read) = call(
        &router,
        "GetParameter",
        &json!({ "Name": name, "WithDecryption": true }),
    )
    .await;
    assert_eq!(
        (
            status,
            read.pointer("/Parameter/Value").and_then(Value::as_str)
        ),
        (200, Some("seal-me")),
        "the sealed value round-trips, got {status} {read}"
    );
}
