// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `CreateWorkloadIdentityProvider` leaves behind, and how the surface answers a
//! request addressing the provider it did not create, end to end over the awsQuery wire.
//!
//! The rule under test: a create the service refuses persists no provider, so the ARN that
//! create would have minted names nothing — and every operation addressing a provider by ARN
//! refuses it `NoSuchEntity` (HTTP 404,
//! `smithy_query(query="operation", operation="GetWorkloadIdentityProvider")` ->
//! `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`) with IAM's absent-entity
//! sentence `The Workload Identity Provider with name <name> cannot be found.`, whose single
//! variable part is the provider NAME read off the resource part of the ARN the request carried
//! rather than the ARN itself. The refusal also leaves the collection as it was: the name the
//! refused create asked for is still free, the provider that made the create collide keeps its
//! identity and its trust domain, and the collection's listing reports exactly the providers it
//! holds.
//!
//! The suite is a TABLE whose rows differ along what that rule generalises over: WHY the create
//! was refused (a trust domain another provider of the collection already roots its identifiers
//! at, each side of the `Scheme`/`WorkloadIdentityDomain` pair, and a tag list the surface will
//! not take), which code and status that refusal carries, and the shape of the name the request
//! asked for (the shortest `workloadIdentityProviderNameType` admits, a plain one, the
//! punctuation its pattern allows, and the longest) — so no single request is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one `InMemoryEngine`,
//! exactly as the production router does, so what is under test is the HTTP behaviour (status,
//! awsQuery error code, `Error.Message`) over a provider that really was persisted and a create
//! that really was refused. The awsQuery harness (`call`, `element`, `elements`, `error_code`,
//! `param`, `borrowed`) is the one `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs`
//! own and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// The code and status `NoSuchEntityException` carries
/// (`awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// The code and status `EntityAlreadyExistsException` carries
/// (`awsQueryError {code: EntityAlreadyExists, httpResponseCode: 409}`).
const ALREADY_EXISTS_CODE: &str = "EntityAlreadyExists";
const ALREADY_EXISTS_STATUS: u16 = 409;

/// The code and status `InvalidInputException` carries
/// (`awsQueryError {code: InvalidInput, httpResponseCode: 400}`).
const INVALID_INPUT_CODE: &str = "InvalidInput";
const INVALID_INPUT_STATUS: u16 = 400;

/// The code and status IAM refuses a value it will not accept with, where the model states the
/// rule in a member's prose rather than as an error shape.
const VALUE_REFUSAL_CODE: &str = "ValidationError";
const VALUE_REFUSAL_STATUS: u16 = 400;

/// The operations that address a provider by its ARN, and so answer an ARN naming nothing with
/// the same refusal.
const BY_ARN: &[&str] = &[
    "GetWorkloadIdentityProvider",
    "DeleteWorkloadIdentityProvider",
];

/// The provider the account does hold, which is what makes the trust-domain rows collide.
const HOLDER: &str = "Holder";
/// The trust domain [`HOLDER`] roots its identifiers at.
const HOLDER_DOMAIN: &str = "holder.example.com";

/// The ARN a provider named `name` in `collection` carries.
fn provider_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// The sentence IAM refuses a request addressing the absent provider `name` with.
fn expected_sentence(name: &str) -> String {
    format!("The Workload Identity Provider with name {name} cannot be found.")
}

/// One `CreateWorkloadIdentityProvider` the service refuses, and the refusal it carries.
struct RefusedCreate {
    /// What the row exercises, named in every assertion.
    case: &'static str,
    /// `ProviderName`: the name the refused create asked for, whose ARN is read back after.
    name: String,
    /// `Scheme`, one of the values `workloadIdentityProviderSchemeType` declares (NONE |
    /// SPIFFE).
    scheme: &'static str,
    /// `WorkloadIdentityDomain`, or `None` for a request carrying none.
    domain: Option<String>,
    /// A `Tags` entry's key the request carries, or `None` for a request carrying no tags.
    tag_key: Option<&'static str>,
    /// The awsQuery error code and HTTP status the create is refused with.
    code: &'static str,
    status: u16,
}

