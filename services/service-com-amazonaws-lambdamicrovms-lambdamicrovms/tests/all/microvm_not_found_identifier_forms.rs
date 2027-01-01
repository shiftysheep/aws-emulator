// SPDX-License-Identifier: CC0-1.0

//! Which ADDRESS a MicroVM not-found refusal names: the identifier the request carried, or
//! the fixed token for a value that is no address of a MicroVM of this API.
//!
//! Every call addressed at a `microvmIdentifier` (`@length` 1..256, no `@pattern` —
//! `smithy_query(query="operation",operation="GetMicrovm,SuspendMicrovm,ResumeMicrovm,\
//! TerminateMicrovm,CreateMicrovmAuthToken,CreateMicrovmShellAuthToken")`) answers one
//! `ResourceNotFoundException` sentence built in one place, and that sentence has two forms:
//! a value written as one of this API's addresses — an ARN of its MicroVM resource type
//! carrying an id, or a HANDLE of the width and alphabet a resource of this API is named under
//! (`ImageName` is `@length(1..64)` `@pattern ^[a-zA-Z0-9-_]+$`), the kind prefix `microvm-`
//! with a handle and a name a caller brought of its own alike — is named exactly as the request
//! spelled it, while a value that is no such address is named by a fixed token and no caller
//! value reaches the body.
//!
//! The rows below span the shapes a value can take — both documented identifier forms, the
//! kind prefix with a remainder that is no UUID, the other spellings of a UUID, a value with
//! no kind prefix at all, an ARN of another vendor or another resource type, both bounds of
//! the width a handle is written in, and both bounds of the admitted length — rather than the
//! one shape any single probe happens to send. The wire harness (`emulator`, `call`,
//! `as_uri_value`) is the one `microvm_lifecycle` owns.
//!
//! That a MicroVM which EXISTS still resolves through both identifier forms is
//! `microvm_lifecycle::identifiers_resolve_by_id_or_by_the_stored_arn_only`'s subject: the
//! two forms are read by the store, and only the refusal's wording is decided here.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::microvm_lifecycle::{as_uri_value, call, emulator, ACCOUNT, REGION};

/// The fixed text every one of these refusals opens with.
const NOT_FOUND_PREFIX: &str = "MicroVM not found: ";

/// The token the sentence ends in for a value that is no address of a MicroVM of this API:
/// fixed text, angle brackets included, naming no caller value.
const INVALID_IDENTIFIER: &str = "<invalid-microvm-id>";

/// One operation addressed at a `microvmIdentifier`: the operation as the model names it,
/// the method the model binds it to, the URI it carries the identifier in, and the body it
/// takes (the two token mints have required members).
struct Surface {
    operation: &'static str,
    method: &'static str,
    uri: fn(&str) -> String,
    body: Option<fn() -> Value>,
}

/// Every operation whose 404 names a `microvmIdentifier`: the four instance operations and
/// the two MicroVM-endpoint token mints, which resolve the same member.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            operation: "GetMicrovm",
            method: "GET",
            uri: |value| format!("/2025-09-09/microvms/{value}"),
            body: None,
        },
        Surface {
            operation: "TerminateMicrovm",
            method: "DELETE",
            uri: |value| format!("/2025-09-09/microvms/{value}"),
            body: None,
        },
        Surface {
            operation: "SuspendMicrovm",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/suspend"),
            body: None,
        },
        Surface {
            operation: "ResumeMicrovm",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/resume"),
            body: None,
        },
        Surface {
            operation: "CreateMicrovmAuthToken",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/auth-token"),
            body: Some(|| json!({"expirationInMinutes": 15, "allowedPorts": [{"allPorts": {}}]})),
        },
        Surface {
            operation: "CreateMicrovmShellAuthToken",
            method: "POST",
            uri: |value| format!("/2025-09-09/microvms/{value}/shell-auth-token"),
            body: Some(|| json!({"expirationInMinutes": 15})),
        },
    ]
}

/// A UUID-shaped MicroVM id nothing holds, written the way this service mints one.
fn absent_id(uuid: &str) -> String {
    format!("microvm-{uuid}")
}

/// A label of `length` characters built from an alphabet that travels a URI path unchanged,
/// carrying the kind prefix a `microvmId` is written with.
fn prefixed_filler(length: usize) -> String {
    let handle = filler(length.saturating_sub("microvm-".len()));
    format!("microvm-{handle}")
}

/// A label of `length` characters built from an alphabet that travels a URI path unchanged.
fn filler(length: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-";
    (0..length)
        .map(|at| char::from(ALPHABET[at % ALPHABET.len()]))
        .collect()
}

