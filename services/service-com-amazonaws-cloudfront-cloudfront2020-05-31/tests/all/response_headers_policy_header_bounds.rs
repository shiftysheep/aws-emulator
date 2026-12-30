// SPDX-License-Identifier: CC0-1.0

//! The published BOUNDS on the headers a response headers policy states, end to end over HTTP.
//!
//! RULE under test: a configuration member CloudFront publishes a bound for is judged BEFORE
//! anything is minted or written, on every payload that states that configuration — the create and
//! the update alike — and a configuration past the bound is refused with the error the model binds
//! for that condition, carrying AWS's sentence for it. Three bounds of
//! `ResponseHeadersPolicyConfig` are published with no `@length` in the model
//! (`smithy_query(query="shape",shape="ResponseHeadersPolicyCustomHeader,\
//! ResponseHeadersPolicyRemoveHeadersConfig")` declares neither `@length` nor `@pattern`), so
//! nothing refuses them before a handler runs:
//!
//! * the LENGTH of one response header's name (`state::MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY`)
//!   and of its value (`state::MAX_CUSTOM_HEADER_VALUE_IN_RESPONSE_HEADERS_POLICY`) — over either,
//!   the refusal is `InvalidArgument` (400) naming the parameter the list arrived in and the header
//!   the request spelled;
//! * the COUNT of headers one policy takes OFF a response
//!   (`state::MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY`) — over it, the refusal is
//!   `TooManyRemoveHeadersInResponseHeadersPolicy` (400).
//!
//! The rows differ along what the rule generalises over: WHICH bound is passed (a name's length, a
//! value's length, the removal list's count), by HOW MUCH (inside it, exactly on it, one past it
//! and far past it), WHERE in the list the offending header sits (first and behind a header that is
//! inside both bounds), and in WHICH characters it is written (ASCII and multi-byte, since a
//! published maximum on a name counts characters). Every refusal is shown to have minted nothing —
//! the name it carried is still free — and every accepted row is read back through
//! `GetResponseHeadersPolicy`, so the boundary rows prove the bound rather than a blanket refusal.
//! The same configurations are then driven through `UpdateResponseHeadersPolicy`, which must refuse
//! what the create refuses and leave the stored policy and its version token where they were.
//!
//! The harnesses (the router, the request helpers, the configuration writer) are the lifecycle
//! suites', reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY,
    MAX_CUSTOM_HEADER_VALUE_IN_RESPONSE_HEADERS_POLICY,
    MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer};
use crate::response_headers_policy_lifecycle::{create_policy, get_policy, Policy};
use crate::response_headers_policy_update::update_policy;

/// The fixed half of the sentence a header past one of the published LENGTHS is refused with,
/// written out here rather than read off the crate under test: the WORDING is what these rows are
/// held to. The variable half is the header the request spelled.
const TOO_BIG_PREFIX: &str = "The parameter CustomHeaders contains ";
/// The other fixed half of that sentence.
const TOO_BIG_SUFFIX: &str = " that is too big.";

/// The sentence a policy taking more headers off a response than the published quota is refused
/// with, written out for the same reason.
const TOO_MANY_REMOVE_HEADERS: &str =
    "Your request contains more remove headers in the Response Headers Policy than are allowed.";

/// What a configuration is answered with.
#[derive(Debug, Clone)]
enum Expect {
    /// 201, and the configuration is stored as submitted.
    Accepted,
    /// 400 under this error code, carrying this sentence.
    Refused(&'static str, String),
}

/// One row: a configuration and the answer it earns.
#[derive(Debug, Clone)]
struct Case {
    case: &'static str,
    /// `CustomHeadersConfig.Items` as `(Header, Value, Override)`, or `None` for no wrapper.
    custom_headers: Option<Vec<(String, String, bool)>>,
    /// `RemoveHeadersConfig.Items`, or `None` for no wrapper.
    remove_headers: Option<Vec<String>>,
    expect: Expect,
}

/// One custom header of `name_length` characters named in `character`, carrying a value of
/// `value_length` of them.
fn header(character: char, name_length: usize, value_length: usize) -> (String, String, bool) {
    (
        format!("X-{}", character.to_string().repeat(name_length.saturating_sub(2))),
        character.to_string().repeat(value_length),
        false,
    )
}

/// `count` distinct header names for the removal list.
fn removals(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("x-drop-{index}")).collect()
}

/// The refusal a header past one of the published lengths earns, named by the header the request
/// spelled — the one variable part of the sentence.
fn too_big(header_name: &str) -> Expect {
    Expect::Refused(
        "InvalidArgument",
        format!("{TOO_BIG_PREFIX}{header_name}{TOO_BIG_SUFFIX}"),
    )
}

