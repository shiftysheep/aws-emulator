// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHERE a constraint the MODEL declares on an input member is
//! settled, when the handler is the one applying it.
//!
//! The rule under test: a constraint the model declares on an input member is a property of
//! the request's SHAPE alone, so it is settled before the caller's permission on the domain
//! the request names and before any resource is resolved — the place the centralized request
//! walk settles every constraint it can check itself. A value outside such a constraint is
//! therefore refused HTTP 400 `ValidationException`, naming the member and the requirement,
//! whether or not the account holds a domain under the identifier the request addressed.
//!
//! A few of those constraints the request walk cannot check, so the handler applies them: a
//! `@pattern` that needs look-around (`FormTypeName`), and a shape the input carries as a
//! plain `String` while every report of the resource carries it constrained
//! (`CreateEnvironment`'s `name`, `environmentAccountIdentifier` and
//! `environmentAccountRegion`). Where the handler checks them changed nothing about WHICH
//! requests are refused — only that an unheld domain no longer hides the refusal behind the
//! permission one.
//!
//! This is not the rule `domain_scoped_body_authorization_order` pins: a requirement the
//! SERVICE states itself — one no modelled constraint expresses — is still judged after the
//! domain-scoped authorization decision, and an unauthorized caller is still told only that
//! it may not act in the domain.
//!
//! Each half is asserted over a TABLE: every row below, crossed with domain identifiers no
//! domain of this store carries and with the domain the caller may act in, all of which
//! answer the same constraint refusal; and the creates whose input satisfies the same
//! constraints, which ARE served, so the permission guard refuses no caller AWS permits.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// A `ProjectId` of the form the model admits (`^[a-zA-Z0-9_-]{1,36}$`, SOURCE:
/// `smithy_query(query="shape", shape="ProjectId")`), so nothing about the owning project is
/// what the boundary refuses in a row about another member.
const SOME_PROJECT_ID: &str = "project1";

/// A `model` every `CreateFormType` row that is not about that member carries: the `Model`
/// union's only member is `smithy` (SOURCE: `smithy_query(query="shape", shape="Model")`).
fn a_form_model() -> Value {
    json!({ "smithy": "structure SomeForm {\n  id: String\n}" })
}

/// The whole `message` of a refusal that reports one `@pattern`: the boundary's fixed
/// sentence, with the member path taken from the request, the pattern reported in its
/// whole-value form, and the rejected value only where the clause shows one. Spelled out here
/// rather than read off the service, so the suite pins the WORDING and not merely the
/// service's agreement with itself.
fn pattern_message(member: &str, shown: Option<&str>, reported_pattern: &str) -> String {
    let value = match shown {
        Some(value) => format!("Value '{value}' "),
        None => "Value ".to_string(),
    };
    format!(
        "1 validation error detected: {value}at '{member}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {reported_pattern}"
    )
}

/// The whole `message` of a refusal that reports one requirement other than a pattern, which
/// names the member alone.
fn requirement_message(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// `FormTypeName`'s modelled pattern as a refusal reports it: the outermost anchors dropped,
/// the ones inside its alternation kept. SOURCE:
/// `smithy_query(query="shape", shape="FormTypeName")` — length 1..128, pattern
/// `^(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$`.
const REPORTED_FORM_TYPE_NAME_PATTERN: &str = r"(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*";

/// `EnvironmentName`'s modelled pattern as a refusal reports it. SOURCE:
/// `smithy_query(query="shape", shape="EnvironmentName")` — length 1..64, pattern `^[\w -]+$`.
const REPORTED_ENVIRONMENT_NAME_PATTERN: &str = r"[\w -]+";

/// `AwsAccountId`'s and `AwsRegion`'s modelled patterns as a refusal reports them. SOURCE:
/// `smithy_query(query="shape", shape="AwsAccountId,AwsRegion")` — `^\d{12}$` and
/// `^[a-z]{2}-[a-z]{4,10}-\d$`.
const REPORTED_ACCOUNT_ID_PATTERN: &str = r"\d{12}";
const REPORTED_REGION_PATTERN: &str = r"[a-z]{2}-[a-z]{4,10}-\d";

/// One request whose input is outside a constraint the MODEL declares and the HANDLER
/// applies, with the whole `message` the refusal must carry.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    method: &'static str,
    /// The path under `/v2/domains/{domainIdentifier}/`.
    path: &'static str,
    body: Value,
    message: String,
}

