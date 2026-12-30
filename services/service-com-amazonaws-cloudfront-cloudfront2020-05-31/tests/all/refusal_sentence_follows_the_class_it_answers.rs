// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a CloudFront refusal carries, for the two classes whose status and code say
//! nothing on their own, end to end over HTTP.
//!
//! Two rules are under test, one per section:
//!
//! 1. **A call that submits a distribution CONFIGURATION a certificate it names cannot serve is
//!    refused with the service's one alternate-domain-name requirements sentence, whole and fixed,
//!    while a call that submits no such document is refused as the PARAMETER it carried the name
//!    in** — so `CreateDistribution` and `UpdateDistribution` (which model
//!    `InvalidViewerCertificate`) state the requirements, and `AssociateAlias`, whose only
//!    submitted value is the `Alias` parameter and whose model declares `AccessDenied` 403,
//!    `IllegalUpdate` 400, `InvalidArgument` 400, `NoSuchDistribution` 404 and
//!    `TooManyDistributionCNAMEs` 400 and no certificate error, states the parameter sentence
//!    naming that member under its argument error
//!    (`smithy_query(query="operation",operation="AssociateAlias,CreateDistribution,\
//!    UpdateDistribution",model_path="services/\
//!    service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/\
//!    com-amazonaws-cloudfront-cloudfront2020-05-31.json")`). Both sentences are fixed text apart
//!    from the member named: neither the name submitted nor the target addressed reaches any part
//!    of either.
//!
//! 2. **A route addressed by a public key `Id` reports the identifier it cannot READ for a value
//!    that CLAIMS a namespace of the letter mint a public key does not own, and for one this
//!    account really HOLDS another kind's record under, and the key that is
//!    ABSENT for every other value the store holds no key under.** `GetPublicKey`,
//!    `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey` take an `Id` that is a plain
//!    `string` `@httpLabel` with no `@pattern` and no `@length` and model `AccessDenied` (403) and
//!    `NoSuchPublicKey` (404) and no argument error at all, so ONE code and ONE status cover two
//!    conditions and the MESSAGE is the whole of what tells them apart. A public key is issued its
//!    identifier under a namespace letter of its own over a body of the issued width; the UUID this
//!    service's other mint keys its key groups and its policy kinds by claims no namespace of that
//!    letter mint, so what says a key could never have answered to such a value is the record it
//!    NAMES — an identifier this service issued names exactly one resource — while one no record of
//!    this account answers to is the key store's to answer for.
//!
//! The rows span what each rule generalises over: for the first, the PATH the name arrives by (the
//! association's parameter, the create's document, the update's document) and the FORM of the name
//! (a subdomain, a deeper name, a wildcard and a zone apex), with the certificate statement that
//! serves no name stated explicitly and left out; for the second, the KIND the submitted identifier was really
//! issued for (a key group this account minted here, which the route reports it cannot read, a
//! cache policy AWS publishes to every
//! account, and a UUID nobody was ever issued, which the key store answers for), each driven
//! through all four operations addressed
//! by a public key `Id`, with the boundary either side — a value written as a public
//! key's own identifier that was never minted, and a value of no mint of this service at all,
//! which are the key store's to answer for in the same sentence, beside a value written under
//! another kind's namespace letter of the letter mint, which these routes report they cannot read.
//!
//! Every refusal is followed by a read-back, since a refusal writes nothing and a reporting call
//! changes nothing a later caller sees. The wire harness and the create helpers are the crate's
//! own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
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

/// The sentence CloudFront refuses the parameter `member` with, written out for the same reason:
/// everything but the member's name is fixed text.
fn parameter_sentence(member: &str) -> String {
    format!("The parameter {member} contains one or more parameters that are not valid.")
}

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

/// Assert `answer` is a 400 carrying `code` and the sentence `expected` in full, with nothing of
/// `alias` in it.
fn assert_sentence(answer: &Answer, case: &str, alias: &str, code: &str, expected: &str) {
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
        message, expected,
        "case {case} ({alias:?}): expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.to_lowercase().contains(&alias.to_lowercase()),
        "case {case}: the sentence is fixed text, so the refusal must not echo {alias:?}, got \
         {message:?}"
    );
}

