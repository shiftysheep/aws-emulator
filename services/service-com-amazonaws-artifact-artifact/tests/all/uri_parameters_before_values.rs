// SPDX-License-Identifier: CC0-1.0

//! What this service judges about the values a request carries in its URI, and in which
//! ORDER, over HTTP.
//!
//! Three rules, each asserted over the class it generalises over rather than over one
//! request:
//!
//! 1. **A parameter the route REQUIRES, that the request carries no value for, is reported
//!    as the missing parameter it is** — HTTP 400 in the front door's own request shape
//!    (`BadRequestException`), stating `Missing required request parameters: [<members>]`,
//!    before any value is judged. "Carries no value" is one case, not two: a parameter
//!    absent from the query string and one present with an EMPTY value are the same thing
//!    to a REST front end, which resolves presence before it hands anything on. An
//!    OPTIONAL parameter spelled empty IS a value, and is judged as one — the second test
//!    here is that boundary.
//! 2. **The resource a request names is authorized before anything it carries is judged**,
//!    and a versioned resource is named by its identifier AND the version asked for: a
//!    value outside the versions `VersionAttribute`'s `@range` admits is not a version a
//!    report resource can have, so it names nothing to authorize and is refused 401
//!    `Unauthorized` — ahead of the missing-parameter report above and ahead of every
//!    member constraint. A version the model DOES admit names a resource, and whether this
//!    account's catalog published it is the service's own question (200, or the modelled
//!    404), which is the boundary of that rule.
//! 3. **A `@pattern` a refusal reports is the expression a VALUE must satisfy**, quoted
//!    without the `^`…`$` pair the model writes around it: that pair is how Smithy spells
//!    a whole-value match, so a client that lifts the expression out of the message and
//!    re-validates locally gets the one the service advertises. The rule is about every
//!    `@pattern` of this service, so the rows below span the members carrying one and both
//!    bindings they travel in.
//!
//! Every case goes through the router, so each exercises the path a client takes: routing,
//! the front door, deserialization, validation and the handler.

use bytes::Bytes;
use serde_json::json;

use super::harness::{
    call, emulator, get, get_report, get_report_metadata, get_term_for_report,
    list_report_versions, Answer, CATALOG,
};

/// The front door's request shape, which is what a refusal of the REQUEST (rather than of
/// a value in it) travels in.
const BAD_REQUEST: &str = "BadRequestException";

/// The front door's authorization refusal, and its one constant sentence.
const UNAUTHORIZED: (u16, &str, &str) = (401, "UnauthorizedException", "Unauthorized");

/// A well-formed `InquiryId` (`^compliance-inquiry-[a-zA-Z0-9]{16}$`): a target the front
/// door can parse, so a row using it is judged on what else the request carried. It names
/// no stored inquiry, which no row here depends on.
const WELL_FORMED_INQUIRY: &str = "compliance-inquiry-0123456789abcdef";

/// The clause a validation refusal of this service states for a `@pattern`, over the
/// expression it quotes.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The `message` the answer's body carries, or the empty string when it carries none.
fn message(answer: &Answer) -> &str {
    answer.body["message"].as_str().unwrap_or_default()
}

/// Every clause the answer's `fieldList` carries, which is where a modelled refusal of
/// this service repeats what its message states.
fn field_clauses(answer: &Answer) -> Vec<String> {
    answer.body["fieldList"]
        .as_array()
        .map_or_else(Vec::new, |fields| {
            fields
                .iter()
                .filter_map(|field| field["message"].as_str().map(str::to_string))
                .collect()
        })
}

/// One request that carries no value for a parameter its route requires.
struct Missing {
    case: &'static str,
    method: &'static str,
    uri: String,
    /// The members the refusal must name, in the order it lists them.
    members: &'static [&'static str],
}