/// Call `CreateWorkloadIdentityProvider` with the members a row carries.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    scheme: &str,
    domain: Option<&str>,
    tag_key: Option<&str>,
) -> (u16, String) {
    let mut params = vec![param("ProviderName", name), param("Scheme", scheme)];
    if let Some(domain) = domain {
        params.push(param("WorkloadIdentityDomain", domain));
    }
    if let Some(key) = tag_key {
        params.push(param("Tags.member.1.Key", key));
        params.push(param("Tags.member.1.Value", "eng"));
    }
    call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

/// Read a provider by the ARN `arn`.
async fn get(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    call(
        router,
        "GetWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

/// RULE: a refused create persists nothing, so every operation addressing the ARN it would have
/// minted is refused `NoSuchEntity` (HTTP 404) with `The Workload Identity Provider with name
/// <name> cannot be found.` — the name taken from the resource part of the ARN the request
/// carried, and nothing else of that ARN.
#[tokio::test]
async fn a_provider_a_refused_create_never_made_is_refused_by_its_name() {
    let router = router();
    let (status, body) = create(&router, HOLDER, "SPIFFE", Some(HOLDER_DOMAIN), None).await;
    assert_eq!(
        status, 200,
        "the holding provider must be created, got {status} with body {body}"
    );

    // The rows span why a create is refused and the name shapes
    // `workloadIdentityProviderNameType` admits (@length 1..128, pattern `^[A-Za-z0-9_.-]+$`):
    // the shortest, a plain one, every punctuation character the pattern allows, and the
    // longest.
    let rows = [
        RefusedCreate {
            case: "a trust domain the collection already roots a provider at",
            name: "Rival".to_string(),
            scheme: "SPIFFE",
            domain: Some(HOLDER_DOMAIN.to_string()),
            tag_key: None,
            code: ALREADY_EXISTS_CODE,
            status: ALREADY_EXISTS_STATUS,
        },
        RefusedCreate {
            case: "a taken trust domain asked for under the shortest name",
            name: "a".to_string(),
            scheme: "SPIFFE",
            domain: Some(HOLDER_DOMAIN.to_string()),
            tag_key: None,
            code: ALREADY_EXISTS_CODE,
            status: ALREADY_EXISTS_STATUS,
        },
        RefusedCreate {
            case: "a taken trust domain asked for under the longest name",
            name: "L".repeat(128),
            scheme: "SPIFFE",
            domain: Some(HOLDER_DOMAIN.to_string()),
            tag_key: None,
            code: ALREADY_EXISTS_CODE,
            status: ALREADY_EXISTS_STATUS,
        },
        RefusedCreate {
            case: "SPIFFE carrying no trust domain at all",
            name: "deep.named_provider-9".to_string(),
            scheme: "SPIFFE",
            domain: None,
            tag_key: None,
            code: VALUE_REFUSAL_CODE,
            status: VALUE_REFUSAL_STATUS,
        },
        RefusedCreate {
            case: "NONE carrying a trust domain nothing claims",
            name: "SchemeNone".to_string(),
            scheme: "NONE",
            domain: Some("unclaimed.example.org".to_string()),
            tag_key: None,
            code: VALUE_REFUSAL_CODE,
            status: VALUE_REFUSAL_STATUS,
        },
        RefusedCreate {
            case: "a tag key carrying the prefix AWS reserves",
            name: "Tagged".to_string(),
            scheme: "SPIFFE",
            domain: Some("tagged.example.net".to_string()),
            tag_key: Some("aws:team"),
            code: INVALID_INPUT_CODE,
            status: INVALID_INPUT_STATUS,
        },
    ];

    for row in &rows {
        let (status, body) = create(
            &router,
            &row.name,
            row.scheme,
            row.domain.as_deref(),
            row.tag_key,
        )
        .await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected the create to be refused HTTP {}, got {status} with body {body}",
            row.case, row.status
        );
        assert_eq!(
            error_code(&body),
            row.code,
            "case {:?}: expected the code {:?}, got {:?}",
            row.case,
            row.code,
            error_code(&body)
        );

        // The provider the refused create asked for was never made, so the ARN it would have
        // carried names nothing: each operation addressing it refuses by that provider's NAME.
        let arn = provider_arn(account_id(), &row.name);
        let expected = expected_sentence(&row.name);
        for action in BY_ARN {
            let params = vec![param("WorkloadIdentityProviderArn", &arn)];
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, NO_SUCH_ENTITY_STATUS,
                "case {:?} on {action}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with \
                 body {body}",
                row.case
            );
            assert_eq!(
                error_code(&body),
                NO_SUCH_ENTITY_CODE,
                "case {:?} on {action}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {:?} with \
                 body {body}",
                row.case,
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                expected,
                "case {:?} on {action}: expected the sentence {expected:?}, got {:?}",
                row.case,
                element(&body, "Message")
            );
        }
    }
}

/// RULE: a refused create changes nothing a later caller sees — the name it asked for is still
/// free, the provider it collided with keeps its identity and its trust domain, and the
/// collection's listing reports exactly the providers it holds.
#[tokio::test]
async fn a_refused_create_leaves_the_collection_as_it_was() {
    let router = router();
    let (status, body) = create(&router, HOLDER, "SPIFFE", Some(HOLDER_DOMAIN), None).await;
    assert_eq!(
        status, 200,
        "the holding provider must be created, got {status} with body {body}"
    );
    let holder_id = element(&body, "ProviderId");

    // Every row asks for a name nothing holds, is refused, and then asks for that SAME name
    // against a trust domain nothing claims: the name was left free, so the second create is
    // served and the provider it makes carries the domain it asked for.
    let rows = [
        (
            "a name refused for a taken trust domain",
            "Rival".to_string(),
            "SPIFFE",
            Some(HOLDER_DOMAIN.to_string()),
            None,
        ),
        (
            "a name refused for a scheme carrying no domain",
            "deep.named_provider-9".to_string(),
            "SPIFFE",
            None,
            None,
        ),
        (
            "a name refused for a tag key AWS reserves",
            "Tagged".to_string(),
            "SPIFFE",
            Some("tagged.example.net".to_string()),
            Some("aws:team"),
        ),
    ];

    let mut held: Vec<String> = vec![HOLDER.to_string()];
    for (index, (case, name, scheme, domain, tag_key)) in rows.iter().enumerate() {
        let (status, body) = create(&router, name, scheme, domain.as_deref(), *tag_key).await;
        assert_ne!(
            status, 200,
            "case {case:?}: the first create must be refused, got {status} with body {body}"
        );

        let free_domain = format!("free-{index}.example.com");
        let (status, body) = create(&router, name, "SPIFFE", Some(&free_domain), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the refused name to still be free, got {status} with body \
             {body}"
        );
        held.push(name.clone());

        // Read the provider back: a create is only served if what it created is served too.
        let arn = provider_arn(account_id(), name);
        let (status, read) = get(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created provider to be read back, got {status} with \
             body {read}"
        );
        assert_eq!(
            element(&read, "ProviderName"),
            *name,
            "case {case:?}: expected the provider to be named {name:?}, got {read}"
        );
        assert_eq!(
            element(&read, "WorkloadIdentityDomain"),
            free_domain,
            "case {case:?}: expected the trust domain {free_domain:?}, got {read}"
        );
    }

    // The provider the refused creates collided with is untouched: same id, same trust domain.
    let (status, read) = get(&router, &provider_arn(account_id(), HOLDER)).await;
    assert_eq!(
        status, 200,
        "expected the holding provider to survive every refused create, got {status}: {read}"
    );
    assert_eq!(
        element(&read, "ProviderId"),
        holder_id,
        "expected the holding provider to keep the id {holder_id:?}, got {read}"
    );
    assert_eq!(
        element(&read, "WorkloadIdentityDomain"),
        HOLDER_DOMAIN,
        "expected the holding provider to keep the trust domain {HOLDER_DOMAIN:?}, got {read}"
    );

    // The collection holds the provider it started with and each name a refusal left free, and
    // nothing a refused create asked for beyond them.
    let (status, listing) = call(&router, "ListWorkloadIdentityProviders", &[]).await;
    assert_eq!(
        status, 200,
        "expected the listing to be served, got {status} with body {listing}"
    );
    let mut reported = elements(&listing, "ProviderName");
    reported.sort();
    let mut expected = held;
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected the collection to hold {expected:?}, got {reported:?} from {listing}"
    );
}
