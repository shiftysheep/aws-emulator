// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHERE the domain-scoped authorization decision sits in the
//! request walk: ahead of every check the service makes of the request's own input.
//!
//! The rule under test: a domain-scoped operation decides whether the caller may act in the
//! named domain BEFORE it judges anything the request carries, so a request scoped to a domain
//! the account holds none under answers 403 `AccessDeniedException` with
//! `User is not permitted to perform operation: <OperationName>` — even when the input also
//! breaks a requirement the service states itself (a cross-member requirement, a member of an
//! enum shape, a nested member, a path label or a query member, none of which the modelled
//! constraints express, so the request walk admits them and the handler is where they are
//! judged). An unauthorized caller must never be told that its request is malformed: the
//! refusal a client branches on is the permission one.
//!
//! `domain_scoped_listing_authorization_order` asserts the same place in the walk for a
//! paginated listing's `nextToken`; this suite asserts it for what a request BODY, a path
//! label and a query member carry, over operations whose handlers refuse input themselves.
//!
//! Each half is asserted over a TABLE, not one request:
//!
//! * every row below, crossed with domain identifiers differing in separator, length and
//!   content, each naming no domain this store holds — all of which answer the denial;
//! * the same rows under the domain that holds their resources, which ARE refused 400
//!   `ValidationException` — so authorization has not swallowed the service's own check of
//!   the input, it only runs before it.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// A `UserProfileId` of the form the model admits (smithy_query shape="UserProfileId"), used
/// where a row addresses a profile by identifier.
const A_USER_PROFILE_ID: &str = "a21c5b80-2d3e-4f11-8ab7-0c1d2e3f4a5c";

/// More column names than this emulator evaluates in one asset filter
/// (`MAX_INCLUDED_COLUMN_NAMES`), which the model does not bound — so the list satisfies every
/// modelled constraint and the service refuses it itself.
fn oversized_column_list() -> Vec<String> {
    let over =
        service_com_amazonaws_datazone_datazone::state::MAX_INCLUDED_COLUMN_NAMES + 1;
    (0..over).map(|column| format!("column_{column}")).collect()
}

/// Domain identifiers no domain in the store carries, each satisfying `DomainId`'s modelled
/// pattern `^dzd[-_][a-zA-Z0-9_-]{1,36}$` (smithy_query shape="DomainId") so that nothing
/// refuses them before a handler runs. The rows differ along what the pattern leaves open:
/// which separator, the shortest and the longest tail it admits, and a tail mixing the other
/// characters of the class.
fn unserved_domain_ids() -> Vec<(&'static str, String)> {
    vec![
        ("an underscore separator", "dzd_nobodyholdsthis0".to_string()),
        ("a hyphen separator", "dzd-nobodyholdsthis1".to_string()),
        ("the shortest tail the pattern admits", "dzd_b".to_string()),
        (
            "the longest tail the pattern admits",
            format!("dzd_{}", "b".repeat(36)),
        ),
        (
            "a tail mixing digits, hyphens and underscores",
            "dzd_9-absent_4".to_string(),
        ),
    ]
}

/// One domain-scoped request whose input the SERVICE itself refuses: the operation the model
/// binds, how it is addressed under `/v2/domains/{domainIdentifier}`, and the body it carries
/// (none for a request that carries its input in the URI).
struct Refused {
    operation: &'static str,
    method: &'static str,
    /// What the request is about, for the assertion messages.
    fault: &'static str,
    /// The path and query under `/v2/domains/{domainIdentifier}/`.
    path: String,
    body: Option<Value>,
}

impl Refused {
    /// This request, scoped to `domain`.
    fn uri(&self, domain: &str) -> String {
        format!("/v2/domains/{domain}/{}", self.path)
    }

    /// The `message` a denial of this request must carry: the fixed sentence plus the one
    /// variable part, the name of the operation the caller invoked. Spelled out here rather
    /// than read off the service, so the suite pins the WORDING and not merely the service's
    /// agreement with itself.
    fn denial_message(&self) -> String {
        format!(
            "User is not permitted to perform operation: {}",
            self.operation
        )
    }

    /// The case label for an assertion message.
    fn label(&self) -> String {
        format!("{} carrying {}", self.operation, self.fault)
    }
}

/// One domain holding the resources the rows address.
struct Served {
    domain: String,
    root_unit: String,
    project: String,
    asset: String,
}