impl Row {
    /// This request, scoped to `domain`.
    fn uri(&self, domain: &str) -> String {
        format!("/v2/domains/{domain}/{}", self.path)
    }
}

/// The rows: requests outside a constraint the model declares, differing along WHICH
/// constraint is broken (a pattern needing look-around, a pattern on a plain-`String` member,
/// a length bound on a string, a length bound on a union's active member), along WHERE the
/// offending value rides (a required member, an optional one, a member nested in a union),
/// along whether the clause SHOWS the rejected value, and across two operations.
fn rows() -> Vec<Row> {
    let form_name_message = pattern_message("name", None, REPORTED_FORM_TYPE_NAME_PATTERN);
    let form_type_row = |case: &'static str, name: &str| Row {
        case,
        method: "POST",
        path: "form-types",
        body: json!({
            "name": name,
            "model": a_form_model(),
            "owningProjectIdentifier": SOME_PROJECT_ID,
        }),
        message: form_name_message.clone(),
    };
    vec![
        // Every way of missing `FormTypeName`'s pattern that its length bound does not
        // already catch: a leading digit and a leading underscore with nothing alphanumeric
        // after it are what its look-ahead and its second alternative rule out, and a
        // character outside `\w` is outside both alternatives — in the bare name, and after
        // the one literal prefix the pattern admits.
        form_type_row("a form type name opening with a digit", "9bad"),
        form_type_row("a form type name that is one underscore", "_"),
        form_type_row("a form type name carrying a dot", "bad.name"),
        form_type_row("a form type name carrying a hyphen", "bad-name"),
        form_type_row(
            "a service-namespaced form type name opening with a digit",
            "amazon.datazone.9bad",
        ),
        // The `Model` union's own member: a constraint inside a union, which the request walk
        // does not reach either. `Model`'s `smithy` is 1..100000 (SOURCE:
        // `smithy_query(query="shape", shape="Model")`), so an empty document is outside it.
        Row {
            case: "an empty smithy model document",
            method: "POST",
            path: "form-types",
            body: json!({
                "name": "OrderForm",
                "model": { "smithy": "" },
                "owningProjectIdentifier": SOME_PROJECT_ID,
            }),
            message: "model.smithy has length 0, which does not satisfy the constraint: \
                      Member must have length between 1 and 100000, inclusive"
                .to_string(),
        },
        // The members another operation carries as plain `String`s while every report of the
        // resource carries them constrained.
        Row {
            case: "an environment name carrying a character outside its class",
            method: "POST",
            path: "environments",
            body: json!({
                "name": "bad!name",
                "projectIdentifier": SOME_PROJECT_ID,
            }),
            message: pattern_message("name", None, REPORTED_ENVIRONMENT_NAME_PATTERN),
        },
        Row {
            case: "an environment name shorter than the modelled minimum",
            method: "POST",
            path: "environments",
            body: json!({
                "name": "",
                "projectIdentifier": SOME_PROJECT_ID,
            }),
            message: requirement_message(
                "name",
                "Member must have length greater than or equal to 1",
            ),
        },
        Row {
            case: "an account identifier that is not twelve digits",
            method: "POST",
            path: "environments",
            body: json!({
                "name": "order environment",
                "projectIdentifier": SOME_PROJECT_ID,
                "environmentAccountIdentifier": "12345",
            }),
            message: pattern_message("environmentAccountIdentifier", Some("12345"), REPORTED_ACCOUNT_ID_PATTERN),
        },
        Row {
            case: "a Region of a form no Region takes",
            method: "POST",
            path: "environments",
            body: json!({
                "name": "order environment",
                "projectIdentifier": SOME_PROJECT_ID,
                "environmentAccountRegion": "useast1",
            }),
            message: pattern_message(
                "environmentAccountRegion",
                Some("useast1"),
                REPORTED_REGION_PATTERN,
            ),
        },
    ]
}

