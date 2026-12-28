// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a refusal about an alternate domain name carries, end to end over HTTP.
//!
//! RULE under test: the alternate-domain-name requirements ("you must attach a trusted
//! certificate …") state a property of the distribution CONFIGURATION a call would leave behind,
//! so every call that would leave a distribution carrying an alternate domain name no
//! certificate attached to it validates authorization over is refused with that one fixed
//! sentence, whole — whether the configuration arrives as a document on a create or an update,
//! or as the one name an association adds. A call that stores NOTHING and merely will not act on
//! the domain-name value a named parameter carried answers the modelled argument error
//! (`InvalidArgument`, HTTP 400) under the other fixed sentence, the one that names THAT member
//! and interpolates nothing else. Both refusals arrive under one code on the association path and
//! on the conflict listing, so the sentence is the only thing a client can branch on: "this
//! target has no trusted certificate for the name" has to read differently from "this name is not
//! yours to search on".
//!
//! What the rows span: the FORM of the name (a single-label-deep name, a deeper name, a wildcard,
//! a name written in mixed case, and a zone apex); every certificate statement a target may carry
//! that serves no alternate domain name (CloudFront's own stated explicitly, and the element left
//! out altogether); and the member a parameter refusal names on the listing that stores nothing
//! (`ListConflictingAliases$Alias`, reported as the `CNAME` an alternate domain name travels in a
//! configuration as). Each refusal is followed by a read-back, so the refusal is shown to write
//! nothing.
//!
//! The controls hold the boundary in place: a target that names a custom certificate takes the
//! same names (so no row above was refused for the name's form), and a configuration submitted to
//! the create path with an alias and no trusted certificate states the same requirements under
//! the certificate error code its own model declares.
//!
//! The wire harness, the configuration body and the association request are the crate's own,
//! reused rather than copied.

use crate::alias_association::{
    associate_alias, config_xml, created_distribution, read_back_aliases,
};
use crate::distribution_lifecycle::{
    create_distribution, emulator, Answer, CUSTOM_VIEWER_CERTIFICATE,
};
use crate::refusals_name_the_cause_they_are_about::{distribution_holding, list_conflicting_aliases};

/// The modelled error both paths declare for an argument they will not act on.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence this API refuses the parameter `member` with, written out here rather than read
/// off the crate under test: the WORDING is what these rows are held to. Everything but the
/// member is fixed text.
fn expected_sentence(member: &str) -> String {
    format!("The parameter {member} contains one or more parameters that are not valid.")
}

/// The sentence a call that would leave a distribution carrying an alternate domain name its
/// certificate cannot serve is refused with — the requirements in full, written out as the
/// service emits them. Fixed text: the name submitted and the target addressed reach no part of
/// it.
const CERTIFICATE_REQUIREMENTS: &str = "To add an alternate domain name (CNAME) to a CloudFront \
     distribution, you must attach a trusted certificate that validates your authorization \
     to use the domain name. For more details, see: \
     https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements";

/// Every form of alternate domain name the rows are read over: a name one label under a zone, a
/// deeper name, a wildcard (one of the inputs this API documents, "if you provide *.example.com
/// as input"), a name in mixed case (DNS names compare case-insensitively) and a zone apex.
const ALIAS_FORMS: [(&str, &str); 5] = [
    ("one-label-deep", "cdn.example.com"),
    ("deeper-name", "assets.eu.example.net"),
    ("wildcard", "*.wild.example.org"),
    ("mixed-case", "Mixed.Example.Com"),
    ("zone-apex", "example.io"),
];

