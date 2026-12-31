// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the parts of a boundary-refusal message this API PUBLISHES rather
//! than derives from its model: the value half of a clause about a member past its length
//! ceiling, the requirement set stated at a collection member nested inside a structure, and
//! the order the clauses of one report are stated in.
//!
//! Three rules, each asserted over a table that varies what it generalises over:
//!
//! * a clause reporting that a value is past the ceiling of the DOMAIN NAME shape states the
//!   member and the bound ALONE, wherever the request carried that member — a URI label, a
//!   body member, a member of a structure the body nests, an element of a list of them. Every
//!   other clause of this API keeps the value half: the same shape below its floor or outside
//!   its expression, and another shape past its OWN ceiling, are quoted back. What a member
//!   publishes is a property of the shape it targets, not of the value's size or of the
//!   constraint class on its own, which is why both halves are asserted here together;
//! * a constraint one of a collection's elements broke is stated at the COLLECTION member,
//!   over the element shape's whole PUBLISHED requirement set and quoting the collection the
//!   request carried — including for a collection the model nests inside a structure, whose
//!   own schema the operation's input shape names only under that structure's member. The
//!   published set of a package listing's filter value is the `Length Constraints` and the
//!   `Pattern` the API reference documents for it, which this model declares neither of
//!   (`smithy_query(query="shape",shape="DescribePackagesFilterValue,\
//!   DescribePackagesFilterValues")` reports the `@pattern` alone, over an empty-admitting
//!   run whose separator is unescaped), plus the not-null requirement that set ends with;
//! * the clauses of one report are stated in the order of the MEMBER each names, which is not
//!   the order the validating walk reaches them in (the input shape's member declaration
//!   order). The rows are two reports whose two orders disagree.
//!
//! The CHECK is untouched by all three: the boundary holds every value to the constraint the
//! model declares, which the control rows assert by sending values the published set would
//! reject and the model admits.

use serde_json::{json, Value};

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// A domain name ONE character past the ceiling the `DomainName` shape declares
/// (`@length(3, 28)`), and inside its expression, so the ceiling is the only constraint it
/// breaks.
const PAST_THE_CEILING: &str = "ceiling-probe-domain-29-chars";

/// A domain name below that shape's FLOOR, and inside its expression.
const BELOW_THE_FLOOR: &str = "zq";

/// A connection alias one character past the ceiling `ConnectionAlias` declares
/// (`@length(0, 20)`) — another shape, past its own ceiling.
const ALIAS_PAST_ITS_CEILING: &str = "twenty-one-characters";

/// The requirement clauses of the two `DomainName` bounds, as the framework words them.
const AT_MOST_28: &str = "Member must have length less than or equal to 28";
const AT_LEAST_3: &str = "Member must have length greater than or equal to 3";

/// The whole requirement set a clause states for an element of a list of `DomainName`: the
/// shape's two bounds and the expression this API publishes for it.
fn domain_name_set() -> String {
    format!(
        "Member must satisfy constraint: [{AT_MOST_28}, {AT_LEAST_3}, Member must satisfy \
         regular expression pattern: [a-z][a-z0-9\\-]+]"
    )
}

/// The expression this API publishes for one value of a PACKAGE listing's filter: the model's
/// character class with its separator escaped, over a NON-EMPTY run and with the whole-value
/// pair — neither this model's text nor a rendering of it
/// (`crate::state::DESCRIBE_PACKAGES_FILTER_VALUE_PUBLISHED` is the one home for it).
const FILTER_VALUE_EXPRESSION: &str = r"^[0-9a-zA-Z\*\.\\\/\?-]+$";

/// The whole requirement set a clause states for one value of a PACKAGE listing's filter:
/// the bounds and the expression the API publishes for that shape, and the not-null
/// requirement the set ends with.
fn filter_value_set() -> String {
    format!(
        "Member must satisfy constraint: [{AT_MOST_28}, {AT_LEAST_3}, Member must satisfy \
         regular expression pattern: {FILTER_VALUE_EXPRESSION}, Member must not be null]"
    )
}

