// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE the workload identity provider surface refuses a request addressing a provider
//! nothing is held under with, end to end over the awsQuery wire.
//!
//! The rule under test: IAM states an absent entity as `The <Entity> with name <name> cannot be
//! found.` — the entity's own resource name, spaced and in title case (`Workload Identity
//! Provider`), then the NAME of the resource the request addressed and a closing period — so a
//! refusal addressed by ARN carries the name read off that ARN's resource part and nothing else
//! of the ARN, the way the sibling template surface and IAM's classic surfaces word theirs
//! (`The role with name … cannot be found.`).
//!
//! Each suite is a TABLE whose rows differ along what that rule generalises over: how the ARN
//! fails to name a held provider (a name nothing is held under, another collection's ARN, the
//! held name in another letter case, a provider that was deleted, another resource type's ARN)
//! and the shape of the name it carries (the shortest the name member admits, a plain one, the
//! punctuation its pattern allows, and the longest), so no single request is the specification
//! and the sentence is read off the request rather than off one recorded value.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one `InMemoryEngine`,
//! exactly as the production router does, so what is under test is the HTTP behaviour (status,
//! awsQuery error code, `Error.Message`) of a provider that really was persisted and really was
//! deleted. The awsQuery harness (`call`, `element`, `error_code`, `param`, `borrowed`) is the
//! one `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every suite in
//! this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The awsQuery error code and status `NoSuchEntityException` carries
/// (`smithy_query(query="operation", operation="GetWorkloadIdentityProvider")` ->
/// `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// The operations that address a provider by its ARN and so refuse an absent one with this
/// sentence.
const BY_ARN: &[&str] = &[
    "GetWorkloadIdentityProvider",
    "DeleteWorkloadIdentityProvider",
];

/// The ARN a provider named `name` in `collection` carries.
fn provider_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// The sentence IAM refuses a request addressing the absent provider `name` with.
fn expected_sentence(name: &str) -> String {
    format!("The Workload Identity Provider with name {name} cannot be found.")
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
        "case {case:?}: the fixture provider must be created, got {status} with body {body}"
    );
}

/// Assert `status`/`body` is the `NoSuchEntity` refusal naming the absent provider `name`.
fn assert_absent(case: &str, action: &str, status: u16, body: &str, name: &str) {
    assert_eq!(
        status, NO_SUCH_ENTITY_STATUS,
        "case {case:?} on {action}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_code(body),
        NO_SUCH_ENTITY_CODE,
        "case {case:?} on {action}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
    );
    let expected = expected_sentence(name);
    assert_eq!(
        element(body, "Message"),
        expected,
        "case {case:?} on {action}: expected the sentence {expected:?}, got {body}"
    );
}