#[tokio::test]
async fn a_required_parameter_the_request_carries_no_value_for_is_reported_as_missing() {
    let router = emulator();
    let published = CATALOG[0].id;

    // Every `@required` `@httpQuery` member of this service's model
    // (`smithy_query(query="operation", operation="…")` per operation): `reportId` on the
    // four report operations, `termToken` on `GetReport`, `complianceInquiryId` on the two
    // inquiry reads that bind it to the query string, and `tagKeys` on `UntagResource`.
    // The rows differ along what the rule generalises over: which member, which operation,
    // which method, how many members are missing at once, whether the parameter is ABSENT
    // or present and EMPTY, and what else the request carries beside it.
    let rows = vec![
        Missing {
            case: "GetReport without termToken",
            method: "GET",
            uri: format!("/v1/report/get?reportId={published}"),
            members: &["termToken"],
        },
        Missing {
            case: "GetReport with an empty termToken",
            method: "GET",
            uri: format!("/v1/report/get?reportId={published}&termToken="),
            members: &["termToken"],
        },
        Missing {
            case: "GetReport with an empty termToken and a version it publishes",
            method: "GET",
            uri: format!(
                "/v1/report/get?reportId={published}&reportVersion={}&termToken=",
                CATALOG[0].latest()
            ),
            members: &["termToken"],
        },
        Missing {
            case: "GetReport carrying neither of the two it requires",
            method: "GET",
            uri: "/v1/report/get".to_string(),
            members: &["reportId", "termToken"],
        },
        Missing {
            case: "GetReportMetadata without reportId",
            method: "GET",
            uri: "/v1/report/getMetadata".to_string(),
            members: &["reportId"],
        },
        Missing {
            case: "GetTermForReport without reportId",
            method: "GET",
            uri: "/v1/report/getTermForReport".to_string(),
            members: &["reportId"],
        },
        Missing {
            case: "ListReportVersions without reportId",
            method: "GET",
            uri: "/v1/report/listVersions?maxResults=10".to_string(),
            members: &["reportId"],
        },
        Missing {
            case: "GetComplianceInquiryMetadata without complianceInquiryId",
            method: "GET",
            uri: "/v1/compliance-inquiry/getMetadata".to_string(),
            members: &["complianceInquiryId"],
        },
        Missing {
            case: "ListComplianceInquiryQueries without complianceInquiryId",
            method: "GET",
            uri: "/v1/compliance-inquiry/listQueries".to_string(),
            members: &["complianceInquiryId"],
        },
        Missing {
            case: "UntagResource without tagKeys",
            method: "DELETE",
            uri: "/tags/tagged-thing".to_string(),
            members: &["tagKeys"],
        },
        Missing {
            case: "UntagResource with an empty tagKeys",
            method: "DELETE",
            uri: "/tags/tagged-thing?tagKeys=".to_string(),
            members: &["tagKeys"],
        },
    ];

    for row in rows {
        let case = row.case;
        let answer = call(&router, row.method, &row.uri, Bytes::new()).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a parameter the route requires and the request carries no value \
             for must be refused with HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            BAD_REQUEST,
            "case {case:?}: the refusal is the front door's request shape, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.error_type, BAD_REQUEST,
            "case {case:?}: expected x-amzn-errortype {BAD_REQUEST}, got {:?}",
            answer.error_type
        );
        let expected = format!(
            "Missing required request parameters: [{}]",
            row.members.join(", ")
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected message {expected:?}, got {:?}",
            answer.body
        );
        // The generic half of the rule: a missing parameter is not a value that failed its
        // member's constraints, so it is not worded as this service's validation envelope.
        assert!(
            !message(&answer).contains("validation error"),
            "case {case:?}: a missing parameter must not be reported as a constraint \
             violation, got {:?}",
            message(&answer)
        );
    }
}