/// One call, over a router carrying this service alone.
async fn call(method: &str, path: &str, body: Option<&Value>) -> Answer {
    let router = router();
    call_in(&router, REGION, method, path, body).await
}

/// The one-clause report `clause` makes up.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// A cross-cluster connection request naming `destination` with `alias`, over a source
/// domain every bound admits.
fn outbound_connection(destination: &str, alias: &str) -> Value {
    json!({
        "SourceDomainInfo": {"DomainName": "source-domain"},
        "DestinationDomainInfo": {"DomainName": destination},
        "ConnectionAlias": alias
    })
}

/// One row of the value-half table: a request, and the whole message it has to be refused
/// with.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    expected: String,
}

/// The rows where the clause states NO value: the published form of the domain-name shape,
/// at every position of this API's input surface that carries it.
fn withheld_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a URI label past the domain-name ceiling",
            method: "POST",
            path: format!("/2015-01-01/packages/associate/pkg-0123456789abcdef/{PAST_THE_CEILING}"),
            body: None,
            expected: one_error(&format!(
                "Value at 'domainName' failed to satisfy constraint: {AT_MOST_28}"
            )),
        },
        Row {
            case: "the same shape as a body member past the ceiling",
            method: "POST",
            path: "/2015-01-01/es/domain".to_string(),
            body: Some(json!({"DomainName": PAST_THE_CEILING})),
            expected: one_error(&format!(
                "Value at 'domainName' failed to satisfy constraint: {AT_MOST_28}"
            )),
        },
        Row {
            case: "the same shape inside a structure the body nests",
            method: "POST",
            path: "/2015-01-01/es/ccs/outboundConnection".to_string(),
            body: Some(outbound_connection(PAST_THE_CEILING, "alias")),
            expected: one_error(&format!(
                "Value at 'destinationDomainInfo.domainName' failed to satisfy constraint: \
                 {AT_MOST_28}"
            )),
        },
        Row {
            case: "an element of a list of the same shape, past the element's ceiling",
            method: "POST",
            path: "/2015-01-01/es/domain-info".to_string(),
            body: Some(json!({"DomainNames": [PAST_THE_CEILING]})),
            expected: one_error(&format!(
                "Value at 'domainNames' failed to satisfy constraint: {}",
                domain_name_set()
            )),
        },
        Row {
            case: "an offending element beside one the bounds admit",
            method: "POST",
            path: "/2015-01-01/es/domain-info".to_string(),
            body: Some(json!({"DomainNames": ["good-domain", PAST_THE_CEILING]})),
            expected: one_error(&format!(
                "Value at 'domainNames' failed to satisfy constraint: {}",
                domain_name_set()
            )),
        },
    ]
}

/// The rows where the clause QUOTES the value: every other constraint of the same shape, and
/// another shape past its own ceiling.
fn quoted_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the same URI label below its floor",
            method: "POST",
            path: format!("/2015-01-01/packages/associate/pkg-0123456789abcdef/{BELOW_THE_FLOOR}"),
            body: None,
            expected: one_error(&format!(
                "Value '{BELOW_THE_FLOOR}' at 'domainName' failed to satisfy constraint: \
                 {AT_LEAST_3}"
            )),
        },
        Row {
            case: "the same shape inside a structure, below its floor",
            method: "POST",
            path: "/2015-01-01/es/ccs/outboundConnection".to_string(),
            body: Some(outbound_connection(BELOW_THE_FLOOR, "alias")),
            expected: one_error(&format!(
                "Value '{BELOW_THE_FLOOR}' at 'destinationDomainInfo.domainName' failed to \
                 satisfy constraint: {AT_LEAST_3}"
            )),
        },
        Row {
            case: "an element of the same list below the element's floor",
            method: "POST",
            path: "/2015-01-01/es/domain-info".to_string(),
            body: Some(json!({"DomainNames": [BELOW_THE_FLOOR]})),
            expected: one_error(&format!(
                "Value '[{BELOW_THE_FLOOR}]' at 'domainNames' failed to satisfy constraint: {}",
                domain_name_set()
            )),
        },
        Row {
            case: "another shape past its OWN ceiling",
            method: "POST",
            path: "/2015-01-01/es/ccs/outboundConnection".to_string(),
            body: Some(outbound_connection("destination-domain", ALIAS_PAST_ITS_CEILING)),
            expected: one_error(&format!(
                "Value '{ALIAS_PAST_ITS_CEILING}' at 'connectionAlias' failed to satisfy \
                 constraint: Member must have length less than or equal to 20"
            )),
        },
    ]
}