/// The table: every row of the three bounds, either side of each of them.
fn cases() -> Vec<Case> {
    let name_bound = MAX_CUSTOM_HEADER_NAME_IN_RESPONSE_HEADERS_POLICY;
    let value_bound = MAX_CUSTOM_HEADER_VALUE_IN_RESPONSE_HEADERS_POLICY;
    let remove_quota = MAX_REMOVE_HEADERS_IN_RESPONSE_HEADERS_POLICY;

    // The header the length rows vary, built once per row below.
    let on_the_name_bound = header('n', name_bound, 8);
    let one_past_the_name_bound = header('n', name_bound + 1, 8);
    let far_past_the_name_bound = header('n', name_bound * 4, 8);
    let on_the_value_bound = header('v', 24, value_bound);
    let one_past_the_value_bound = header('v', 24, value_bound + 1);
    let far_past_the_value_bound = header('v', 24, value_bound * 3);
    // A published maximum on a name or a value counts CHARACTERS, so a name written in characters
    // that are several bytes wide reaches the same bound as an ASCII one.
    let multi_byte_on_the_bound = header('é', name_bound, 8);
    let multi_byte_past_the_bound = header('é', name_bound + 1, 8);
    let inside_both = header('k', 24, 24);

    vec![
        Case {
            case: "a header named one character inside the bound",
            custom_headers: Some(vec![header('n', name_bound - 1, 8)]),
            remove_headers: None,
            expect: Expect::Accepted,
        },
        Case {
            case: "a header named exactly on the bound",
            custom_headers: Some(vec![on_the_name_bound]),
            remove_headers: None,
            expect: Expect::Accepted,
        },
        Case {
            case: "a header named one character past the bound",
            custom_headers: Some(vec![one_past_the_name_bound.clone()]),
            remove_headers: None,
            expect: too_big(&one_past_the_name_bound.0),
        },
        Case {
            case: "a header named far past the bound",
            custom_headers: Some(vec![far_past_the_name_bound.clone()]),
            remove_headers: None,
            expect: too_big(&far_past_the_name_bound.0),
        },
        Case {
            case: "a header valued exactly on the bound",
            custom_headers: Some(vec![on_the_value_bound]),
            remove_headers: None,
            expect: Expect::Accepted,
        },
        Case {
            case: "a header valued one character past the bound",
            custom_headers: Some(vec![one_past_the_value_bound.clone()]),
            remove_headers: None,
            expect: too_big(&one_past_the_value_bound.0),
        },
        Case {
            case: "a header valued far past the bound",
            custom_headers: Some(vec![far_past_the_value_bound.clone()]),
            remove_headers: None,
            expect: too_big(&far_past_the_value_bound.0),
        },
        Case {
            case: "a multi-byte name exactly on the bound",
            custom_headers: Some(vec![multi_byte_on_the_bound]),
            remove_headers: None,
            expect: Expect::Accepted,
        },
        Case {
            case: "a multi-byte name one character past the bound",
            custom_headers: Some(vec![multi_byte_past_the_bound.clone()]),
            remove_headers: None,
            expect: too_big(&multi_byte_past_the_bound.0),
        },
        Case {
            case: "an oversize header behind one inside both bounds",
            custom_headers: Some(vec![inside_both, one_past_the_value_bound.clone()]),
            remove_headers: None,
            expect: too_big(&one_past_the_value_bound.0),
        },
        Case {
            case: "removals exactly on the published quota",
            custom_headers: None,
            remove_headers: Some(removals(remove_quota)),
            expect: Expect::Accepted,
        },
        Case {
            case: "one removal past the published quota",
            custom_headers: None,
            remove_headers: Some(removals(remove_quota + 1)),
            expect: Expect::Refused(
                "TooManyRemoveHeadersInResponseHeadersPolicy",
                TOO_MANY_REMOVE_HEADERS.to_string(),
            ),
        },
        Case {
            case: "removals far past the published quota",
            custom_headers: None,
            remove_headers: Some(removals(remove_quota * 3)),
            expect: Expect::Refused(
                "TooManyRemoveHeadersInResponseHeadersPolicy",
                TOO_MANY_REMOVE_HEADERS.to_string(),
            ),
        },
    ]
}

/// The configuration `row` submits, under `name`.
fn document(row: &Case, name: String) -> Policy {
    Policy {
        case: "the response headers policy bound suite",
        name,
        comment: Some("a policy under the published header bounds".to_string()),
        custom_headers: row.custom_headers.clone(),
        remove_headers: row.remove_headers.clone(),
        ..Policy::default()
    }
}

