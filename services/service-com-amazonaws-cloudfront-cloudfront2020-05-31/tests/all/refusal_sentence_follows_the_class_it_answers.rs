// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a CloudFront refusal carries, for the two classes whose status and code say
//! nothing on their own, end to end over HTTP.
//!
//! Two rules are under test, one per section:
//!
//! 1. **A call that would leave a distribution carrying an alternate domain name no certificate
//!    attached to it validates authorization over is refused with the service's one
//!    alternate-domain-name requirements sentence, whole and fixed** — whether the configuration
//!    arrives as a DOCUMENT (`CreateDistribution`, `UpdateDistribution`, which model
//!    `InvalidViewerCertificate`) or as the ONE name an association adds (`AssociateAlias`, whose
//!    model declares `AccessDenied` 403, `IllegalUpdate` 400, `InvalidArgument` 400,
//!    `NoSuchDistribution` 404 and `TooManyDistributionCNAMEs` 400 and no certificate error, so
//!    the requirement arrives under its argument error:
//!    `smithy_query(query="operation",operation="AssociateAlias,CreateDistribution,\
//!    UpdateDistribution",model_path="services/\
//!    service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/\
//!    com-amazonaws-cloudfront-cloudfront2020-05-31.json")`). The sentence is fixed text in full:
//!    neither the name submitted nor the target addressed reaches any part of it, so the three
//!    paths state one identical string.
//!
//! 2. **A route addressed by a public key `Id` reports the identifier it cannot READ for a value
//!    written in a form this service issues ANOTHER kind's identifier in, and the key that is
//!    ABSENT for every other value the store holds no key under.** `GetPublicKey`,
//!    `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey` take an `Id` that is a plain
//!    `string` `@httpLabel` with no `@pattern` and no `@length` and model `AccessDenied` (403) and
//!    `NoSuchPublicKey` (404) and no argument error at all, so ONE code and ONE status cover two
//!    conditions and the MESSAGE is the whole of what tells them apart. A public key is issued its
//!    identifier under a namespace letter of its own over a body of the issued width; the UUID this
//!    service's other mint keys its key groups and its policy kinds by is a fully specified form of
//!    its own, so a value written in it was written as an identifier issued for one of THOSE kinds
//!    and never as a key's — whichever record of that mint, if any, this account holds under it.
//!
//! The rows span what each rule generalises over: for the first, the PATH the configuration
//! arrives by (the association, the create, the update) and the FORM of the name (a subdomain, a
//! deeper name, a wildcard and a zone apex), with the certificate statement that serves no name
//! stated explicitly and left out; for the second, the KIND the submitted identifier was really
//! issued for (a key group this account minted here, a cache policy AWS publishes to every
//! account, and a UUID nobody was ever issued), each driven through all four operations addressed
//! by a public key `Id`, with the boundary either side of the form — a value written as a public
//! key's own identifier that was never minted, and a value of no mint of this service at all,
//! which are the key store's to answer for.
//!
//! Every refusal is followed by a read-back, since a refusal writes nothing and a reporting call
//! changes nothing a later caller sees. The wire harness and the create helpers are the crate's
//! own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ISSUED_ENTITY_ID_LEN, MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::alias_association::{associate_alias, config_xml, created_distribution, read_back_aliases};
use crate::cache_policy_lifecycle::get_policy as get_cache_policy;
use crate::distribution_lifecycle::{
    call, create_distribution, emulator, is_minted_uuid, update_distribution, Answer, API_VERSION,
    CUSTOM_VIEWER_CERTIFICATE,
};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The alternate-domain-name requirements, written out as the service emits them rather than read
/// off the crate under test: the WORDING is what these rows are held to, and the whole of it is
/// fixed text.
const CERTIFICATE_REQUIREMENTS: &str = "To add an alternate domain name (CNAME) to a CloudFront \
     distribution, you must attach a trusted certificate that validates your authorization \
     to use the domain name. For more details, see: \
     https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements";

/// The sentence a public key route reports an identifier it cannot READ with, written out for the
/// same reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The sentence the same code carries for an `Id` the account simply holds no key under.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The caller reference and name every record these sections stand up is created under.
const REFERENCE: &str = "refusal-sentence-class";

/// Every form of alternate domain name the first section is read over: a name one label under a
/// zone, a deeper name, a wildcard ("if you provide *.example.com as input", from the alias
/// surface's own documentation) and a zone apex.
const ALIAS_FORMS: [(&str, &str); 4] = [
    ("one-label-deep", "cdn.example.com"),
    ("deeper-name", "assets.eu.example.net"),
    ("wildcard", "*.wild.example.org"),
    ("zone-apex", "example.io"),
];