/// Drive one row and assert the whole message.
async fn assert_refused(row: Row) {
    let Row {
        case,
        method,
        path,
        body,
        expected,
    } = row;
    let answer = call(method, &path, body.as_ref()).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} {}",
        answer.status, answer.body
    );
    assert!(
        answer.error_type.contains("ValidationException"),
        "case {case:?}: expected ValidationException, got {:?} / {}",
        answer.error_type,
        answer.body
    );
    let stated = answer.text(case, "/message");
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

/// RULE: a clause about a value past the DOMAIN NAME shape's ceiling states the member and
/// the bound alone, at every position of the input surface that shape is carried at.
#[tokio::test]
async fn a_value_past_the_published_ceiling_is_stated_without_it() {
    for row in withheld_rows() {
        assert_refused(row).await;
    }
}

/// RULE, the other half: every other clause of this API quotes the value the request
/// carried — the same shape below its floor, and another shape past its own ceiling.
#[tokio::test]
async fn every_other_clause_still_quotes_the_value_the_request_carried() {
    for row in quoted_rows() {
        assert_refused(row).await;
    }
}

/// `POST /2015-01-01/packages/describe`.
const PACKAGES: &str = "/2015-01-01/packages/describe";

/// RULE: a constraint one value of a package listing's FILTER broke is one validation error
/// at the filter's value member, quoting the values that member held and stating the whole
/// requirement set the API publishes for that shape.
#[tokio::test]
async fn a_nested_collection_states_the_published_element_set_at_its_own_member() {
    // The rows vary the POSITION of the offending filter in the list, which filter name
    // carries it, how many values the member held and how many of them offend.
    for (case, filters, at, quoted) in [
        (
            "one offending value in the first filter",
            json!([{"Name": "PackageName", "Value": ["off_pattern"]}]),
            "filters.1.member.value",
            "[off_pattern]",
        ),
        (
            "the SECOND filter, after one the expression admits",
            json!([
                {"Name": "PackageName", "Value": ["ok"]},
                {"Name": "PackageID", "Value": ["pkg_one"]}
            ]),
            "filters.2.member.value",
            "[pkg_one]",
        ),
        (
            "two offending values in one filter",
            json!([{"Name": "PackageStatus", "Value": ["bad_one", "also bad"]}]),
            "filters.1.member.value",
            "[bad_one, also bad]",
        ),
        (
            "an offending value beside one the expression admits",
            json!([{"Name": "PackageName", "Value": ["admitted", "not_admitted"]}]),
            "filters.1.member.value",
            "[admitted, not_admitted]",
        ),
    ] {
        let answer = call(
            "POST",
            PACKAGES,
            Some(&json!({"Filters": filters.clone()})),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        let stated = answer.text(case, "/message");
        let expected = one_error(&format!(
            "Value '{quoted}' at '{at}' failed to satisfy constraint: {}",
            filter_value_set()
        ));
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE, the control for the set above: the CHECK stays the model's, so a value the
/// PUBLISHED bounds would reject and the model's expression admits is carried past the
/// boundary and answered by the operation.
#[tokio::test]
async fn the_published_set_is_stated_and_the_modelled_constraint_is_checked() {
    for (case, value) in [
        ("a value shorter than the published floor", json!(["ok"])),
        ("the empty value the model's expression admits", json!([""])),
        (
            "a value longer than the published ceiling",
            json!(["0123456789012345678901234567890123456789"]),
        ),
    ] {
        let answer = call(
            "POST",
            PACKAGES,
            Some(&json!({"Filters": [{"Name": "PackageName", "Value": value}]})),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a value the modelled expression admits is served, got {} {}",
            answer.status, answer.body
        );
    }
}

/// RULE: whether the clauses state the submitted values is one answer for the WHOLE report —
/// a report carrying one clause that states none states none in any of its clauses.
#[tokio::test]
async fn a_report_that_cannot_quote_one_value_quotes_none_of_them() {
    for (case, path, body, expected) in [
        (
            "an alias past its ceiling beside a destination past the published one",
            "/2015-01-01/es/ccs/outboundConnection",
            outbound_connection(PAST_THE_CEILING, ALIAS_PAST_ITS_CEILING),
            format!(
                "2 validation errors detected: Value at 'connectionAlias' failed to satisfy \
                 constraint: Member must have length less than or equal to 20; Value at \
                 'destinationDomainInfo.domainName' failed to satisfy constraint: {AT_MOST_28}"
            ),
        ),
        (
            "a version outside its expression beside a name past the published ceiling",
            "/2015-01-01/es/domain",
            json!({"DomainName": PAST_THE_CEILING, "ElasticsearchVersion": "99.99"}),
            format!(
                "2 validation errors detected: Value at 'domainName' failed to satisfy \
                 constraint: {AT_MOST_28}; Value at 'elasticsearchVersion' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 ^[0-9]{{1}}\\.[0-9]{{1,2}}$|^OpenSearch_[0-9]{{1,2}}\\.[0-9]{{1,2}}$|\
                 ^OS_[0-9]{{1,2}}\\.[0-9]{{1,2}}$"
            ),
        ),
    ] {
        let answer = call("POST", path, Some(&body)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        let stated = answer.text(case, "/message");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: the clauses of one report are stated in the order of the MEMBER each names, not in
/// the order the validating walk reached them.
#[tokio::test]
async fn the_clauses_of_one_report_are_ordered_by_the_member_they_name() {
    // Both rows carry two offending members whose declaration order and whose member-path
    // order DISAGREE, so the assertion is about the order and not about the walk.
    for (case, method, path, body, expected) in [
        (
            "an alias past its ceiling beside a destination below its floor",
            "POST",
            "/2015-01-01/es/ccs/outboundConnection",
            outbound_connection(BELOW_THE_FLOOR, ALIAS_PAST_ITS_CEILING),
            format!(
                "2 validation errors detected: Value '{ALIAS_PAST_ITS_CEILING}' at \
                 'connectionAlias' failed to satisfy constraint: Member must have length less \
                 than or equal to 20; Value '{BELOW_THE_FLOOR}' at \
                 'destinationDomainInfo.domainName' failed to satisfy constraint: {AT_LEAST_3}"
            ),
        ),
        (
            "a nested member declared after the version it is reported beside",
            "POST",
            "/2015-01-01/es/domain",
            json!({
                "DomainName": "order-probe",
                "ElasticsearchVersion": "99.99",
                "CognitoOptions": {"Enabled": true, "UserPoolId": "bad pool"}
            }),
            "2 validation errors detected: Value 'bad pool' at 'cognitoOptions.userPoolId' \
             failed to satisfy constraint: Member must satisfy regular expression pattern: \
             [\\w-]+_[0-9a-zA-Z]+; Value '99.99' at 'elasticsearchVersion' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: \
             ^[0-9]{1}\\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\\.[0-9]{1,2}$|^OS_[0-9]{1,2}\\.\
             [0-9]{1,2}$"
                .to_string(),
        ),
    ] {
        let answer = call(method, path, Some(&body)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        let stated = answer.text(case, "/message");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}