/// Assert `answer` is the parameter refusal for `member`, carrying nothing of `alias`.
fn assert_parameter_refusal(answer: &Answer, case: &str, alias: &str, member: &str) {
    let expected = expected_sentence(member);
    assert_eq!(
        answer.status, 400,
        "case {case} ({alias:?}): expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case} ({alias:?}): expected {INVALID_ARGUMENT}, got {:?} with {}",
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

/// Assert `answer` is the requirements refusal, carrying nothing of `alias`.
fn assert_requirements_refusal(answer: &Answer, case: &str, alias: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case} ({alias:?}): expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case} ({alias:?}): expected {INVALID_ARGUMENT}, got {:?} with {}",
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

/// RULE on the association path: an alias the target cannot serve — its configuration names no
/// certificate that validates authorization over the name — is refused with the
/// alternate-domain-name requirements the association would have broken, and nothing is written.
#[tokio::test]
async fn an_alias_the_target_cannot_serve_is_refused_with_the_certificate_requirements() {
    let router = emulator();

    // Every certificate statement that serves no alternate domain name: CloudFront's own
    // certificate stated explicitly, and the element left out altogether (which names the same
    // default certificate).
    let certificates: [(&str, &str); 2] = [
        (
            "default-certificate-stated",
            "<ViewerCertificate><CloudFrontDefaultCertificate>true\
             </CloudFrontDefaultCertificate></ViewerCertificate>",
        ),
        ("no-certificate-element", ""),
    ];

    for (certificate_case, certificate) in certificates {
        for (form_case, alias) in ALIAS_FORMS {
            let case = format!("{certificate_case}/{form_case}");
            let target = created_distribution(
                &router,
                &case,
                &format!("ref-{certificate_case}-{form_case}"),
                &[],
                certificate,
            )
            .await;

            let answer = associate_alias(&router, &target, alias).await;
            assert_requirements_refusal(&answer, &case, alias);

            let declared = read_back_aliases(&router, &case, &target).await;
            assert!(
                declared.is_empty(),
                "case {case}: a refused association writes nothing, got {declared:?}"
            );
        }
    }
}

/// The CONTROL for the rows above: a target that names a custom certificate takes every one of
/// those same names, so each refusal was earned by what the target could serve rather than by
/// the form of the name.
#[tokio::test]
async fn a_target_that_names_a_custom_certificate_takes_the_same_names() {
    let router = emulator();

    for (form_case, alias) in ALIAS_FORMS {
        let target = created_distribution(
            &router,
            form_case,
            &format!("ref-served-{form_case}"),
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

/// RULE across the two refusals this one code carries: the conflict listing stores nothing and
/// refuses the alias as the PARAMETER it was given, naming the member an alternate domain name
/// travels in a configuration as, while the association — which would store the name — answers
/// the requirements in full for the very same alias. One code, two sentences, each about what the
/// call it answers does.
#[tokio::test]
async fn the_sentence_follows_what_the_refused_call_would_store() {
    let router = emulator();

    let holder = distribution_holding(&router, "member-naming", &["held.example.com"]).await;
    let target = created_distribution(
        &router,
        "member-naming",
        "ref-member-naming",
        &[],
        "<ViewerCertificate><CloudFrontDefaultCertificate>true\
         </CloudFrontDefaultCertificate></ViewerCertificate>",
    )
    .await;

    let alias = "unclaimed.example.org";
    let listed = list_conflicting_aliases(&router, alias, &holder, None, None).await;
    assert_parameter_refusal(&listed, "conflict-listing", alias, "CNAME");

    let associated = associate_alias(&router, &target, alias).await;
    assert_requirements_refusal(&associated, "association", alias);

    // The two sentences really are different text, so a client reading the message can tell the
    // two refusals apart under the one code.
    let listed_message = listed.root().find_text("Message").unwrap_or_default();
    let associated_message = associated.root().find_text("Message").unwrap_or_default();
    assert_ne!(
        listed_message, associated_message,
        "case member-naming: the one code has to carry two sentences, got {listed_message:?} for \
         both"
    );
}

/// The BOUNDARY the requirements are stated on either side of: a create declaring an alternate
/// domain name under CloudFront's own certificate states the same requirements under the
/// certificate error code its own model declares, which is the code the association path does not
/// have.
#[tokio::test]
async fn a_stored_configuration_states_the_same_certificate_requirements() {
    let router = emulator();

    let refused = create_distribution(
        &router,
        &config_xml(
            "ref-configuration-boundary",
            &["configured.example.com"],
            "<ViewerCertificate><CloudFrontDefaultCertificate>true\
             </CloudFrontDefaultCertificate></ViewerCertificate>",
        ),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case configuration-boundary: expected HTTP 400, got {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_code(),
        "InvalidViewerCertificate",
        "case configuration-boundary: expected InvalidViewerCertificate, got {:?} with {}",
        refused.error_code(),
        refused.raw
    );
    let message = refused.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, CERTIFICATE_REQUIREMENTS,
        "case configuration-boundary: expected the requirements prose, got {message:?}"
    );
}