/// The `(Header, Value)` pairs a read reports under `CustomHeadersConfig`, in page order.
fn stored_custom_headers(read: &Answer) -> Vec<(String, String)> {
    read.root()
        .at("ResponseHeadersPolicyConfig/CustomHeadersConfig/Items")
        .map(|items| {
            items
                .children_named("ResponseHeadersPolicyCustomHeader")
                .iter()
                .map(|entry| {
                    (
                        entry.text_at("Header").unwrap_or_default().to_string(),
                        entry.text_at("Value").unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The header names a read reports under `RemoveHeadersConfig`, in page order.
fn stored_removals(read: &Answer) -> Vec<String> {
    read.root()
        .at("ResponseHeadersPolicyConfig/RemoveHeadersConfig/Items")
        .map(|items| {
            items
                .children_named("ResponseHeadersPolicyRemoveHeader")
                .iter()
                .map(|entry| entry.text_at("Header").unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Assert one refusal: the status, the code and the sentence it carries, and that it carries no
/// policy at all.
fn assert_refusal(answer: &Answer, case: &str, code: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?}",
        answer.error_code()
    );
    let actual = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        actual, message,
        "case {case:?}: expected the sentence {message:?}, got {actual:?}"
    );
    assert!(
        answer.root().descendant("ResponseHeadersPolicy").is_none(),
        "case {case:?}: the refusal carries a policy: {}",
        answer.raw
    );
}

/// The ids `ListResponseHeadersPolicies` would report are not needed to say whether a refused
/// create stored anything: the NAME it carried is the account-wide key, so a create that follows
/// under that very name says it — 201 for a name still free, 409 for one a policy took.
async fn name_is_free(router: &MultiServiceRouter, name: &str, case: &str) {
    let probe = Policy {
        case: "the freed name probe",
        name: name.to_string(),
        comment: Some("the create that follows a refusal under the same name".to_string()),
        custom_headers: Some(vec![("x-added".to_string(), "value".to_string(), false)]),
        ..Policy::default()
    };
    let answer = create_policy(router, &probe.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected the refused create to have minted nothing, so the name is still \
         free, got {} with {}",
        answer.status, answer.raw
    );
}

/// RULE: a response headers policy configuration past one of CloudFront's published header bounds
/// is refused before anything is minted, with the error the model binds for that bound, and one
/// inside every bound is stored as submitted.
#[tokio::test]
async fn a_configuration_past_a_published_header_bound_is_refused_and_mints_nothing() {
    let router = emulator();

    for (index, row) in cases().into_iter().enumerate() {
        let name = format!("header-bound-{index}");
        let submitted = document(&row, name.clone());
        let answer = create_policy(&router, &submitted.xml()).await;

        match &row.expect {
            Expect::Accepted => {
                assert_eq!(
                    answer.status, 201,
                    "case {:?}: expected HTTP 201, got {} with {}",
                    row.case, answer.status, answer.raw
                );
                let id = answer
                    .root()
                    .find_text("Id")
                    .unwrap_or_else(|| panic!("case {:?}: the stored policy reports an id", row.case))
                    .to_string();
                // Read back through the resource read: what the boundary row stored is the
                // configuration it submitted, down to the header it carried.
                let read = get_policy(&router, &id).await;
                let expected_headers: Vec<(String, String)> = row
                    .custom_headers
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(header, value, _)| (header, value))
                    .collect();
                let reported = stored_custom_headers(&read);
                assert_eq!(
                    reported, expected_headers,
                    "case {:?}: expected the stored custom headers {expected_headers:?}, got \
                     {reported:?}",
                    row.case
                );
                let expected_removals = row.remove_headers.clone().unwrap_or_default();
                let reported = stored_removals(&read);
                assert_eq!(
                    reported, expected_removals,
                    "case {:?}: expected the stored removals {expected_removals:?}, got \
                     {reported:?}",
                    row.case
                );
            }
            Expect::Refused(code, message) => {
                assert_refusal(&answer, row.case, code, message);
                name_is_free(&router, &name, row.case).await;
            }
        }
    }
}

/// RULE, on the update path: the same bounds hold for every payload that states a configuration,
/// so an update cannot store what a create would have refused — and the stored policy keeps the
/// configuration and the version token it had.
#[tokio::test]
async fn an_update_past_a_published_header_bound_leaves_the_stored_policy_alone() {
    let router = emulator();

    // The one policy every row below tries to replace the configuration of.
    let stored = Policy {
        case: "the policy the bound rows try to replace",
        name: "header-bound-update".to_string(),
        comment: Some("the stored configuration".to_string()),
        custom_headers: Some(vec![("x-added".to_string(), "value".to_string(), true)]),
        remove_headers: Some(vec!["x-drop-0".to_string()]),
        ..Policy::default()
    };
    let created = create_policy(&router, &stored.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreateResponseHeadersPolicy, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .expect("the stored policy reports an id")
        .to_string();
    let etag = created.header("etag").to_string();

    for row in cases() {
        let Expect::Refused(code, message) = &row.expect else {
            continue;
        };
        let attempted = document(&row, stored.name.clone());
        let answer = update_policy(&router, &id, &attempted.xml(), Some(&etag)).await;
        assert_refusal(&answer, row.case, code, message);

        // Nothing moved: the stored configuration and the version token it stands at are the ones
        // the create handed out.
        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected the stored policy to survive, got {} with {}",
            row.case, read.status, read.raw
        );
        let reported = stored_custom_headers(&read);
        let expected = vec![("x-added".to_string(), "value".to_string())];
        assert_eq!(
            reported, expected,
            "case {:?}: expected the stored custom headers {expected:?}, got {reported:?}",
            row.case
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {:?}: expected the stored version token {etag:?}, got {:?}",
            row.case,
            read.header("etag")
        );
    }
}
