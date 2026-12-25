// SPDX-License-Identifier: CC0-1.0

//! What the DataZone resource-TAGGING plane's answers carry: the status and body of a
//! tagging WRITE, and the sentences its two refusals state.
//!
//! Three rules, each asserted over a TABLE of inputs rather than one recorded request.
//!
//! 1. A success whose modelled output declares no member, for an operation whose `@http`
//!    code the model leaves DEFAULTED, is answered `204 No Content` with no body at all —
//!    `TagResource` (POST `/tags/{resourceArn}`) and `UntagResource` (DELETE
//!    `/tags/{resourceArn}`) both have an empty output and a defaulted code
//!    (`smithy_query(query="operation",operation="TagResource,UntagResource")`), so neither
//!    leaves its caller anything to parse. A success that DOES report members keeps its 200
//!    and its body, which `ListTagsForResource` is here to show.
//! 2. An ARN the plane cannot resolve is refused with the shared tagging layer's own
//!    not-found class (404) and FIXED text that echoes no part of the request: whichever
//!    resource was addressed, and by whichever of the three operations, the sentence is the
//!    same and the ARN does not appear in it.
//! 3. A `TagResource` request supplying a key carrying the reserved `aws:` prefix is refused
//!    with that layer's bad-request class (400) and FIXED text naming the rule, which carries
//!    no part of the request either.
//!
//! WHICH class each of those refusals names is the neighbouring suite's subject
//! ([`crate::tagging_plane_error_type`]); here they are the status and the sentence.
//!
//! The tag SETS those calls operate on are the neighbouring suite's subject
//! ([`crate::resource_tagging`]); nothing here re-asserts them.

use serde_json::json;

use crate::harness::Emulator;
use crate::resource_tagging::{tags_body, tags_uri, untag_uri, TAG_WRITE_STATUS};

/// The status an operation with a members-less output and a defaulted `@http` code answers,
/// which is the one constant the neighbouring suite states it through too.
const NO_CONTENT: u16 = TAG_WRITE_STATUS;

/// The sentence the plane states for an ARN it cannot resolve, as
/// `crate::state::UNKNOWN_TAGGED_RESOURCE_MESSAGE` states it.
const UNKNOWN_RESOURCE: &str = "Resource was not found";

/// The sentence the plane states for a key carrying the reserved prefix, as
/// `crate::state::RESERVED_TAG_KEY_MESSAGE` states it.
const RESERVED_KEY: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

#[tokio::test]
async fn a_tagging_write_answers_no_content_with_no_body() {
    let dz = Emulator::new();
    let arn = dz.available_domain_arn("tagging-no-content").await;
    let pair = |k: &str, v: &str| (k.to_string(), v.to_string());

    // The rows differ along the operation, how many keys one call names, and whether those
    // keys are stored already — every one of them a success that reports nothing.
    let writes: Vec<(&str, &str, String, Option<serde_json::Value>)> = vec![
        (
            "one tag onto an untagged resource",
            "POST",
            tags_uri(&arn),
            Some(tags_body(&[pair("team", "data")])),
        ),
        (
            "two tags at once",
            "POST",
            tags_uri(&arn),
            Some(tags_body(&[pair("env", "prod"), pair("owner", "a")])),
        ),
        (
            "a key already stored, taking a new value",
            "POST",
            tags_uri(&arn),
            Some(tags_body(&[pair("team", "platform")])),
        ),
        (
            "no tags at all",
            "POST",
            tags_uri(&arn),
            Some(tags_body(&[])),
        ),
        (
            "removing one stored key",
            "DELETE",
            untag_uri(&arn, &["team"]),
            None,
        ),
        (
            "removing two keys at once",
            "DELETE",
            untag_uri(&arn, &["env", "owner"]),
            None,
        ),
        (
            "removing a key that is not stored",
            "DELETE",
            untag_uri(&arn, &["absent"]),
            None,
        ),
    ];

    for (case, method, uri, body) in writes {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            answer.status, NO_CONTENT,
            "case {case:?}: expected {NO_CONTENT}, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.raw.is_empty(),
            "case {case:?}: a no-content answer carries no body, got {:?}",
            String::from_utf8_lossy(&answer.raw)
        );
        assert_eq!(
            answer.h("content-length"),
            "0",
            "case {case:?}: it states the length it has, got {:?}",
            answer.h("content-length")
        );
    }

    // The operation of the same plane whose output DOES declare a member keeps its 200 and
    // its body, so the rule is about a members-less output and not about tagging.
    let listed = dz.call("GET", &tags_uri(&arn), None).await;
    assert_eq!(
        listed.status, 200,
        "case {:?}: expected 200, got {} {:?}",
        "reading the tag set", listed.status, listed.body
    );
    assert!(
        !listed.raw.is_empty(),
        "case {:?}: an answer that reports members carries them",
        "reading the tag set"
    );
}

