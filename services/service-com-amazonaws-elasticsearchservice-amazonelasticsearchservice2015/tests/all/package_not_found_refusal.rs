// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of this API's package plane: a `PackageID` that
//! resolves to no package visible to the caller is refused as a bad input VALUE —
//! **HTTP 400** carrying `ValidationException` and the service's own fixed sentence
//! for the condition, which has no variable part, so the id the call could not
//! resolve does not appear in it.
//!
//! The sentence and the class are the service crate's
//! `state::PACKAGE_NOT_FOUND_MESSAGE` / `state::package_not_found`, read from the
//! crate rather than restated here, so one statement of the wording covers every
//! operation. A package is ONE resource of the service published through two API
//! versions, and this is the class, the status and the sentence the 2021-01-01
//! surface answers an unresolvable package id with as well.
//!
//! The rule is asserted over a TABLE, not over one call: every implemented operation
//! of this crate that resolves a package by id, each HTTP method those routes use
//! (GET, POST, DELETE), each place the identifier is bound (a URI label and a body
//! member), and each way an id can miss — never minted, minted in ANOTHER Region, or
//! held here until a delete took it away — over both forms `PackageID`'s own
//! expression admits.
//!
//! Two controls keep the refusal about the id rather than about the route: the same
//! routes answer 200 for an id that DOES resolve (one this account created and one
//! the SERVICE publishes), and `AssociatePackage` given a package that resolves falls
//! through to the DOMAIN's own refusal, which this API answers differently — so the
//! two resources the route names are not conflated.
//!
//! The members and errors asserted are this model's own:
//!
//! ```text
//! smithy_query(query="operation",operation="GetPackageVersionHistory,ListDomainsForPackage,UpdatePackage,AssociatePackage,DeletePackage",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::{
    published_packages, NOT_ON_LATEST_SOFTWARE_MESSAGE, PACKAGE_NOT_FOUND_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for unless the case says otherwise.
const REGION: &str = "us-east-1";

/// A second Region, so a row can name a package another Region's control plane holds.
const OTHER_REGION: &str = "eu-west-1";

/// The status an unresolvable `PackageID` is refused with.
const BAD_REQUEST: u16 = 400;

/// The error class that status carries.
const VALIDATION: &str = "ValidationException";

/// One operation that names a package by id, and where the route binds the id.
struct PackageCall {
    operation: &'static str,
    method: &'static str,
    /// The path the id goes in, which for the one route that binds it in the body is
    /// the same path for every id.
    path: fn(&str) -> String,
    /// The body the id goes in, for the route that binds it there.
    body: fn(&str) -> Option<Value>,
}

/// Every implemented operation of this crate that resolves a package by id.
///
/// `DissociatePackage` is NOT here: it is still scaffolded, so it answers 501 for every
/// request and resolves no id at all.
fn package_calls() -> Vec<PackageCall> {
    vec![
        PackageCall {
            operation: "GetPackageVersionHistory",
            method: "GET",
            path: |id| format!("/2015-01-01/packages/{id}/history"),
            body: |_| None,
        },
        PackageCall {
            operation: "ListDomainsForPackage",
            method: "GET",
            path: |id| format!("/2015-01-01/packages/{id}/domains"),
            body: |_| None,
        },
        PackageCall {
            operation: "AssociatePackage",
            method: "POST",
            path: |id| format!("/2015-01-01/packages/associate/{id}/{PRESENT_DOMAIN}"),
            body: |_| None,
        },
        PackageCall {
            // The one route that binds the id in the BODY rather than in the URI.
            operation: "UpdatePackage",
            method: "POST",
            path: |_| "/2015-01-01/packages/update".to_string(),
            body: |id| {
                Some(json!({
                    "PackageID": id,
                    "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "v2.txt"}
                }))
            },
        },
        PackageCall {
            operation: "DeletePackage",
            method: "DELETE",
            path: |id| format!("/2015-01-01/packages/{id}"),
            body: |_| None,
        },
    ]
}