impl Served {
    /// The rows: domain-scoped requests whose input satisfies every modelled constraint and
    /// breaks a requirement the service states ITSELF — one the model does not express, so the
    /// request walk admits the request and the handler is where it is refused. They differ
    /// along WHERE the offending value rides (a body member, a member nested inside one, a
    /// query member), along what makes it wrong (a cross-member requirement, text naming no
    /// value, a size this emulator does not evaluate, a grammar, an opaque token this service
    /// never issued, two members describing different things), and along the HTTP method.
    fn rows(&self) -> Vec<Refused> {
        vec![
            Refused {
                operation: "CreateDataSource",
                method: "POST",
                fault: "neither an environment nor a connection to import through",
                path: "data-sources".to_string(),
                body: Some(json!({
                    "name": "order-case-source",
                    "projectIdentifier": self.project,
                    "type": "GLUE",
                })),
            },
            Refused {
                operation: "UpdateRootDomainUnitOwner",
                method: "PATCH",
                fault: "text naming no principal for the member it requires one for",
                path: "root-domain-unit-owner".to_string(),
                body: Some(json!({
                    "currentOwner": A_USER_PROFILE_ID,
                    "newOwner": "   ",
                })),
            },
            Refused {
                operation: "CreateAssetFilter",
                method: "POST",
                fault: "a column list longer than the service evaluates",
                path: format!("assets/{}/filters", self.asset),
                body: Some(json!({
                    "name": "order case filter",
                    "configuration": {
                        "columnConfiguration": { "includedColumnNames": oversized_column_list() },
                    },
                })),
            },
            Refused {
                operation: "QueryGraph",
                method: "POST",
                fault: "its two match clauses in the wrong order",
                path: "graph/query".to_string(),
                body: Some(json!({
                    "match": [
                        { "relationPattern": {
                            "relationType": "LINEAGE",
                            "relationDirection": "IN",
                        } },
                        { "entityPattern": {
                            "entityType": "LINEAGE_NODE",
                            "identifier": "orders/daily",
                        } },
                    ],
                })),
            },
            Refused {
                operation: "AddPolicyGrant",
                method: "POST",
                fault: "a detail describing another policy than its policyType",
                path: format!("policies/managed/DOMAIN_UNIT/{}/addGrant", self.root_unit),
                body: Some(json!({
                    "policyType": "CREATE_GLOSSARY",
                    "principal": { "user": { "userIdentifier": "someone" } },
                    "detail": { "createProject": { "includeChildDomainUnits": false } },
                })),
            },
            Refused {
                operation: "ListDataSources",
                method: "GET",
                fault: "a pagination token this service never issued, as a query member",
                path: format!(
                    "data-sources?projectIdentifier={}&nextToken=notatoken",
                    self.project
                ),
                body: None,
            },
        ]
    }
}

/// The `message` member an answer carries, absent when the body carries none.
fn message_member(answer: &Answer) -> Option<String> {
    answer
        .body
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Create a domain holding every resource the rows address, through the same HTTP surface a
/// client uses.
async fn served(dz: &Emulator, domain_name: &str) -> Served {
    let domain = dz.available_domain(domain_name).await;
    let read = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    assert_eq!(
        read.status, 200,
        "reading the domain back: expected 200, got {} {:?}",
        read.status, read.body
    );
    let project = dz.project(&domain, "authorization order owner").await;
    let asset = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/assets"),
            Some(json!({
                "name": "authorization order asset",
                "typeIdentifier": "amazon.datazone.RelationalTable",
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        asset.status, 201,
        "CreateAsset: expected 201, got {} {:?}",
        asset.status, asset.body
    );
    Served {
        domain,
        root_unit: read.s("rootDomainUnitId"),
        project,
        asset: asset.s("id"),
    }
}

#[tokio::test]
async fn an_unauthorized_request_is_denied_before_its_input_is_judged() {
    let dz = Emulator::new();
    let fixture = served(&dz, "body-order-domain").await;

    for (domain_label, unserved) in unserved_domain_ids() {
        for row in fixture.rows() {
            let case = format!("{} through {domain_label}", row.label());
            let answer = dz
                .call(row.method, &row.uri(&unserved), row.body.clone())
                .await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected the modelled denial, got {} {:?} {:?}",
                answer.status,
                answer.error_code,
                answer.body
            );
            let message = message_member(&answer);
            assert_eq!(
                message,
                Some(row.denial_message()),
                "case {case:?}: the denial must name only the operation, got {message:?}"
            );
            assert!(
                message.as_ref().is_none_or(|text| !text.contains(&unserved)),
                "case {case:?}: the denial must state nothing about what the request \
                 addressed, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_services_own_check_still_refuses_the_same_input_inside_a_domain_it_may_act_in() {
    let dz = Emulator::new();
    let fixture = served(&dz, "body-order-served").await;

    // The control for the rule above: the denial has not swallowed the service's own check of
    // the input, it only runs before it — so inside a domain the caller may act in, the very
    // same request is refused as bad input.
    for row in fixture.rows() {
        let case = row.label();
        let answer = dz
            .call(row.method, &row.uri(&fixture.domain), row.body.clone())
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the service's own refusal of the input, got {} {:?} {:?}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let message = message_member(&answer);
        assert!(
            message
                .as_ref()
                .is_some_and(|text| !text.contains("not permitted to perform operation")),
            "case {case:?}: an authorized caller must be told what is wrong with the input, \
             got {message:?}"
        );
    }
}