/// Domain identifiers no domain of this store carries, each satisfying `DomainId`'s modelled
/// pattern `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (SOURCE:
/// `smithy_query(query="shape", shape="DomainId")`) so that nothing refuses them before a
/// handler runs. They differ along what the pattern leaves open: the separator, the shortest
/// and the longest tail it admits, and a tail mixing the other characters of the class.
fn unheld_domain_ids() -> Vec<(&'static str, String)> {
    vec![
        ("an underscore separator", "dzd_nobodyholdsthis0".to_string()),
        ("a hyphen separator", "dzd-nobodyholdsthis1".to_string()),
        ("the shortest tail the pattern admits", "dzd_b".to_string()),
        (
            "the longest tail the pattern admits",
            format!("dzd_{}", "b".repeat(36)),
        ),
    ]
}

/// The `message` member an answer carries, absent when the body carries none.
fn message_member(answer: &Answer) -> Option<String> {
    answer
        .body
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert `answer` is the constraint refusal `row` must get, whatever domain it addressed.
fn assert_constraint_refusal(case: &str, row: &Row, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled constraint refusal, got {} {:?} {:?}",
        answer.status,
        answer.error_code,
        answer.body
    );
    let message = message_member(answer);
    assert_eq!(
        message.as_deref(),
        Some(row.message.as_str()),
        "case {case:?}: expected the boundary's constraint wording, got {message:?}"
    );
}

#[tokio::test]
async fn a_modelled_constraint_is_refused_in_a_domain_the_account_holds_none_under() {
    let dz = Emulator::new();

    for (domain_label, unheld) in unheld_domain_ids() {
        for row in rows() {
            let case = format!("{} through {domain_label}", row.case);
            let answer = dz
                .call(row.method, &row.uri(&unheld), Some(row.body.clone()))
                .await;
            assert_constraint_refusal(&case, &row, &answer);
            let message = message_member(&answer);
            assert!(
                message
                    .as_ref()
                    .is_some_and(|text| !text.contains("not permitted to perform operation")),
                "case {case:?}: a malformed request must be told what is wrong with it rather \
                 than that its principal lacks a permission, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_input_is_refused_the_same_way_inside_a_domain_the_caller_may_act_in() {
    let dz = Emulator::new();
    let domain = dz.available_domain("constraint-order-domain").await;

    // The control for the rule above: deciding the constraint first has swallowed nothing —
    // inside a domain the caller may act in, the very same requests carry the very same
    // refusal.
    for row in rows() {
        let case = format!("{} inside the served domain", row.case);
        let answer = dz
            .call(row.method, &row.uri(&domain), Some(row.body.clone()))
            .await;
        assert_constraint_refusal(&case, &row, &answer);
    }
}

#[tokio::test]
async fn a_form_type_name_the_pattern_admits_is_created_and_reads_back() {
    let dz = Emulator::new();
    let domain = dz.available_domain("constraint-order-served").await;
    let project = dz.project(&domain, "constraint order owner").await;

    // The other half of the rule: the permission guard refuses no caller AWS permits, so a
    // name the pattern ADMITS is created and read back. The rows span the alternatives the
    // pattern offers — a bare name, the service-namespaced form it admits only for a name
    // opening with a letter, and the underscore alternative at its shortest and with digits
    // and underscores after it.
    for name in ["OrderForm", "_0", "_order_form2", "Order_Form2"] {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/form-types"),
                Some(json!({
                    "name": name,
                    "model": a_form_model(),
                    "owningProjectIdentifier": project,
                })),
            )
            .await;
        assert_eq!(
            (created.status, created.error_code.as_str()),
            (201, ""),
            "case {name:?}: CreateFormType must answer the modelled success status, got {} {:?} {:?}",
            created.status,
            created.error_code,
            created.body
        );
        assert_eq!(
            (created.s("name").as_str(), created.s("revision").as_str()),
            (name, "1"),
            "case {name:?}: CreateFormType must report the name it stored at its first \
             revision, got {:?}",
            created.body
        );

        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/form-types/{name}"),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.s("name").as_str()),
            (200, name),
            "case {name:?}: GetFormType must answer from the stored record, got {} {:?}",
            read.status,
            read.body
        );
    }
}
