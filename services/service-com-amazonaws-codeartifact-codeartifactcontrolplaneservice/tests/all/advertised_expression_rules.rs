// SPDX-License-Identifier: CC0-1.0

//! WHICH expression a `400 ValidationException` clause of this service advertises, asserted
//! end-to-end over the wire.
//!
//! The clause is fixed text — `Value '<value>' at '<member>' failed to satisfy constraint:
//! Member must satisfy regular expression pattern: <expression>` — and the rule is about the
//! `<expression>` half alone:
//!
//! * a clause quotes the member's OWN `@pattern` with the whole-value anchors (`^`/`$`)
//!   dropped; and
//! * at a member whose value names a PACKAGE COORDINATE — a package's namespace or name, one
//!   of its versions, or the revision of one — an abbreviated whitespace class is advertised
//!   written out as the two Unicode classes it stands for, the form this model itself uses
//!   where it writes the class out.
//!
//! So the SAME model expression is advertised two ways depending on the member that carries
//! it: `^\S+$` reads `\S+` at an ARN, a pagination token and a policy revision, and
//! `[^\p{C}\p{IsWhitespace}]+` at a package version's revision. The CHECK is the model's
//! expression as written either way — every row here is refused — so nothing about which
//! requests are admitted depends on the advertised text.
//!
//! Source for every expression below: `smithy_query(query="shape",
//! shape="Arn,PaginationToken,PolicyRevision,PolicyDocument,PackageVersionRevision,PackageNamespace,PackageName,DomainName,AssetName")`.

use serde_json::{json, Value};

use crate::harness::{call, create_domain, emulator};

/// The status and error code every row answers.
const INVALID: (u16, &str) = (400, "ValidationException");

/// `Arn`, `PaginationToken` and `PolicyRevision` all declare `^\S+$`; none of them names a
/// package coordinate, so a clause advertises the model's own text.
const WHITESPACE_COMPLEMENT: &str = r"\S+";

/// `PackageVersionRevision` declares the same `^\S+$`, and DOES name a package coordinate.
const WRITTEN_OUT_COMPLEMENT: &str = r"[^\p{C}\p{IsWhitespace}]+";

/// `PackageNamespace` and `PackageName` declare `^[^#/\s]+$` — the abbreviation inside a
/// negated class, beside the two characters a coordinate may not carry — at a coordinate.
const WRITTEN_OUT_COORDINATE: &str = r"[^#/\p{C}\p{IsWhitespace}]+";

/// `PolicyDocument` declares `^[\P{C}\s]+$`: the same abbreviation at a member that names no
/// coordinate, so it stays as the model writes it.
const POLICY_DOCUMENT: &str = r"[\P{C}\s]+";

/// `DomainName` names no abbreviated class at all, at a member that is no coordinate.
const DOMAIN_NAME: &str = r"[a-z][a-z0-9\-]{0,48}[a-z0-9]";

/// A policy document every row that carries one satisfies, so the only clause such a row
/// earns is the one it is about.
fn policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": "*",
            "Action": "codeartifact:DescribeDomain",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// One row: a request carrying one value outside one member's `@pattern`, and the expression
/// the clause about it must advertise.
struct Case {
    label: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The value the request carried, which the clause quotes.
    value: String,
    /// The member the clause names.
    member: &'static str,
    expression: &'static str,
}

/// The whole message a row's 400 must carry.
fn expected(case: &Case) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {}",
        case.value, case.member, case.expression
    )
}

