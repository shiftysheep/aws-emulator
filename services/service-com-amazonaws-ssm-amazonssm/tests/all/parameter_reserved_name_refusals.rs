// SPDX-License-Identifier: CC0-1.0

//! What a call addressed to a name Parameter Store keeps for itself is refused WITH — the
//! error type, the member the sentence travels in, and the sentence itself — end to end over
//! the front door.
//!
//! RULES under test:
//!
//! * **A name whose first hierarchy level carries a prefix Parameter Store keeps for itself
//!   is refused, and which refusal it earns follows from what the name ADDRESSES**: a name
//!   that states a hierarchy under that level addresses the reserved hierarchy, which is an
//!   authorization refusal carrying its sentence in `Message`, while a single-level name
//!   carrying the prefix only breaks the naming policy, which is a request-validation refusal
//!   carrying its sentence in `message`. Neither sentence quotes the rejected value back.
//! * **A read is held to that rule BEFORE the store is consulted**, over the narrower set of
//!   prefixes a read is closed to — the `aws` hierarchy is the one AWS publishes in and a read
//!   resolves names there — so a name no parameter could carry is refused as the unusable name
//!   it is rather than reported as a parameter that does not exist.
//!
//! The tables' rows differ along what the rules generalise over: which reserved prefix the
//! name carries, its casing, whether the prefix is the whole first level or only its head,
//! whether the name states a hierarchy and whether it names that hierarchy from the root, and
//! which operation asks (both single-name reads). Names that only LOOK reserved — a first
//! level ending in a prefix, a prefix below the first level — are written and read back in the
//! same pass, as is the published hierarchy a read resolves, so no row passes against a
//! handler that refuses every name.
//!
//! Every case goes through the front door a client uses: the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.

use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, router, PUBLISHED_IMAGE_ALIAS};

/// What a WRITE of a single-level name carrying a reserved prefix is refused with: fixed text
/// naming neither the value nor which prefix matched.
const WRITE_PREFIX_MESSAGE: &str =
    r#"Parameter name: can't be prefixed with "aws" or "ssm" (case-insensitive)."#;

/// What a READ of a name carrying the prefix nothing is published under is refused with: the
/// same opening clause over the prefixes a read is held to, plus the path grammar.
const READ_PREFIX_MESSAGE: &str = concat!(
    r#"Parameter name: can't be prefixed with "ssm" (case-insensitive). "#,
    r#"If formed as a path, it can consist of sub-paths divided by slash symbol; each "#,
    r#"sub-path can be formed as a mix of letters, numbers and the following 3 symbols .-_"#,
);

/// The value of ONE member of a refusal body, so a case can say which member the sentence
/// has to travel in rather than accepting either spelling.
///
/// Shared with `all/put_parameter_member_refusals.rs`, which asserts the same way about the
/// other refusals of the same operation.
pub(crate) fn member(body: &Value, name: &str) -> Option<String> {
    body[name].as_str().map(str::to_string)
}

/// A single-level name carrying a reserved prefix breaks the naming policy: 400
/// `ValidationException`, the sentence under `message`, and nothing of the name in it.
#[tokio::test]
async fn a_reserved_prefix_on_a_single_level_name_is_a_validation_refusal() {
    let router = router();
    // (case, the name)
    let rows: &[(&str, &str)] = &[
        ("the aws prefix as the head of the name", "awsconfig"),
        ("the ssm prefix as the head of the name", "ssmconfig"),
        ("the aws prefix in mixed case", "aWsconfig"),
        ("the ssm prefix in upper case", "SSMconfig"),
        ("the reserved prefix as the whole name", "ssm"),
        ("the prefix with the leading separator", "/ssmconfig"),
    ];
    for (case, name) in rows {
        let (status, body) = call(
            &router,
            "PutParameter",
            &json!({ "Name": name, "Type": "String", "Value": "refused" }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body), member(&body, "message")),
            (
                400,
                "ValidationException".to_string(),
                Some(WRITE_PREFIX_MESSAGE.to_string())
            ),
            "case {case:?} ({name}): expected the naming-policy refusal, got {status} {body}"
        );
    }
}