/// A domain this account holds, so an `AssociatePackage` row's refusal is about the
/// package the route names and not about the domain.
const PRESENT_DOMAIN: &str = "present-domain";

/// One call of `call` for `package_id`, signed for `region`.
async fn call_package(
    router: &MultiServiceRouter,
    region: &str,
    call: &PackageCall,
    package_id: &str,
) -> Answer {
    let body = (call.body)(package_id);
    call_in(
        router,
        region,
        call.method,
        &(call.path)(package_id),
        body.as_ref(),
    )
    .await
}

/// Create a domain in `region`, answering its name.
async fn create_domain(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let created = call_in(
        router,
        region,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({"DomainName": name})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the domain create must answer 200, got {} {}",
        created.status, created.body
    );
    name.to_string()
}

/// Create a package in `region`, answering the id the service minted for it.
async fn create_package(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let created = call_in(
        router,
        region,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "v1.txt"}
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the package create must answer 200, got {} {}",
        created.status, created.body
    );
    created.text(name, "/PackageDetails/PackageID")
}

/// The ids reported by a `DescribePackages` signed for `region`, which is what the
/// refusals below must leave untouched.
async fn listed_ids(router: &MultiServiceRouter, region: &str, case: &str) -> Vec<String> {
    let answer = call_in(
        router,
        region,
        "POST",
        "/2015-01-01/packages/describe",
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the listing must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/PackageDetailsList")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: PackageDetailsList is not a list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry
                .pointer("/PackageID")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: an entry has no PackageID, got {entry}"))
                .to_string()
        })
        .collect()
}

/// Assert one row: HTTP 400, `ValidationException`, and the service's fixed sentence
/// WHOLE — so the id that resolved to nothing is nowhere in the message.
fn assert_package_not_found(case: &str, package_id: &str, answer: &Answer) {
    assert_eq!(
        answer.status, BAD_REQUEST,
        "case {case:?}: an unresolvable package id must answer HTTP {BAD_REQUEST}, got {} {}",
        answer.status, answer.body
    );
    assert!(
        answer.error_type.contains(VALIDATION),
        "case {case:?}: the error must be {VALIDATION}, got {:?} / {}",
        answer.error_type,
        answer.body
    );
    let message = answer.text(case, "/message");
    assert_eq!(
        message, PACKAGE_NOT_FOUND_MESSAGE,
        "case {case:?}: expected {PACKAGE_NOT_FOUND_MESSAGE:?}, got {message:?}"
    );
    assert!(
        !message.contains(package_id),
        "case {case:?}: the fixed sentence must not carry the rejected id {package_id:?}, got \
         {message:?}"
    );
}

/// RULE: on every operation of this API that resolves a package by id, an id that
/// resolves to no package visible to the caller is refused with HTTP 400
/// `ValidationException` carrying the service's fixed sentence and none of the
/// request's values.
#[tokio::test]
async fn an_unresolvable_package_id_is_refused_as_invalid_input_on_every_operation() {
    let router = router();

    // A domain and a package that DO exist, so no row below is refused for the wrong
    // reason, and one package held by ANOTHER Region's control plane.
    create_domain(&router, REGION, PRESENT_DOMAIN).await;
    let present_package = create_package(&router, REGION, "present-package").await;
    let elsewhere_package = create_package(&router, OTHER_REGION, "elsewhere-package").await;
    // A package this Region held until a delete took it away: an id that once resolved
    // here misses afterwards exactly like one that never did.
    let removed_package = create_package(&router, REGION, "removed-package").await;
    let removed = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("/2015-01-01/packages/{removed_package}"),
        None,
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "the delete that empties the slot must answer 200, got {} {}",
        removed.status, removed.body
    );

    let before = listed_ids(&router, REGION, "before the table").await;

    // Rows differ along HOW the id misses and along which form `PackageID` admits it
    // takes: the long form a published id carries, the short account form, the
    // numeric form, an id another Region holds, and an id a delete took away.
    let absent = [
        (
            "the long form, nothing minted",
            "pkg-0000000000000000000000000000000000000001".to_string(),
        ),
        ("the short form, nothing minted", "pkg-00000000000000ff".to_string()),
        ("the numeric form, nothing minted", "F1234567890".to_string()),
        ("an id another Region holds", elsewhere_package.clone()),
        ("an id a delete took away", removed_package.clone()),
    ];

    for (form, package_id) in &absent {
        assert!(
            !before.contains(package_id),
            "case {form:?}: {package_id} must be an id this Region reports no package under, got \
             {before:?}"
        );
        for call in package_calls() {
            let case = format!("{} with {form}", call.operation);
            let answer = call_package(&router, REGION, &call, package_id).await;
            assert_package_not_found(&case, package_id, &answer);
        }
    }

    // None of those refusals changed what a later caller sees: the listing is as it
    // was, and the package that was there is still readable.
    assert_eq!(
        listed_ids(&router, REGION, "after the table").await,
        before,
        "after the table: the refusals must leave this Region's listing as it was"
    );
    let read = call_in(
        &router,
        REGION,
        "GET",
        &format!("/2015-01-01/packages/{present_package}/history"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "after the table: the package this Region holds is still readable, got {} {}",
        read.status, read.body
    );
}