#[tokio::test]
async fn an_optional_parameter_spelled_empty_is_a_value_the_service_judges() {
    let router = emulator();
    let published = CATALOG[0].id;

    // The boundary of the rule above: only the parameters a route REQUIRES have their
    // presence resolved by the front door. `NextTokenAttribute` is `@length(1..2048)` and
    // its member is optional on all three paginated reads
    // (`smithy_query(query="shape", shape="NextTokenAttribute")`), so an empty one is a
    // value that reaches the member's own constraint — this service's modelled 400 — and
    // not a parameter the request is missing. The rows differ along the operation and what
    // else the request carries.
    let rows = [
        (
            "ListReports with an empty nextToken",
            "/v1/report/list?nextToken=".to_string(),
        ),
        (
            "ListReportVersions with an empty nextToken",
            format!("/v1/report/listVersions?reportId={published}&nextToken="),
        ),
        (
            "ListComplianceInquiryQueries with an empty nextToken",
            format!(
                "/v1/compliance-inquiry/listQueries?complianceInquiryId={WELL_FORMED_INQUIRY}\
                 &nextToken="
            ),
        ),
        (
            "ListReports with an empty nextToken beside a page size",
            "/v1/report/list?maxResults=10&nextToken=".to_string(),
        ),
    ];

    for (case, uri) in rows {
        let answer = get(&router, &uri).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: an optional value outside its constraint must be refused with \
             HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: a VALUE is this service's own to refuse, got {:?}",
            answer.body
        );
        let expected = "1 validation error detected: Value at 'nextToken' failed to satisfy \
                        constraint: Member must have length greater than or equal to 1";
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected message {expected:?}, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_version_no_report_resource_can_have_is_refused_before_every_value() {
    let router = emulator();
    let expected = CATALOG[0];
    let published = expected.id;

    // `VersionAttribute` is `@range(min: 1)`
    // (`smithy_query(query="shape", shape="VersionAttribute")`), so the values below are
    // outside the versions a report resource can have: the published floor crossed by one,
    // a negative version, and one far outside the bound.
    let outside = ["0", "-1", "-9007199254740991"];
    // Every operation whose input names a report version, at its modelled URI. The rows
    // also differ along what else the request carries, because the rule is that the NAME
    // is judged first: the last two carry a `termToken` this service would refuse itself
    // (outside its `@pattern`) or no value for it at all (a parameter the route requires),
    // and the version still decides.
    for version in outside {
        let rows = [
            (
                "GetReportMetadata",
                get_report_metadata(
                    &router,
                    &format!("?reportId={published}&reportVersion={version}"),
                )
                .await,
            ),
            (
                "GetTermForReport",
                get_term_for_report(
                    &router,
                    &format!("?reportId={published}&reportVersion={version}"),
                )
                .await,
            ),
            (
                "GetReport",
                get_report(
                    &router,
                    &format!("?reportId={published}&reportVersion={version}&termToken=issued"),
                )
                .await,
            ),
            (
                "GetReport with a termToken outside its pattern",
                get_report(
                    &router,
                    &format!(
                        "?reportId={published}&reportVersion={version}&termToken=token.with.dots"
                    ),
                )
                .await,
            ),
            (
                "GetReport with no value for termToken",
                get_report(
                    &router,
                    &format!("?reportId={published}&reportVersion={version}"),
                )
                .await,
            ),
        ];
        for (operation, answer) in rows {
            let case = format!("{operation} at reportVersion={version}");
            let (status, code, text) = UNAUTHORIZED;
            assert_eq!(
                answer.status, status,
                "case {case:?}: expected HTTP {status}, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                code,
                "case {case:?}: expected __type {code}, got {:?}",
                answer.body
            );
            assert_eq!(
                message(&answer),
                text,
                "case {case:?}: expected message {text:?}, got {:?}",
                answer.body
            );
        }
    }

    // The boundary: a version the model ADMITS names a resource, so the front door passes
    // it on and the service answers from its own state — the published versions of this
    // row are served, and a version it never published is the modelled not-found. The
    // published floor (1) is among them, since every row publishes version 1 upward.
    for version in expected.versions {
        let answer =
            get_report_metadata(&router, &format!("?reportId={published}&reportVersion={version}"))
                .await;
        assert_eq!(
            answer.status, 200,
            "case reportVersion={version}: a published version must be served, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["reportDetails"]["version"].as_i64(),
            Some(*version),
            "case reportVersion={version}: the served version must be the one asked for, got {:?}",
            answer.body
        );
    }
    let unpublished = expected.latest() + 1;
    let answer = get_report_metadata(
        &router,
        &format!("?reportId={published}&reportVersion={unpublished}"),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (404, "ResourceNotFoundException"),
        "case reportVersion={unpublished}: a version the model admits and the report never \
         published is the service's own not-found, got {} with {:?}",
        answer.status,
        answer.body
    );
    let listed = list_report_versions(&router, &format!("?reportId={published}")).await;
    assert_eq!(
        listed.status, 200,
        "the versions of a published report must be listed, got {} with {:?}",
        listed.status, listed.body
    );
}

/// One request whose URI carries a value outside the `@pattern` of the member it is bound
/// to.
struct Refused {
    case: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Option<serde_json::Value>,
    member: &'static str,
    /// The member's `@pattern` as the MODEL declares it, anchors included.
    declared: &'static str,
}

#[tokio::test]
async fn a_refused_pattern_is_quoted_as_the_expression_a_value_must_satisfy() {
    let router = emulator();

    // Every member of this service whose `@pattern` a URI-bound value is judged against,
    // from the model (`smithy_query(query="shape", shape="ShortStringAttribute")` and
    // `…shape="LongStringAttribute"`): `GetReport$termToken` targets
    // `ShortStringAttribute` (`^[a-zA-Z0-9_\-\s]*$`) in the query string, and the tagging
    // surface's `resourceArn` targets `LongStringAttribute` (`^[^<>]*$`) in the path. The
    // rows differ along the member, the operation, the method, the binding the value
    // travels in and the character that puts it outside the expression.
    let rows = [
        Refused {
            case: "a term token carrying dots",
            method: "GET",
            uri: "/v1/report/get?reportId=report-0123456789abcdef&termToken=token.with.dots",
            body: None,
            member: "termToken",
            declared: r"^[a-zA-Z0-9_\-\s]*$",
        },
        Refused {
            case: "a term token carrying angle brackets",
            method: "GET",
            uri: "/v1/report/get?reportId=report-0123456789abcdef&termToken=%3Ctoken%3E",
            body: None,
            member: "termToken",
            declared: r"^[a-zA-Z0-9_\-\s]*$",
        },
        Refused {
            case: "a term token carrying a plus",
            method: "GET",
            uri: "/v1/report/get?reportId=report-0123456789abcdef&termToken=a%2Bb",
            body: None,
            member: "termToken",
            declared: r"^[a-zA-Z0-9_\-\s]*$",
        },
        Refused {
            case: "a path-bound resource arn carrying angle brackets",
            method: "GET",
            uri: "/tags/tagged%3Cthing%3E",
            body: None,
            member: "resourceArn",
            declared: "^[^<>]*$",
        },
        Refused {
            case: "the same arn on a removal",
            method: "DELETE",
            uri: "/tags/tagged%3Cthing%3E?tagKeys=owner",
            body: None,
            member: "resourceArn",
            declared: "^[^<>]*$",
        },
        Refused {
            case: "the same arn on a write that also carries a body",
            method: "POST",
            uri: "/tags/tagged%3Cthing%3E",
            body: Some(json!({ "tags": { "owner": "compliance" } })),
            member: "resourceArn",
            declared: "^[^<>]*$",
        },
    ];

    for row in rows {
        let case = row.case;
        let payload = row
            .body
            .as_ref()
            .map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let answer = call(&router, row.method, row.uri, payload).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a value outside its pattern must be refused with HTTP 400, got \
             {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: a URI-bound value is this service's own to refuse, got {:?}",
            answer.body
        );
        // The expression the model wraps in `^`…`$`, and the one a refusal quotes.
        let stated = row
            .declared
            .strip_prefix('^')
            .and_then(|body| body.strip_suffix('$'))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the declared pattern {:?} is anchored", row.declared)
            });
        let requirement = pattern_requirement(stated);
        assert!(
            message(&answer).contains(&requirement),
            "case {case:?}: the clause for {} must state {requirement:?}, got {:?}",
            row.member,
            message(&answer)
        );
        assert!(
            !message(&answer).contains(row.declared),
            "case {case:?}: the clause must not quote the model's anchored spelling {:?}, got \
             {:?}",
            row.declared,
            message(&answer)
        );
        // The `fieldList` entry repeats the clause the message states, so the two halves of
        // one refusal cannot advertise two expressions.
        assert!(
            field_clauses(&answer)
                .iter()
                .any(|clause| clause.contains(&requirement)),
            "case {case:?}: the fieldList entry for {} must state {requirement:?}, got {:?}",
            row.member,
            answer.body
        );
    }
}