/// A name that ADDRESSES the reserved hierarchy is an authorization refusal: 400
/// `AccessDeniedException`, the sentence under `Message`, naming the canonical name.
#[tokio::test]
async fn a_reserved_hierarchy_is_an_authorization_refusal() {
    let router = router();
    // (case, the name, the canonical name the sentence names)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a reserved first level, unqualified",
            "aWsconfig/leaf",
            "aWsconfig/leaf",
        ),
        (
            "a reserved first level, fully qualified",
            "/ssmconfig/leaf",
            "ssmconfig/leaf",
        ),
        ("the reserved prefix as the first level", "/ssm/leaf", "ssm/leaf"),
        (
            "a deep hierarchy under a reserved level",
            "/AWSteam/service/leaf",
            "AWSteam/service/leaf",
        ),
    ];
    for (case, name, canonical) in rows {
        let (status, body) = call(
            &router,
            "PutParameter",
            &json!({ "Name": name, "Type": "String", "Value": "refused" }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body), member(&body, "Message")),
            (
                400,
                "AccessDeniedException".to_string(),
                Some(format!("No access to reserved parameter name: {canonical}."))
            ),
            "case {case:?} ({name}): expected the reserved-name denial, got {status} {body}"
        );
    }

    // A first level that merely ENDS in a reserved prefix, or carries one below the first
    // level, is nobody's business but the caller's: it is written and reads back.
    for (case, name) in [
        (
            "a first level ending in a reserved prefix",
            "/configaws/leaf",
        ),
        ("a reserved prefix below the first level", "/config/awsleaf"),
    ] {
        let (status, body) = call(
            &router,
            "PutParameter",
            &json!({ "Name": name, "Type": "String", "Value": "served" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({name}): the name is the account's own, got {status} {body}"
        );
        let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            (
                status,
                read.pointer("/Parameter/Value").and_then(Value::as_str)
            ),
            (200, Some("served")),
            "case {case:?} ({name}): the accepted name round-trips, got {status} {read}"
        );
    }
}

/// A read is held to the reserved-prefix rule before the store is consulted, so an
/// `ssm`-prefixed name is a 400 `ValidationException` rather than a parameter that is missing
/// — while the hierarchy AWS publishes in stays readable.
#[tokio::test]
async fn a_read_refuses_a_reserved_prefix_before_it_looks_for_the_parameter() {
    let router = router();
    // Both single-name reads, so the rule is not one handler's.
    let operations = ["GetParameter", "GetParameterHistory"];
    // (case, the name)
    let refused: &[(&str, &str)] = &[
        ("a single-level ssm-prefixed name", "ssmconfig"),
        ("an ssm-prefixed hierarchy", "/ssm/leaf"),
        ("the prefix in upper case", "/SSMteam/leaf"),
        ("the prefix with a version selector", "ssmconfig:1"),
    ];
    for operation in operations {
        for (case, name) in refused {
            let (status, body) = call(&router, operation, &json!({ "Name": name })).await;
            assert_eq!(
                (status, error_code(&body), member(&body, "message")),
                (
                    400,
                    "ValidationException".to_string(),
                    Some(READ_PREFIX_MESSAGE.to_string())
                ),
                "case {case:?} ({operation} {name}): expected the read refusal, got {status} \
                 {body}"
            );
        }
    }

    // The `aws` hierarchy is the one AWS publishes in, so a read of it resolves rather than
    // being refused — the row that stops the rule from closing every reserved prefix to a
    // read.
    let (status, body) = call(
        &router,
        "GetParameter",
        &json!({ "Name": PUBLISHED_IMAGE_ALIAS }),
    )
    .await;
    assert_eq!(
        (
            status,
            body.pointer("/Parameter/Name").and_then(Value::as_str)
        ),
        (200, Some(PUBLISHED_IMAGE_ALIAS)),
        "the published hierarchy stays readable, got {status} {body}"
    );

    // And a name the account simply never wrote is still the miss it was.
    let (status, body) = call(
        &router,
        "GetParameter",
        &json!({ "Name": "/team/never-written" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ParameterNotFound".to_string()),
        "an absent name is a miss rather than a refusal, got {status} {body}"
    );
}
