// SPDX-License-Identifier: CC0-1.0

//! What each FIELD of a value has to carry for it to name a private CA of this service —
//! driven over the wire, over every operation that addresses an authority by an ARN.
//!
//! The rule under test: an operation that addresses a private CA by an ARN reads that value
//! as the ARN form this service publishes for an authority —
//! `arn:<partition>:acm-pca:<Region code>:<12-digit account>:certificate-authority/<id>`,
//! whose id is any text at all — and a value whose fields are
//! not written that way carries no authority to look up: HTTP 400 `InvalidArnException` with
//! the service's ARN sentence, decided before the CA store is read. A value that IS of that
//! form is resolved against the store, so one no CA of this service answers to is the
//! ABSENCE of the authority: HTTP 400 `ResourceNotFoundException` with the CA-not-found
//! sentence.
//!
//! The rows differ along what the rule generalises over: which FIELD of the value is not
//! written the way that field is (the Region, the account, the resource type), which
//! operation carries the value and under which of the two member names it carries it, and —
//! on the other side of the rule — which way a value that IS of the form answers to no
//! authority (a fresh id, an id at the width of the form, a wider one, a path under the id,
//! another account, Region or partition).
//!
//! How WIDE the id may be is `crate::ca_arn_id_width`'s subject: the modelled `Arn` bounds are
//! the only width the member carries, so the rows here place the id INSIDE them and vary the
//! other fields.
//!
//! `crate::ca_arn_absence_before_form` and `crate::ca_arn_resolution_stages` table the two
//! RESOLUTION stages of the same member; this suite is about the FORM the first stage reads.
//!
//! The emulator harness is `private_ca_lifecycle`'s, shared rather than rebuilt here.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{CA_NOT_FOUND_MESSAGE, INVALID_ARN_MESSAGE};

use crate::private_ca_lifecycle::{
    blob, csr_pem, root_ca_request, string, wait_for_the_clock, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// A value of the modelled `AuditReportId` (`@length 36..36`, pattern
/// `^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$`, from
/// `smithy_query(query="operation",operation="DescribeCertificateAuthorityAuditReport")`):
/// the rows are about the AUTHORITY, which every operation resolves before anything of it.
const REPORT_ID: &str = "00000000-0000-4000-8000-000000000000";

/// How wide the id form Private CA names an authority by is — "This must be of the form:
/// arn:aws:acm-pca:region:account:certificate-authority/12345678-1234-1234-1234-123456789012"
/// (`smithy_query(query="doc",shape="com.amazonaws.acmpca#DescribeCertificateAuthorityRequest",member="CertificateAuthorityArn")`)
/// — which is the published bound the id rows are placed at and one past.
const ID_CHARACTERS: usize = 36;

/// The modelled ceiling of the `Arn` shape (`@length 5..200`, from
/// `smithy_query(query="shape",shape="Arn")`): a value AT it still reaches the handler, so a
/// value grown to that width is one this rule has to answer rather than the constraint walk.
const ARN_CHARACTERS: usize = 200;

/// The modelled floor of the same shape, which every row here also has to clear.
const ARN_FLOOR: usize = 5;

/// The operations this suite drives: every implemented operation whose input addresses a
/// private CA by an ARN and nothing else of that CA, over both member names the model gives
/// that value (`CertificateAuthorityArn`, `ResourceArn`) and over reads, writes and the
/// issuance path.
const OPERATIONS: [&str; 8] = [
    "DescribeCertificateAuthority",
    "GetCertificateAuthorityCertificate",
    "UpdateCertificateAuthority",
    "UntagCertificateAuthority",
    "DescribeCertificateAuthorityAuditReport",
    "DeletePolicy",
    "GetPolicy",
    "IssueCertificate",
];

/// The request body `operation` takes for the private CA `arn` names, with every member
/// beside the ARN well formed so the refusal under test is about the ARN alone.
fn request(operation: &str, arn: &str, csr: &Value) -> Value {
    match operation {
        "DeletePolicy" | "GetPolicy" => json!({"ResourceArn": arn}),
        "UpdateCertificateAuthority" => {
            json!({"CertificateAuthorityArn": arn, "Status": "DISABLED"})
        }
        "UntagCertificateAuthority" => json!({
            "CertificateAuthorityArn": arn,
            "Tags": [{"Key": "owner", "Value": "pki"}],
        }),
        "DescribeCertificateAuthorityAuditReport" => {
            json!({"CertificateAuthorityArn": arn, "AuditReportId": REPORT_ID})
        }
        "IssueCertificate" => json!({
            "CertificateAuthorityArn": arn,
            "Csr": csr.clone(),
            "SigningAlgorithm": "SHA256WITHRSA",
            "Validity": {"Value": 1, "Type": "YEARS"},
        }),
        _ => json!({"CertificateAuthorityArn": arn}),
    }
}

/// A value of `width` characters legal in an ARN's resource field (`[\w+=,.@-]`), for a row
/// placed at a width rather than at a shape.
fn filler(width: usize) -> String {
    "a".repeat(width)
}

/// Create a CA and return its ARN, settled far enough that the clock owes it nothing.
async fn created_ca(emulator: &Emulator, common_name: &str) -> String {
    let created = emulator
        .ok(
            common_name,
            "CreateCertificateAuthority",
            &root_ca_request(common_name),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", common_name);
    wait_for_the_clock();
    arn
}

/// Values inside the modelled `Arn` constraints whose FIELDS are not written the way a
/// private CA's ARN writes them, as `(case, value)`.
fn values_of_no_private_ca() -> Vec<(&'static str, String)> {
    vec![
        (
            "a Region field with no Region code in it",
            format!(
                "arn:aws:acm-pca::{ACCOUNT}:certificate-authority/{}",
                filler(8)
            ),
        ),
        (
            "a Region field that is a word rather than a Region code",
            format!(
                "arn:aws:acm-pca:europe:{ACCOUNT}:certificate-authority/{}",
                filler(8)
            ),
        ),
        (
            "a Region field carrying no number",
            format!(
                "arn:aws:acm-pca:eu-west:{ACCOUNT}:certificate-authority/{}",
                filler(8)
            ),
        ),
        ("a Region field grown to the modelled ARN ceiling", {
            let tail = format!(":{ACCOUNT}:certificate-authority/{}", filler(ID_CHARACTERS));
            let head = "arn:aws:acm-pca:";
            let width = ARN_CHARACTERS - head.chars().count() - tail.chars().count();
            format!("{head}{}{tail}", filler(width))
        }),
        (
            "an account one digit short of an account id",
            format!(
                "arn:aws:acm-pca:{REGION}:00000000000:certificate-authority/{}",
                filler(8)
            ),
        ),
        (
            "the resource type with nothing under it",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority"),
        ),
        (
            "another resource type of this service",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate/0123456789abcdef"),
        ),
    ]
}

/// Values that ARE of that form and that no CA of this store answers to, as `(case, value)`.
fn values_of_an_absent_private_ca(neighbour: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "an id no CA was minted with",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
            ),
        ),
        (
            "an id at the width of the id form",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/{}",
                filler(ID_CHARACTERS)
            ),
        ),
        (
            "an id one character wider than the id form",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/{}",
                filler(ID_CHARACTERS + 1)
            ),
        ),
        ("an id grown to the modelled ARN ceiling", {
            let head = format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/");
            let width = ARN_CHARACTERS - head.chars().count();
            format!("{head}{}", filler(width))
        }),
        (
            "an id narrower than the form, of another shape entirely",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/not-a-uuid"),
        ),
        (
            "a path under the id of the CA that IS here",
            format!("{neighbour}/certificate/0123456789abcdef"),
        ),
        (
            "another account's CA",
            format!(
                "arn:aws:acm-pca:{REGION}:111122223333:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
            ),
        ),
        (
            "another Region's CA",
            format!(
                "arn:aws:acm-pca:us-gov-west-1:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
            ),
        ),
        (
            "another partition's CA",
            format!(
                "arn:aws-cn:acm-pca:cn-north-1:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
            ),
        ),
    ]
}