/// RULE: a request addressing an ARN the collection holds no provider under is refused
/// `NoSuchEntity` (HTTP 404) with `The Workload Identity Provider with name <name> cannot be
/// found.`, the name taken from the resource part of the ARN the request carried and nothing
/// else of it.
#[tokio::test]
async fn an_absent_provider_is_refused_by_the_name_the_arn_addresses() {
    let router = router();
    let held = "HeldProvider";
    create_provider(&router, "the held provider", held, "held.example.com").await;

    // A provider that really was created and really was deleted: its ARN names nothing from
    // then on, which is the row the read-after-delete leg exercises.
    let deleted = "DeletedProvider";
    create_provider(&router, "the provider to delete", deleted, "deleted.example.com").await;
    let params = vec![param(
        "WorkloadIdentityProviderArn",
        &provider_arn(account_id(), deleted),
    )];
    let (status, body) = call(
        &router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "the provider must be deleted first, got {status} with body {body}"
    );

    // Rows: how an ARN fails to name a held provider, and the name shapes
    // `workloadIdentityProviderNameType` (@length 1..128, pattern `^[A-Za-z0-9_.-]+$`) admits —
    // the shortest, a plain one, every punctuation character the pattern allows, and the
    // longest.
    let rows = [
        ("a name nothing is held under", "NothingHere".to_string()),
        ("the held name in another collection", held.to_string()),
        ("the held name in another case", held.to_lowercase()),
        ("a provider that was deleted", deleted.to_string()),
        ("the shortest name the member admits", "a".to_string()),
        (
            "the punctuation the name pattern admits",
            "deep.named_provider-9".to_string(),
        ),
        ("the longest name the member admits", "L".repeat(128)),
    ];
    for (case, name) in &rows {
        // The collection segment differs on the row that reads another collection's ARN, which
        // is what shows the sentence carries the NAME and nothing of the collection.
        let collection = if *case == "the held name in another collection" {
            "o-a1b2c3d4e5"
        } else {
            account_id()
        };
        let arn = provider_arn(collection, name);
        for action in BY_ARN {
            let params = vec![param("WorkloadIdentityProviderArn", &arn)];
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_absent(case, action, status, &body, name);
        }
    }

    // The provider the collection does hold survived every refusal, so the rows above were
    // refused for naming nothing rather than because nothing is served.
    let params = vec![param(
        "WorkloadIdentityProviderArn",
        &provider_arn(account_id(), held),
    )];
    let (status, body) = call(
        &router,
        "GetWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the held provider to survive every refused request, got {status}: {body}"
    );
}

/// RULE: the same sentence wherever a provider is addressed by ARN — an ARN naming another IAM
/// resource type holds no workload identity provider either, and the refusal still states the
/// NAME that ARN addresses.
#[tokio::test]
async fn an_arn_of_another_resource_type_is_refused_by_its_own_leaf() {
    let router = router();
    let held = "Issuer";
    create_provider(&router, "the held provider", held, "issuer.example.com").await;

    // Rows: ARNs of other IAM resource types carrying the held name, a name nothing holds, and
    // a value with no resource part at all — which is its own leaf, so the refusal states the
    // value the request addressed rather than nothing.
    let rows = [
        (
            "another resource type with the held name",
            format!("arn:aws:iam::{}:saml-provider/{held}", account_id()),
            held.to_string(),
        ),
        (
            "another resource type with another name",
            format!("arn:aws:iam::{}:oidc-provider/example.com", account_id()),
            "example.com".to_string(),
        ),
        (
            "a value with no resource part",
            "arn:aws:iam::000000000000:workload-identity-provider".to_string(),
            "arn:aws:iam::000000000000:workload-identity-provider".to_string(),
        ),
    ];
    for (case, arn, name) in &rows {
        for action in BY_ARN {
            let params = vec![param("WorkloadIdentityProviderArn", arn)];
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_absent(case, action, status, &body, name);
        }
    }
}

/// RULE: the sentence belongs to the ENTITY, not to one operation — a create that REFERENCES a
/// provider nothing is held under is refused with the same `NoSuchEntity` sentence naming the
/// provider the reference addressed.
#[tokio::test]
async fn a_template_referencing_an_absent_provider_is_refused_by_that_providers_name() {
    let router = router();
    create_provider(&router, "the held provider", "Issuer", "issuer.example.com").await;

    // Rows: the referenced provider names nothing is held under — a plain name, the punctuation
    // the name pattern allows, and the longest name the member admits.
    let rows = [
        ("a name nothing is held under", "NoIssuer".to_string()),
        (
            "the punctuation the name pattern admits",
            "absent.named_provider-1".to_string(),
        ),
        ("the longest name the member admits", "L".repeat(128)),
    ];
    for (index, (case, name)) in rows.iter().enumerate() {
        let arn = provider_arn(account_id(), name);
        let params = vec![
            param("Name", &format!("Template{index}")),
            param("WorkloadIdentityProviderArn", &arn),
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
        assert_absent(
            case,
            "CreateWorkloadIdentityTemplate",
            status,
            &body,
            name,
        );
    }
}
