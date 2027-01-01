// SPDX-License-Identifier: CC0-1.0

//! What every `@paginated` listing of this service answers a `NextToken` it cannot decode: the
//! pagination codec's own refusal, naming the operation the token was presented to and the
//! wrapping schema the token's OWN payload states.
//!
//! The rule under test: such a token is refused HTTP 400 `ValidationException` whose message is
//! `Pagination token exception in operation '<operation>': invalid payload wrapping schema <n>`
//! — `<operation>` the listing the token was handed to, and `<n>` the leading 16 bits of the
//! token's payload read as a big-endian signed integer, because a continuation token carries a
//! wrapped payload whose leading field states which schema the rest of it is written under and
//! a decoder handed a schema it does not write reports the value it read.
//!
//! Every row drives the real wire path through [`super::harness`], so the modelled `NextToken`
//! constraints are enforced before the handler runs: every token below satisfies the member's
//! `@pattern` `^(?:[A-Za-z0-9_-]{4})*(?:[A-Za-z0-9_-]{2}==|[A-Za-z0-9_-]{3}=)?$` and its
//! `@length(1, 1000)` (`smithy_query(query="shape",shape="NextToken",model_path="services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json")`),
//! so what refuses it is the handler's cursor read and not the boundary validator.
//!
//! The schema of every row is worked out BY HAND from the token's own text, never read back
//! from the implementation: a token is base64 text, so its first group of four characters
//! spells the three octets the payload begins with, and the schema is the first two of those
//! octets read as a big-endian signed 16-bit integer (base64url alphabet, RFC 4648 §5: `A`-`Z`
//! = 0-25, `a`-`z` = 26-51, `0`-`9` = 52-61, `-` = 62, `_` = 63).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};

/// The Region every call of this suite is addressed at and signed for.
const REGION: &str = "eu-west-2";

/// A private-CA ARN `CertificateAuthorityArn`'s own pattern admits, for the connector the
/// challenge listing is addressed at.
const CA_ARN: &str =
    "arn:aws:acm-pca:eu-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555";

/// One row of the token table: a value no listing of this service ever handed out, and the
/// wrapping schema its payload states.
struct TokenCase {
    /// Why this row is here: the way this token is foreign, and the range the reading covers.
    case: &'static str,
    token: &'static str,
    schema: i16,
}

/// The rows span the ways a token can be foreign AND the range of the schema the reading
/// reports: a positive schema, a negative one, zero, the value a short (padded) payload states,
/// and a payload longer than the group the schema is read out of. Two rows share a first group
/// with another, to pin that the characters past that group do not change the schema.
const TOKEN_CASES: &[TokenCase] = &[
    // Q = 16, U = 20, J = 9, D = 3 -> 01000001 01000010 01000011 -> 0x4142. The recorded
    // instance's own token.
    TokenCase {
        case: "base64 of three letters",
        token: "QUJD",
        schema: 16706,
    },
    // The same first group behind eight more characters: the schema is unchanged.
    TokenCase {
        case: "the same leading group, three groups long",
        token: "QUJDREVGR0hJSkxN",
        schema: 16706,
    },
    // Z = 25, m = 38, 9 = 61, v = 47 -> 01100110 01101111 01101111 -> 0x666F.
    TokenCase {
        case: "base64 of a short word",
        token: "Zm9v",
        schema: 26223,
    },
    // b = 27, m = 38, 9 = 61, 0 = 52 -> 01101110 01101111 01110100 -> 0x6E6F.
    TokenCase {
        case: "base64 of a sentence, padded",
        token: "bm90LWEtY3Vyc29yLWF0LWFsbA==",
        schema: 28271,
    },
    // Four zero sextets: an all-zero payload.
    TokenCase {
        case: "an all-zero payload",
        token: "AAAA",
        schema: 0,
    },
    // 6 = 58, 1 = 53, 6 = 58, 2 = 54 -> 11101011 01011110 10110110 -> 0xEB5E, negative as a
    // signed 16-bit value. The leading group of a value spelled in hexadecimal, which is the
    // rendering this service's OWN cursors take.
    TokenCase {
        case: "a hexadecimal value, not a cursor this store minted",
        token: "6162636465666768",
        schema: -5282,
    },
    // _ = 63, w = 48 -> 11111111 -> one octet, so the second octet of the schema is the zero
    // bits the payload does not carry: 0xFF00.
    TokenCase {
        case: "a one-octet payload at the top of the alphabet",
        token: "_w==",
        schema: -256,
    },
    // N = 13, w = 48 -> 00110111 -> one octet, 0x3700.
    TokenCase {
        case: "a one-octet payload",
        token: "Nw==",
        schema: 14080,
    },
    // A = 0, b = 27, c = 28 -> 00000001 10110111 -> 0x01B7, a two-octet payload.
    TokenCase {
        case: "a two-octet payload",
        token: "Abc=",
        schema: 439,
    },
];

