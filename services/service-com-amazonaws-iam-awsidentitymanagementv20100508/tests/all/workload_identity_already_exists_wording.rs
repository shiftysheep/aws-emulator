// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE the workload identity surface refuses a create of something that already
//! exists with, end to end over the awsQuery wire.
//!
//! The rule under test: IAM opens an `EntityAlreadyExists` refusal with the entity's own
//! resource name — spaced and in title case, `Workload Identity Provider` and `Workload
//! Identity Template`, never a bare `Provider` and never the unspaced API type token — then
//! names the attribute that collided and closes on the value the request supplied, as
//! `<Entity> with <attribute> <value> already exists.`
//!
//! Each suite is a TABLE whose rows differ along what that rule generalises over: which
//! attribute collided (a provider's name, a provider's trust domain, a template's name) and the
//! shape of the value it carries (the shortest the member admits, a long one, several label
//! depths, and the punctuation each name pattern allows), so no single request is the
//! specification and the sentence is read off the request rather than off one recorded value.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Error.Message`) of resources that were PERSISTED.
//! The awsQuery harness (`call`, `element`, `error_code`, `param`, `borrowed`) is the one
//! `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every suite in this
//! crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The awsQuery error code and status `EntityAlreadyExistsException` carries
/// (`smithy_query(query="operation", operation="CreateWorkloadIdentityProvider")` ->
/// `awsQueryError {code: EntityAlreadyExists, httpResponseCode: 409}`).
const ALREADY_EXISTS_CODE: &str = "EntityAlreadyExists";
const ALREADY_EXISTS_STATUS: u16 = 409;

/// Assert `body` is the refusal of `case` with the fixed `expected` sentence.
fn assert_refused(case: &str, status: u16, body: &str, expected: &str) {
    assert_eq!(
        status, ALREADY_EXISTS_STATUS,
        "case {case:?}: expected HTTP {ALREADY_EXISTS_STATUS}, got {status} with body {body}"
    );
    assert_eq!(
        error_code(body),
        ALREADY_EXISTS_CODE,
        "case {case:?}: expected the code {ALREADY_EXISTS_CODE:?}, got {body}"
    );
    assert_eq!(
        element(body, "Message"),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {body}"
    );
}

/// Create a `SPIFFE` provider named `name` claiming `domain`, asserting it is served.
async fn create_provider(router: &MultiServiceRouter, case: &str, name: &str, domain: &str) {
    let params = vec![
        param("ProviderName", name),
        param("Scheme", "SPIFFE"),
        param("WorkloadIdentityDomain", domain),
    ];
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held provider must be created, got {status} with body {body}"
    );
}

/// RULE: the name conflict of a provider is refused `<Workload Identity Provider> with name
/// <ProviderName> already exists.`, the name taken verbatim from the request.
#[tokio::test]
async fn a_provider_name_conflict_names_the_provider_entity() {
    let router = router();
    // `ProviderName` targets `workloadIdentityProviderNameType` (@length 1..128, pattern
    // `^[A-Za-z0-9_.-]+$`): the rows span the shortest name the member admits, a plain one,
    // every punctuation character the pattern allows, and the longest.
    let longest = "L".repeat(128);
    let names: Vec<String> = vec![
        "a".to_string(),
        "PaymentsProd".to_string(),
        "deep.named_provider-9".to_string(),
        longest,
    ];
    for (index, name) in names.iter().enumerate() {
        create_provider(&router, name, name, &format!("held-{index}.example.com")).await;

        // The second create carries the SAME name and a domain nothing claims, so the name is
        // the only thing that collides.
        let again = vec![
            param("ProviderName", name),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", &format!("free-{index}.example.net")),
        ];
        let (status, refused) =
            call(&router, "CreateWorkloadIdentityProvider", &borrowed(&again)).await;
        assert_refused(
            name,
            status,
            &refused,
            &format!("Workload Identity Provider with name {name} already exists."),
        );
    }
}

/// RULE: the trust-domain conflict of a provider is refused `<Workload Identity Provider> with
/// workload identity domain <WorkloadIdentityDomain> already exists.`, the domain taken
/// verbatim from the request.
#[tokio::test]
async fn a_provider_domain_conflict_names_the_provider_entity() {
    let router = router();
    // `WorkloadIdentityDomain` targets `WorkloadIdentityDomainType` (@length 1..64, pattern
    // `^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?){0,31}$`):
    // the rows span one label, two, several, a label carrying digits and hyphens, and a domain
    // of the greatest length the member admits (52 + ".example.com" = 64 characters).
    let longest = format!("{}.example.com", "d".repeat(52));
    let domains: Vec<String> = vec![
        "a".to_string(),
        "example".to_string(),
        "payments.example.com".to_string(),
        "a.b.c.d.prod-9.example.org".to_string(),
        longest,
    ];
    for (index, domain) in domains.iter().enumerate() {
        let holder = format!("Holder{index}");
        create_provider(&router, domain, &holder, domain).await;

        // The second create carries a name nothing holds, so the domain is the only thing that
        // collides.
        let claiming = vec![
            param("ProviderName", &format!("Rival{index}")),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", domain),
        ];
        let (status, refused) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&claiming),
        )
        .await;
        assert_refused(
            domain,
            status,
            &refused,
            &format!(
                "Workload Identity Provider with workload identity domain {domain} already \
                 exists."
            ),
        );
    }
}

/// RULE: the same sentence over the sibling entity of this surface — a template's name conflict
/// is refused `<Workload Identity Template> with name <Name> already exists.`
#[tokio::test]
async fn a_template_name_conflict_names_the_template_entity() {
    let router = router();
    create_provider(&router, "the template's provider", "Issuer", "issuer.example.com").await;
    let provider = format!(
        "arn:aws:iam::{}:workload-identity-provider/Issuer",
        account_id()
    );

    // `Name` targets `WorkloadIdentityTemplateNameType` (@length 1..128, pattern
    // `^[A-Za-z0-9_-]+$`): the rows span the shortest name the member admits, a plain one, the
    // punctuation the pattern allows, and the longest.
    let longest = "T".repeat(128);
    let names: Vec<String> = vec![
        "a".to_string(),
        "PaymentsFleet".to_string(),
        "nested_prefix-3".to_string(),
        longest,
    ];
    for name in &names {
        let params = vec![
            param("Name", name),
            param("WorkloadIdentityProviderArn", &provider),
            param(
                "PathPattern",
                "{aws:WorkloadAttestation/aws/ec2/InstanceId}",
            ),
        ];
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityTemplate",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: the held template must be created, got {status} with body {body}"
        );

        let (status, refused) = call(
            &router,
            "CreateWorkloadIdentityTemplate",
            &borrowed(&params),
        )
        .await;
        assert_refused(
            name,
            status,
            &refused,
            &format!("Workload Identity Template with name {name} already exists."),
        );
    }
}