#[tokio::test]
async fn an_unresolvable_arn_is_refused_with_one_fixed_sentence() {
    let dz = Emulator::new();
    let present = dz.available_domain_arn("tagging-sentences").await;

    // The rows differ along the ARN the call addresses — every one of them well formed for
    // this service, and none of them naming a stored resource.
    let candidates = vec![
        (
            "a well-formed ARN naming no stored domain",
            "arn:aws:datazone:us-west-2:000000000000:domain/dzd_absent".to_string(),
        ),
        (
            "a stored domain's ARN in another region",
            present.replace("us-west-2", "eu-west-1"),
        ),
        (
            "a stored domain's ARN in another account",
            present.replace("000000000000", "123456789012"),
        ),
        (
            "an ARN naming another resource kind",
            "arn:aws:datazone:us-west-2:000000000000:project/prj_absent".to_string(),
        ),
        (
            "an ARN in another partition",
            "arn:aws-cn:datazone:cn-north-1:000000000000:domain/dzd_absent".to_string(),
        ),
    ];

    for (case, candidate) in candidates {
        let calls: Vec<(&str, &str, String, Option<serde_json::Value>)> = vec![
            (
                "TagResource",
                "POST",
                tags_uri(&candidate),
                Some(json!({ "tags": { "team": "data" } })),
            ),
            (
                "UntagResource",
                "DELETE",
                untag_uri(&candidate, &["team"]),
                None,
            ),
            ("ListTagsForResource", "GET", tags_uri(&candidate), None),
        ];
        for (operation, method, uri, body) in calls {
            let answer = dz.call(method, &uri, body).await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (404, "NotFoundException"),
                "case {case:?}/{operation}: unexpected refusal {:?}",
                answer.body
            );
            assert_eq!(
                answer.s("message"),
                UNKNOWN_RESOURCE,
                "case {case:?}/{operation}: expected {UNKNOWN_RESOURCE:?}, got {:?}",
                answer.s("message")
            );
            assert!(
                !answer.s("message").contains(&candidate),
                "case {case:?}/{operation}: the ARN must not be echoed, got {:?}",
                answer.s("message")
            );
        }
    }
}

#[tokio::test]
async fn a_reserved_tag_key_is_refused_with_one_fixed_sentence() {
    let dz = Emulator::new();
    let arn = dz.available_domain_arn("tagging-reserved-sentence").await;

    // The rows differ along the letter case of the reserved prefix, what follows it, and
    // whether the request also carries an admissible key.
    let cases: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "lower case",
            vec![("aws:createdBy".to_string(), "someone".to_string())],
        ),
        (
            "upper case",
            vec![("AWS:cloudformation".to_string(), "stack".to_string())],
        ),
        (
            "mixed case",
            vec![("Aws:Region".to_string(), "us-west-2".to_string())],
        ),
        (
            "the prefix alone",
            vec![("aws:".to_string(), "x".to_string())],
        ),
        (
            "beside an admissible key",
            vec![
                ("would-be-stored".to_string(), "no".to_string()),
                ("aws:owner".to_string(), "someone".to_string()),
            ],
        ),
    ];

    for (case, pairs) in cases {
        let answer = dz
            .call("POST", &tags_uri(&arn), Some(tags_body(&pairs)))
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "BadRequestException"),
            "case {case:?}: unexpected refusal {:?}",
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            RESERVED_KEY,
            "case {case:?}: expected {RESERVED_KEY:?}, got {:?}",
            answer.s("message")
        );
    }
}
