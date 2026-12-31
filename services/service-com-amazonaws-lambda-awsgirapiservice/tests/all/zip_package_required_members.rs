// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the members a .ZIP function's create has to supply.
//!
//! The rule under test: "if the deployment package is a .zip file archive, then you set the package
//! type to Zip. For a .zip file archive, the code property specifies the location of the .zip file.
//! You must also specify the handler and runtime properties" — so a create under that packaging is
//! held to three things, and AWS words a different sentence for each shortfall: a request that
//! supplies NO `Runtime` at all is short of a required value, one that supplies a runtime without a
//! `Handler` is told the pair is mandatory for a deployment package, and one whose `Code` names no
//! .zip source — including one that names a container image, which is a package of the other
//! packaging — is told to provide a source for the function code. A container-image function is
//! held to none of the three: it brings its own runtime and entry point.
//!
//! Why it matters to a client: a caller matching the documented sentence for one shortfall does not
//! recognize another's, and a request told to remove a member it has to replace re-sends the same
//! request.
//!
//! The rows differ along what the rule generalises over: WHICH of the members the request leaves
//! out, which packaging it states, and whether its `Code` names a source of the other packaging.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, seed_image, zip_file, Answer, REGION,
    ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The modelled 400 a request this service cannot serve is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The sentence a request that supplied no `Runtime` at all is refused with.
const RUNTIME_REQUIRED: &str = "Value 'runtime' is required, none supplied";

/// The sentence a request that supplied a runtime and no `Handler` is refused with.
const RUNTIME_AND_HANDLER_MANDATORY: &str =
    "Runtime and Handler are mandatory parameters for functions created with deployment packages.";

/// The sentence a request whose `Code` names no .zip source is refused with.
const NO_CODE_SOURCE: &str = "Please provide a source for function code.";

/// The `message` of an answer, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(
            || String::from_utf8_lossy(&answer.body).to_string(),
            str::to_string,
        )
}

/// One row: the members a create states beside its name and role, and the sentence it must be
/// refused with.
struct Row {
    case: &'static str,
    members: Value,
    refusal: &'static str,
}

/// The rows: each shortfall of the .zip packaging, and the request that is short in two ways at
/// once.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a .zip package with no Runtime",
            members: json!({
                "Handler": "index.handler",
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
            refusal: RUNTIME_REQUIRED,
        },
        Row {
            case: "a .zip package with neither Runtime nor Handler",
            members: json!({ "Code": { "ZipFile": zip_file(&package_bytes(64)) } }),
            refusal: RUNTIME_REQUIRED,
        },
        Row {
            case: "a .zip package with a Runtime and no Handler",
            members: json!({
                "Runtime": "python3.12",
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
            refusal: RUNTIME_AND_HANDLER_MANDATORY,
        },
        Row {
            case: "a .zip package whose Code names nothing",
            members: json!({
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": {},
            }),
            refusal: NO_CODE_SOURCE,
        },
        Row {
            case: "a .zip package whose Code names a container image and no .zip source",
            members: json!({
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": { "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/probe:latest" },
            }),
            refusal: NO_CODE_SOURCE,
        },
        Row {
            case: "a .zip package whose Code names BOTH a .zip source and a container image",
            members: json!({
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": {
                    "ZipFile": zip_file(&package_bytes(64)),
                    "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/probe:latest",
                },
            }),
            refusal: "Please don't provide ImageUri when creating a function with packageType Zip.",
        },
        Row {
            case: "a .zip package stated explicitly, with no Runtime",
            members: json!({
                "PackageType": "Zip",
                "Handler": "index.handler",
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
            refusal: RUNTIME_REQUIRED,
        },
    ]
}

/// RULE: each shortfall of the .zip packaging earns its own sentence, and nothing is created.
#[tokio::test]
async fn a_zip_create_is_told_which_of_its_members_is_missing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let name = format!("zip-members-{index}");
        let mut body = json!({ "FunctionName": name, "Role": ROLE });
        if let (Value::Object(target), Value::Object(members)) = (&mut body, &row.members) {
            for (member, value) in members {
                target.insert(member.clone(), value.clone());
            }
        }
        let answer = create_function(&router, &body).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, INVALID_PARAMETER.to_string()),
            "case {case:?}: expected 400 {INVALID_PARAMETER}, got {} {} {}",
            answer.status,
            answer.error_code(),
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            message(&answer),
            row.refusal,
            "case {case:?}: expected {:?}, got {:?}",
            row.refusal,
            message(&answer)
        );
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must leave no function behind, got {}",
            String::from_utf8_lossy(&read.body)
        );
    }
}

/// RULE: a container-image function is held to none of the three — it brings its own runtime and
/// entry point, so naming neither is no shortfall of its packaging: the create is SERVED and the
/// function is there to read back.
#[tokio::test]
async fn an_image_create_is_held_to_none_of_the_zip_packagings_members() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "image-members";
    let image_uri = format!("000000000000.dkr.ecr.{REGION}.amazonaws.com/image-members:v1");
    // The image is pushed through the registry's OWN surface on this engine, so what the create
    // resolves is an image the account holds rather than a reference this test composed.
    seed_image(&engine, &image_uri).await;

    let answer = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "PackageType": "Image",
            "Code": { "ImageUri": image_uri },
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case \"a container image stating neither Runtime nor Handler\": expected the create to \
         be served, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let read = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (
            read.status,
            read.json()
                .pointer("/Configuration/PackageType")
                .and_then(Value::as_str)
                .map(str::to_string)
        ),
        (200, Some("Image".to_string())),
        "case \"a container image stating neither Runtime nor Handler\": expected the function to \
         be read back as an image package, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}