/// A value whose fields are not written the way a private CA's ARN writes them names no
/// authority to look up, whichever operation carries it.
#[tokio::test]
async fn a_value_outside_the_published_arn_form_is_refused_on_the_arn() {
    let emulator = Emulator::new();
    // A CA exists, so every refusal below is about the value the request carried rather than
    // about an empty store.
    let _neighbour = created_ca(&emulator, "arn-form-neighbour").await;
    // One certification request for the whole suite: the rows are about the ARN, and a key
    // pair per row would only slow them down.
    let csr = blob(&csr_pem("arn-form-subject"));

    for (case, arn) in values_of_no_private_ca() {
        let width = arn.chars().count();
        assert!(
            (ARN_FLOOR..=ARN_CHARACTERS).contains(&width),
            "case {case:?}: the row must sit inside the modelled Arn bounds to reach a \
             handler, got {width} characters"
        );
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            let answered = emulator
                .refused(
                    &case,
                    operation,
                    &request(operation, &arn, &csr),
                    "InvalidArnException",
                )
                .await;
            let message = error_message(&answered, &case);
            assert_eq!(
                message, INVALID_ARN_MESSAGE,
                "case {case:?}: expected the service's ARN sentence, got {message:?}"
            );
        }
    }
}

/// A value that IS of that form and that no CA answers to is the absent AUTHORITY, whichever
/// operation carries it.
#[tokio::test]
async fn a_value_of_the_published_arn_form_resolves_against_the_ca_store() {
    let emulator = Emulator::new();
    let neighbour = created_ca(&emulator, "arn-form-resolved-neighbour").await;
    let csr = blob(&csr_pem("arn-form-resolved-subject"));

    for (case, arn) in values_of_an_absent_private_ca(&neighbour) {
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            let answered = emulator
                .refused(
                    &case,
                    operation,
                    &request(operation, &arn, &csr),
                    "ResourceNotFoundException",
                )
                .await;
            let message = error_message(&answered, &case);
            assert_eq!(
                message, CA_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the service's CA not-found sentence, got {message:?}"
            );
        }
    }

    // The other side of the rule: the authority that IS here is named by a value of the same
    // form, and the read of it is served rather than refused.
    let case = "the neighbour";
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &request("DescribeCertificateAuthority", &neighbour, &csr),
        )
        .await;
    let reported = string(&described["CertificateAuthority"], "Arn", case);
    assert_eq!(
        reported, neighbour,
        "case {case:?}: expected the CA to be reported under the ARN it was minted with, \
         got {reported:?}"
    );
}