/// Every certificate statement that serves NO alternate domain name: CloudFront's own stated
/// explicitly, and the element left out altogether, which names that same default certificate.
const CERTIFICATES_THAT_SERVE_NO_NAME: [(&str, &str); 2] = [
    (
        "default-certificate-stated",
        "<ViewerCertificate><CloudFrontDefaultCertificate>true\
         </CloudFrontDefaultCertificate></ViewerCertificate>",
    ),
    ("no-certificate-element", ""),
];

/// Assert `answer` is a 400 carrying `code` and the requirements in full, with nothing of `alias`
/// in it.
fn assert_requirements(answer: &Answer, case: &str, alias: &str, code: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case} ({alias:?}): expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case} ({alias:?}): expected {code}, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, CERTIFICATE_REQUIREMENTS,
        "case {case} ({alias:?}): expected {CERTIFICATE_REQUIREMENTS:?}, got {message:?}"
    );
    assert!(
        !message.to_lowercase().contains(&alias.to_lowercase()),
        "case {case}: the sentence is fixed text, so the refusal must not echo {alias:?}, got \
         {message:?}"
    );
}

/// RULE 1: every path that would leave a distribution carrying an alternate domain name its
/// certificate cannot serve states the SAME requirements — the association under the one argument
/// error its model declares, the create and the update under the certificate error theirs declare.
#[tokio::test]
async fn every_path_that_would_store_an_unserved_alias_states_the_requirements() {
    let router = emulator();

    for (certificate_case, certificate) in CERTIFICATES_THAT_SERVE_NO_NAME {
        for (form_case, alias) in ALIAS_FORMS {
            let case = format!("{certificate_case}/{form_case}");

            // The association: the name arrives as the one value the call adds to the target.
            let reference = format!("{REFERENCE}-{certificate_case}-{form_case}");
            let target = created_distribution(&router, &case, &reference, &[], certificate).await;
            let associated = associate_alias(&router, &target, alias).await;
            assert_requirements(&associated, &format!("{case}/association"), alias, "InvalidArgument");
            let declared = read_back_aliases(&router, &case, &target).await;
            assert!(
                declared.is_empty(),
                "case {case}: a refused association writes nothing, got {declared:?}"
            );

            // The create: the same name arrives inside the configuration document.
            let created = create_distribution(
                &router,
                &config_xml(&format!("{reference}-created"), &[alias], certificate),
            )
            .await;
            assert_requirements(
                &created,
                &format!("{case}/create"),
                alias,
                "InvalidViewerCertificate",
            );

            // The update: the name is added to a configuration the store already holds.
            let updated = update_distribution(
                &router,
                &target,
                &config_xml(&reference, &[alias], certificate),
                Some(read_etag(&router, &case, &target).await.as_str()),
            )
            .await;
            assert_requirements(
                &updated,
                &format!("{case}/update"),
                alias,
                "InvalidViewerCertificate",
            );
            let after = read_back_aliases(&router, &case, &target).await;
            assert!(
                after.is_empty(),
                "case {case}: a refused update writes nothing, got {after:?}"
            );

            // The three sentences are one string, which is what makes the requirement a property
            // of the configuration rather than of the path the configuration arrived by.
            let sentences: Vec<&str> = [&associated, &created, &updated]
                .into_iter()
                .map(|answer| answer.root().find_text("Message").unwrap_or_default())
                .collect();
            assert!(
                sentences.windows(2).all(|pair| pair[0] == pair[1]),
                "case {case}: expected one sentence from all three paths, got {sentences:?}"
            );
        }
    }
}

/// The CONTROL for the rows above: a target that names a custom certificate takes every one of
/// those same names, so each refusal was earned by the certificate the target carries rather than
/// by the form of the name.
#[tokio::test]
async fn a_target_naming_a_custom_certificate_takes_the_same_names() {
    let router = emulator();

    for (form_case, alias) in ALIAS_FORMS {
        let target = created_distribution(
            &router,
            form_case,
            &format!("{REFERENCE}-served-{form_case}"),
            &[],
            CUSTOM_VIEWER_CERTIFICATE,
        )
        .await;
        let answer = associate_alias(&router, &target, alias).await;
        assert_eq!(
            answer.status, 200,
            "case {form_case} ({alias:?}): expected HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
        let declared = read_back_aliases(&router, form_case, &target).await;
        assert_eq!(
            declared,
            vec![alias.to_string()],
            "case {form_case}: expected the target to declare {alias:?}, got {declared:?}"
        );
    }
}

/// The version token the store currently holds for the distribution `id`, read through
/// `GetDistributionConfig` so the update below submits the version a caller would have.
async fn read_etag(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let answer = call(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution/{id}/config"),
        None,
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetDistributionConfig to answer HTTP 200, got {} with {}",
        answer.status, answer.raw
    );
    answer.header("etag").to_string()
}

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of the one stored record.
async fn get_key_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        None,
        None,
    )
    .await
}