/// The control: the same routes serve an id that DOES resolve — one this account
/// created and one the SERVICE publishes — so the refusal above is the id's absence
/// and not the route. `AssociatePackage` is the row that shows the precedence: given
/// a package that resolves it falls through to the DOMAIN's own refusal, which this
/// API answers with its missing-resource class instead.
#[tokio::test]
async fn the_same_routes_serve_an_id_that_resolves() {
    let router = router();
    let present_package = create_package(&router, REGION, "control-package").await;
    let published = published_packages()
        .into_iter()
        .map(|package| package.package_id)
        .next()
        .expect("the service publishes a catalog");

    for (case, package_id) in [
        ("a package this account created", present_package.clone()),
        ("a package the service publishes", published),
    ] {
        for (operation, path) in [
            (
                "GetPackageVersionHistory",
                format!("/2015-01-01/packages/{package_id}/history"),
            ),
            (
                "ListDomainsForPackage",
                format!("/2015-01-01/packages/{package_id}/domains"),
            ),
        ] {
            let answer = call_in(&router, REGION, "GET", &path, None).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?} on {operation}: an id that resolves must answer 200, got {} {}",
                answer.status, answer.body
            );
            assert!(
                answer.error_type.is_empty(),
                "case {case:?} on {operation}: a success carries no error type, got {:?}",
                answer.error_type
            );
        }

        // The package resolved, so the next thing the associate judges is the DOMAIN:
        // its package-feature precondition, which is refused with the service's own
        // software-version sentence rather than with this operation's
        // unresolvable-package case.
        let associate = call_in(
            &router,
            REGION,
            "POST",
            &format!("/2015-01-01/packages/associate/{package_id}/absent-domain"),
            None,
        )
        .await;
        assert_eq!(
            associate.status, 400,
            "case {case:?}: with the package resolved the associate must reach the domain, got {} \
             {}",
            associate.status, associate.body
        );
        assert_eq!(
            associate.text(case, "/message"),
            NOT_ON_LATEST_SOFTWARE_MESSAGE,
            "case {case:?}: the refusal must be the domain's own, got {}",
            associate.body
        );
    }

    // DeletePackage serves the account's package, and the SAME id misses afterwards:
    // one route, two answers, decided by whether the id resolves.
    let deleted = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("/2015-01-01/packages/{present_package}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {present_package:?}: deleting a package this account holds must answer 200, got {} \
         {}",
        deleted.status, deleted.body
    );
    let again = call_package(
        &router,
        REGION,
        &PackageCall {
            operation: "DeletePackage",
            method: "DELETE",
            path: |id| format!("/2015-01-01/packages/{id}"),
            body: |_| None,
        },
        &present_package,
    )
    .await;
    assert_package_not_found("DeletePackage repeated", &present_package, &again);
}