/// One request against `surface` addressed at `identifier`.
async fn refusal(
    router: &MultiServiceRouter,
    surface: &Surface,
    identifier: &str,
) -> (u16, String, Value) {
    let uri = (surface.uri)(as_uri_value(identifier));
    let body = surface.body.map(|build| build());
    let (status, response) = call(router, surface.method, &uri, body).await;
    let message = response["message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (status, message, response)
}

/// Every label this suite sends, with the address the refusal must name for it: `Some(value)`
/// for a value written as an address of a MicroVM of this API — the refusal names it exactly
/// as sent — and `None` for one that is no such address, which the fixed token stands in for.
fn rows() -> Vec<(&'static str, String, Option<String>)> {
    let absent = absent_id("00000000-0000-0000-0000-000000000000");
    let drawn = absent_id("3f2504e0-4f89-41d3-9a0c-0305e82c3301");
    vec![
        // The two forms `MicrovmIdentifier` documents ("The ARN or ID of the MicroVm"), each
        // naming a MicroVM nothing holds: both are addresses, so both are named as sent.
        ("the id form, nothing holds it", absent.clone(), Some(absent.clone())),
        ("another drawn id, nothing holds it", drawn.clone(), Some(drawn.clone())),
        (
            "the ARN form this service mints",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm:{drawn}"),
            Some(format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm:{drawn}")),
        ),
        (
            "another account's ARN carrying an id",
            format!("arn:aws:lambda:{REGION}:999999999999:microvm:{drawn}"),
            Some(format!("arn:aws:lambda:{REGION}:999999999999:microvm:{drawn}")),
        ),
        (
            "another region's ARN carrying an id",
            format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:microvm:{drawn}"),
            Some(format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:microvm:{drawn}")),
        ),
        (
            "another partition's ARN carrying an id",
            format!("arn:aws-cn:lambda:cn-north-1:{ACCOUNT}:microvm:{drawn}"),
            Some(format!("arn:aws-cn:lambda:cn-north-1:{ACCOUNT}:microvm:{drawn}")),
        ),
        // Values written as a HANDLE of this API, whether or not they carry the kind prefix:
        // each reads as an address of a MicroVM, so each is named as sent.
        (
            "the kind prefix with no remainder",
            "microvm-".to_string(),
            Some("microvm-".to_string()),
        ),
        (
            "the kind prefix with a remainder that is no UUID",
            format!("microvm-{}", "0".repeat(36)),
            Some(format!("microvm-{}", "0".repeat(36))),
        ),
        (
            "an id with a suffix, as a client builds an absent one",
            format!("{drawn}-absent"),
            Some(format!("{drawn}-absent")),
        ),
        (
            "the kind prefix with an unhyphenated UUID",
            absent_id("3f2504e04f8941d39a0c0305e82c3301"),
            Some(absent_id("3f2504e04f8941d39a0c0305e82c3301")),
        ),
        (
            "the kind prefix with an upper-case UUID",
            absent_id("3F2504E0-4F89-41D3-9A0C-0305E82C3301"),
            Some(absent_id("3F2504E0-4F89-41D3-9A0C-0305E82C3301")),
        ),
        (
            "the id form at the width a handle of this API is bounded by",
            prefixed_filler(64),
            Some(prefixed_filler(64)),
        ),
        (
            "a bare word",
            "no-such-microvm".to_string(),
            Some("no-such-microvm".to_string()),
        ),
        (
            "the shortest label the member admits",
            filler(1),
            Some(filler(1)),
        ),
        (
            "a label of another service's id form",
            "mvm-00000000deadbeef".to_string(),
            Some("mvm-00000000deadbeef".to_string()),
        ),
        (
            "a label at that width carrying no kind prefix",
            filler(64),
            Some(filler(64)),
        ),
        // And the values that are no handle of this API: one written past that width, the
        // longest the member admits, and the ARN forms that address nothing.
        ("the id form one character past that width", prefixed_filler(65), None),
        ("a label one character past that width", filler(65), None),
        ("the longest label the member admits", filler(256), None),
        ("the longest label the member admits, prefixed", prefixed_filler(256), None),
        (
            "an ARN of this service carrying no id form",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm:not-an-id"),
            None,
        ),
        (
            "an ARN of another resource type carrying an id",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{drawn}"),
            None,
        ),
        (
            "an ARN of another vendor carrying an id",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:microvm:{drawn}"),
            None,
        ),
        (
            "an ARN missing its fields",
            "arn:aws:lambda".to_string(),
            None,
        ),
    ]
}

/// RULE: the 404 a MicroVM-addressed call answers names the `microvmIdentifier` the request
/// carried, exactly as sent, when that value is written as an ADDRESS of a MicroVM of this
/// API — a handle of the width and alphabet this service writes one in (the kind prefix with a
/// handle, an id with a suffix and a caller's own name included), or an ARN of its MicroVM
/// resource type carrying such an id — and otherwise ends in the fixed `<invalid-microvm-id>`
/// token, naming no caller value at all.
#[tokio::test]
async fn a_not_found_names_the_identifier_only_when_it_reads_as_a_microvm_address() {
    let router = emulator();

    for surface in surfaces() {
        for (row, identifier, named) in rows() {
            let case = format!("{} with {row}", surface.operation);
            let (status, message, response) = refusal(&router, &surface, &identifier).await;
            assert_eq!(
                status, 404,
                "case {case:?}: a label naming no MicroVM is the 404, got {status} {response}"
            );
            assert_eq!(
                response["__type"].as_str(),
                Some("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {response}"
            );
            let expected = match &named {
                Some(address) => format!("{NOT_FOUND_PREFIX}{address}"),
                None => format!("{NOT_FOUND_PREFIX}{INVALID_IDENTIFIER}"),
            };
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