/// `PUT /2020-05-31/public-key/{Id}/config` with the `PublicKeyConfig` document `body`, under the
/// version token `if_match`.
async fn update_key(router: &MultiServiceRouter, id: &str, body: &str, if_match: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// RULE 2: a value written as the UUID this service's other mint keys its records by is the
/// identifier every route addressed by a public key `Id` reports it cannot READ, whether or not a
/// record of that mint stands under it, while a value written as a public key's own identifier —
/// and one of no mint of this service at all — is the KEY STORE's to answer for.
#[tokio::test]
async fn a_public_key_route_reads_the_other_mints_form_as_another_kinds_identifier() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below
    // must leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(2, 'R'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let stored = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    let document = Key {
        comment: Some("never stored".to_string()),
        ..present
    }
    .xml();

    // A key group over that key, minted by its OWN create, so the row below crosses a working
    // identifier of another kind rather than a value written to look like one.
    let group_answer = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![stored.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        group_answer.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        group_answer.status, group_answer.raw
    );
    let group_id = group_answer
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        get_group(&router, &group_id).await.status,
        200,
        "case the key group at its own id ({group_id:?}): expected its own reader to resolve it"
    );

    // The id AWS publishes for a managed cache policy, taken from the crate's own catalogue rather
    // than written out: an identifier of that same mint that names a record in every account, and
    // one the issue this suite answers did not cite.
    let published = MANAGED_CACHE_POLICIES
        .first()
        .expect("the catalogue of cache policies AWS publishes")
        .id;
    assert_eq!(
        get_cache_policy(&router, published).await.status,
        200,
        "case the published cache policy at its own id ({published:?}): expected its own reader to \
         resolve it"
    );

    // (case, the `Id` submitted, the sentence the one code carries for it).
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a key group id this account really holds".to_string(),
            group_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "the id AWS publishes for a managed cache policy".to_string(),
            published.to_string(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a UUID of that same form nobody was ever issued".to_string(),
            "7c9e6679-7425-40de-944b-e07fc1f90ae7".to_string(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a public key's own issued form, never minted".to_string(),
            format!(
                "{PUBLIC_KEY_ID_PREFIX}{}",
                "8".repeat(ISSUED_ENTITY_ID_LEN - 1)
            ),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a hyphenated name of no mint of this service".to_string(),
            format!("{REFERENCE}-absent"),
            NO_SUCH_PUBLIC_KEY,
        ),
    ];

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, stored,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        if *expected == UNREADABLE_IDENTIFIER {
            assert!(
                is_minted_uuid(id),
                "case {case:?}: expected a value of the other mint's form, got {id:?}"
            );
        }
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
            (
                "UpdatePublicKey",
                update_key(&router, id, &document, &etag).await,
            ),
            (
                "DeletePublicKey",
                delete_key(&router, id, Some(&etag)).await,
            ),
        ] {
            assert_eq!(
                answer.status, 404,
                "case {case:?} ({operation}, Id {id:?}): expected HTTP 404, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                "NoSuchPublicKey",
                "case {case:?} ({operation}, Id {id:?}): expected NoSuchPublicKey, got {}",
                answer.raw
            );
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, *expected,
                "case {case:?} ({operation}, Id {id:?}): expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(id.as_str()),
                "case {case:?} ({operation}): both sentences are fixed text, so the refusal must \
                 not echo the Id, got {message:?}"
            );
        }
    }

    // The controls: the key the account really holds still answers at its own id under the version
    // its create handed out, and the records the crossed rows named are still served by their own
    // kinds' readers — not one of those refusals changed what a later caller sees.
    let still = get_key(&router, &stored).await;
    assert_eq!(
        still.status, 200,
        "case the held key after every refusal: expected HTTP 200, got {} with {}",
        still.status, still.raw
    );
    assert_eq!(
        still.header("etag"),
        etag,
        "case the held key after every refusal: expected the version its create handed out \
         ({etag:?}), got {:?}",
        still.header("etag")
    );
    assert_eq!(
        get_group(&router, &group_id).await.status,
        200,
        "case the key group after every refusal: expected its own reader to still resolve it"
    );
}