/// RULE 1: a path that SUBMITS a configuration a certificate it names cannot serve states the
/// requirements — the create and the update, under the certificate error their models declare —
/// while the association, which submits only the name, is refused as the parameter that carried
/// it, under the one argument error its model declares.
#[tokio::test]
async fn the_sentence_follows_whether_the_call_submitted_a_configuration() {
    let router = emulator();

    for (certificate_case, certificate) in CERTIFICATES_THAT_SERVE_NO_NAME {
        for (form_case, alias) in ALIAS_FORMS {
            let case = format!("{certificate_case}/{form_case}");

            // The association: the name arrives as the one value the call adds to the target, so
            // the refusal names that parameter.
            let reference = format!("{REFERENCE}-{certificate_case}-{form_case}");
            let target = created_distribution(&router, &case, &reference, &[], certificate).await;
            let associated = associate_alias(&router, &target, alias).await;
            assert_sentence(
                &associated,
                &format!("{case}/association"),
                alias,
                "InvalidArgument",
                &parameter_sentence("Alias"),
            );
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
            assert_sentence(
                &created,
                &format!("{case}/create"),
                alias,
                "InvalidViewerCertificate",
                CERTIFICATE_REQUIREMENTS,
            );

            // The update: the name is added to a configuration the store already holds.
            let updated = update_distribution(
                &router,
                &target,
                &config_xml(&reference, &[alias], certificate),
                Some(read_etag(&router, &case, &target).await.as_str()),
            )
            .await;
            assert_sentence(
                &updated,
                &format!("{case}/update"),
                alias,
                "InvalidViewerCertificate",
                CERTIFICATE_REQUIREMENTS,
            );
            let after = read_back_aliases(&router, &case, &target).await;
            assert!(
                after.is_empty(),
                "case {case}: a refused update writes nothing, got {after:?}"
            );

            // The two paths that SUBMIT a configuration state one identical string, which is what
            // makes the requirement a property of the document rather than of the name; the
            // association, which submits no document, names the parameter it carried instead.
            let sentences: Vec<&str> = [&created, &updated]
                .into_iter()
                .map(|answer| answer.root().find_text("Message").unwrap_or_default())
                .collect();
            assert!(
                sentences.windows(2).all(|pair| pair[0] == pair[1]),
                "case {case}: expected one sentence from both document paths, got {sentences:?}"
            );
            assert_ne!(
                associated.root().find_text("Message").unwrap_or_default(),
                CERTIFICATE_REQUIREMENTS,
                "case {case}: the association submits no configuration, so it does not state the \
                 requirements"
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

/// RULE 2: a value written as the UUID this service's other mint keys its records by claims no
/// namespace of the mint a public key's own identifier is issued from, so what settles the sentence
/// is the RECORD: a value this account really holds another kind's record under NAMES that record,
/// which is the identifier the route reports it cannot read, while a value of that form no record
/// of this ACCOUNT answers to — one AWS publishes to every account among them — is resolved against
/// the KEY STORE and reported ABSENT, as a value written as a public key's
/// own identifier and one of no mint of this service at all are.
#[tokio::test]
async fn a_public_key_route_reads_the_other_mints_form_against_the_records_it_names() {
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
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a UUID of that same form nobody was ever issued".to_string(),
            "7c9e6679-7425-40de-944b-e07fc1f90ae7".to_string(),
            NO_SUCH_PUBLIC_KEY,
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
        (
            "a value written under another kind's namespace letter of the letter mint".to_string(),
            format!("{ENTITY_ID_PREFIX}{}", "8".repeat(ISSUED_ENTITY_ID_LEN - 1)),
            UNREADABLE_IDENTIFIER,
        ),
    ];

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, stored,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        if id.contains('-') && !id.starts_with(REFERENCE) {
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