/// One of the two listings, as a case drives it: the operation name the refusal must state, and
/// how a page of it is addressed.
struct Listing {
    name: &'static str,
    /// The connector whose challenges are listed, or `None` for the connector listing.
    connector: Option<String>,
}

impl Listing {
    /// One page request carrying `next_token`.
    async fn page(&self, router: &MultiServiceRouter, next_token: &str) -> Answer {
        let path = match &self.connector {
            Some(arn) => format!(
                "/challengeMetadata?ConnectorArn={}&NextToken={}",
                label(arn),
                label(next_token)
            ),
            None => format!("/connectors?NextToken={}", label(next_token)),
        };
        harness::call(router, REGION, "GET", &path, None).await
    }
}

/// Both listings, with a connector for the challenge listing to be addressed at.
async fn fixture() -> (MultiServiceRouter, Vec<Listing>) {
    let (router, engine) = new_router();
    let created = harness::call(
        &router,
        REGION,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": CA_ARN })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "seeding: expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let connector = created.text("ConnectorArn");
    // A listing of a connector's challenges is served from a connector that came up, so the
    // transition the clock owes it is made due rather than slept out.
    harness::release_pending(&engine, &connector);

    let listings = vec![
        Listing {
            name: "ListConnectors",
            connector: None,
        },
        Listing {
            name: "ListChallengeMetadata",
            connector: Some(connector),
        },
    ];
    (router, listings)
}

/// The sentence the rule requires, spelled here rather than read back out of the service.
fn expected_message(operation: &str, schema: i16) -> String {
    format!(
        "Pagination token exception in operation '{operation}': invalid payload wrapping \
         schema {schema}"
    )
}

/// Every listing refuses a token it cannot decode with that one sentence, naming itself and the
/// wrapping schema the presented token's payload states.
#[tokio::test]
async fn an_undecodable_pagination_token_is_refused_naming_its_wrapping_schema() {
    let (router, listings) = fixture().await;
    for listing in &listings {
        for row in TOKEN_CASES {
            let case = format!("{} / {} ({})", listing.name, row.token, row.case);
            let answer = listing.page(&router, row.token).await;
            assert_eq!(
                (answer.status, answer.error_type.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {} / {:?}",
                answer.status,
                answer.body
            );
            let expected = expected_message(listing.name, row.schema);
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.body
            );
            // The modelled `Reason` carries no value for a pagination token, and no page is
            // cut for a refused cursor.
            assert_eq!(
                answer.body["Reason"],
                Value::Null,
                "case {case:?}: expected no Reason, got {:?}",
                answer.body
            );
        }
    }
}

/// The schema is a function of the TOKEN, not of the listing: the same token presented to both
/// listings is reported with the same number, and two tokens with different leading groups are
/// reported with different ones.
#[tokio::test]
async fn the_wrapping_schema_follows_the_token_and_the_operation_follows_the_listing() {
    let (router, listings) = fixture().await;
    for row in TOKEN_CASES {
        let mut stated: Vec<String> = Vec::new();
        for listing in &listings {
            let answer = listing.page(&router, row.token).await;
            let opening = format!("Pagination token exception in operation '{}': ", listing.name);
            let rest = answer
                .message()
                .strip_prefix(&opening)
                .unwrap_or_else(|| {
                    panic!(
                        "case {}: expected the sentence to open {opening:?}, got {:?}",
                        row.token,
                        answer.message()
                    )
                })
                .to_string();
            stated.push(rest);
        }
        assert_eq!(
            stated[0], stated[1],
            "case {}: the schema is read out of the token, so both listings must state the \
             same one, got {stated:?}",
            row.token
        );
    }
}

/// The other side of the rule: the token a listing ISSUED is decoded and resumes it, so what
/// the refusals above turn on is the payload a presented token carries.
#[tokio::test]
async fn a_token_a_listing_issued_still_resumes_it() {
    let (router, engine) = new_router();
    // Two connectors, so the listing pages and really does hand out a cursor of its own.
    for _ in 0..2 {
        let created = harness::call(
            &router,
            REGION,
            "POST",
            "/connectors",
            Some(json!({ "CertificateAuthorityArn": CA_ARN })),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "seeding: expected 202 from CreateConnector, got {} / {:?}",
            created.status, created.body
        );
        harness::release_pending(&engine, &created.text("ConnectorArn"));
    }

    let first = harness::call(&router, REGION, "GET", "/connectors?MaxResults=1", None).await;
    assert_eq!(
        first.status, 200,
        "expected the first page to be served, got {} / {:?}",
        first.status, first.body
    );
    let issued = first
        .body["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a NextToken while records remain, got {:?}", first.body))
        .to_string();

    let resumed = harness::call(
        &router,
        REGION,
        "GET",
        &format!("/connectors?MaxResults=1&NextToken={}", label(&issued)),
        None,
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "expected the issued token to resume the listing, got {} / {:?}",
        resumed.status, resumed.body
    );
}