/// Every member of this model that carries an abbreviated whitespace class, plus two that
/// carry none, each refused for its expression alone.
#[tokio::test]
async fn a_clause_advertises_the_members_own_expression() {
    let router = emulator();
    // A value no expression above admits: whitespace inside it breaks `\S+`, `[^#/\s]+` and
    // `[a-z]...` alike, while clearing every length bound those shapes declare.
    let spaced = "rev one";
    let document = policy();

    let cases = vec![
        Case {
            label: "CreateDomain, encryptionKey (Arn)",
            method: "POST",
            uri: "/v1/domain?domain=ok-domain".to_string(),
            body: Some(json!({ "encryptionKey": spaced })),
            value: spaced.to_string(),
            member: "encryptionKey",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            label: "ListDomains, nextToken (PaginationToken) in the body",
            method: "POST",
            uri: "/v1/domains".to_string(),
            body: Some(json!({ "nextToken": spaced })),
            value: spaced.to_string(),
            member: "nextToken",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            label: "ListPackages, nextToken (PaginationToken) as a query parameter",
            method: "POST",
            uri: "/v1/packages?domain=ok-domain&repository=ok-repo&next-token=rev%20one"
                .to_string(),
            body: Some(json!({})),
            value: spaced.to_string(),
            member: "nextToken",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            // `domain` travels in the BODY here, beside the revision
            // (`smithy_query(query="operation", operation="PutDomainPermissionsPolicy")`).
            label: "PutDomainPermissionsPolicy, policyRevision (PolicyRevision)",
            method: "PUT",
            uri: "/v1/domain/permissions/policy".to_string(),
            body: Some(json!({
                "domain": "ok-domain",
                "policyRevision": spaced,
                "policyDocument": document,
            })),
            value: spaced.to_string(),
            member: "policyRevision",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            label: "PutRepositoryPermissionsPolicy, policyRevision (PolicyRevision)",
            method: "PUT",
            uri: "/v1/repository/permissions/policy?domain=ok-domain&repository=ok-repo"
                .to_string(),
            body: Some(json!({ "policyRevision": spaced, "policyDocument": document })),
            value: spaced.to_string(),
            member: "policyRevision",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            label: "TagResource, resourceArn (Arn)",
            method: "POST",
            uri: "/v1/tag?resourceArn=rev%20one".to_string(),
            body: Some(json!({ "tags": [{ "key": "k", "value": "v" }] })),
            value: spaced.to_string(),
            member: "resourceArn",
            expression: WHITESPACE_COMPLEMENT,
        },
        Case {
            // The same `^\S+$`, at the one member of this model that names a coordinate.
            label: "GetPackageVersionAsset, packageVersionRevision (PackageVersionRevision)",
            method: "GET",
            uri: "/v1/package/version/asset?domain=ok-domain&repository=ok-repo&format=npm\
                  &package=pkg&version=1.0.0&asset=pkg.tgz&revision=rev%20one"
                .to_string(),
            value: spaced.to_string(),
            body: None,
            member: "packageVersionRevision",
            expression: WRITTEN_OUT_COMPLEMENT,
        },
        Case {
            label: "DescribePackage, namespace (PackageNamespace)",
            method: "GET",
            uri: "/v1/package?domain=ok-domain&repository=ok-repo&format=maven&package=pkg\
                  &namespace=rev%20one"
                .to_string(),
            body: None,
            value: spaced.to_string(),
            member: "namespace",
            expression: WRITTEN_OUT_COORDINATE,
        },
        Case {
            // The package-name input, which a clause names as this service publishes it.
            label: "DescribePackage, package (PackageName)",
            method: "GET",
            uri: "/v1/package?domain=ok-domain&repository=ok-repo&format=npm\
                  &package=rev%20one"
                .to_string(),
            body: None,
            value: spaced.to_string(),
            member: "packageName",
            expression: WRITTEN_OUT_COORDINATE,
        },
        Case {
            // The same abbreviation, at a member that names no coordinate: a control
            // character is outside `[\P{C}\s]+` while whitespace is inside it.
            label: "PutDomainPermissionsPolicy, policyDocument (PolicyDocument)",
            method: "PUT",
            uri: "/v1/domain/permissions/policy".to_string(),
            body: Some(json!({ "domain": "ok-domain", "policyDocument": "a\u{1}b" })),
            value: "a\u{1}b".to_string(),
            member: "policyDocument",
            expression: POLICY_DOCUMENT,
        },
        Case {
            label: "DescribeDomain, domain (DomainName)",
            method: "GET",
            uri: "/v1/domain?domain=OK".to_string(),
            body: None,
            value: "OK".to_string(),
            member: "domain",
            expression: DOMAIN_NAME,
        },
    ];

    for case in &cases {
        let answer = call(&router, case.method, &case.uri, case.body.clone()).await;
        let label = case.label;
        assert_eq!(
            (answer.status, answer.code()),
            (INVALID.0, INVALID.1.to_string()),
            "case {label:?}: expected {INVALID:?}, got {} {:?} ({:?})",
            answer.status,
            answer.code(),
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected(case),
            "case {label:?}: expected {:?}, got {:?}",
            expected(case),
            answer.message()
        );
    }
}

/// A value INSIDE the same expression is admitted, whichever way the clause would have
/// advertised it: the advertised text is wording, never a check.
#[tokio::test]
async fn a_value_inside_the_expression_is_not_refused_for_it() {
    let router = emulator();
    let created = create_domain(&router, "ok-domain", None).await;
    assert_eq!(
        created.status, 200,
        "setup: the domain must be created, got {created:?}"
    );

    // A revision with no whitespace clears `^\S+$`, and a namespace with none clears
    // `^[^#/\s]+$`: both reach the handler and are answered for the resource they name.
    for (label, uri) in [
        (
            "packageVersionRevision inside its expression",
            "/v1/package/version/asset?domain=ok-domain&repository=ok-repo&format=npm\
             &package=pkg&version=1.0.0&asset=pkg.tgz&revision=rev-one",
        ),
        (
            "namespace inside its expression",
            "/v1/package?domain=ok-domain&repository=ok-repo&format=maven&package=pkg\
             &namespace=com.example",
        ),
    ] {
        let answer = call(&router, "GET", uri, None).await;
        assert_ne!(
            (answer.status, answer.code()),
            (INVALID.0, INVALID.1.to_string()),
            "case {label:?}: a value inside the expression is no constraint failure, got \
             {answer:?}"
        );
    }
}
