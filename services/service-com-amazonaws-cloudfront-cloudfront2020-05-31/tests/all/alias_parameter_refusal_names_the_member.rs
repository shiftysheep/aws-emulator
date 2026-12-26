// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence an alternate domain name PARAMETER this API will not act on is refused with,
//! end to end over HTTP.
//!
//! RULE under test: when CloudFront refuses a request because the domain-name value a named
//! request parameter carried is not one it will act on for the resource addressed, it answers
//! the modelled argument error (`InvalidArgument`, HTTP 400) under one fixed sentence that
//! names THAT member and interpolates nothing else — the member is what the caller has to
//! change, and the value submitted is never echoed back. The alternate-domain-name
//! requirements prose ("you must attach a trusted certificate …") states a property of a
//! stored distribution CONFIGURATION, so it belongs to the paths that store one
//! (`InvalidViewerCertificate` on a create or an update), not to a parameter refusal. Both
//! refusals arrive under one code on the association path, so the sentence is the only thing a
//! client can branch on: "this name is not yours to move here" has to read differently from
//! "this configuration names no trusted certificate".
//!
//! What the rows span: the member the value travelled in (`AssociateAlias$Alias`, and
//! `ListConflictingAliases$Alias` — reported as the `CNAME` an alternate domain name travels
//! in a configuration as); the FORM of the name (a single-label-deep name, a deeper name, a
//! wildcard, a name written in mixed case, and a zone apex); and every certificate statement a
//! target may carry that serves no alternate domain name (CloudFront's own stated explicitly,
//! and the element left out altogether). Each refusal is followed by a read-back, so the
//! refusal is shown to write nothing.
//!
//! The controls hold the boundary in place: a target that names a custom certificate takes the
//! same names (so no row above was refused for the name's form), and a configuration
//! submitted to the create path with an alias and no trusted certificate keeps the
//! requirements prose under its own error code.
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

/// The sentence a stored CONFIGURATION whose alternate domain names no certificate it names can
/// serve keeps — the prose this rule is the boundary against, written out as the service emits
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

/// RULE on the association path: an alias the target cannot take — its configuration names no
/// certificate that validates authorization over the name — is refused as the PARAMETER it
/// arrived in, naming `Alias`, and nothing is written.
#[tokio::test]
async fn an_alias_the_target_cannot_take_is_refused_as_the_parameter_it_arrived_in() {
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
            assert_parameter_refusal(&answer, &case, alias, "Alias");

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

/// RULE across MEMBERS: the sentence's one variable part is the member the value arrived in, so
/// the conflict listing — which refuses an alias it will not search on under the name an
/// alternate domain name travels in a configuration as — states the same fixed text with
/// `CNAME` in that place.
#[tokio::test]
async fn the_sentence_names_whichever_member_carried_the_value() {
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
    assert_parameter_refusal(&associated, "association", alias, "Alias");

    // The two differ in exactly the member they name, and in nothing else.
    let listed_message = listed.root().find_text("Message").unwrap_or_default();
    let associated_message = associated.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        listed_message.replace("CNAME", "<member>"),
        associated_message.replace("Alias", "<member>"),
        "case member-naming: the member is the only variable part, got {listed_message:?} and \
         {associated_message:?}"
    );
}

/// The BOUNDARY: the requirements prose stays with the configuration it describes. A create
/// declaring an alternate domain name under CloudFront's own certificate is refused with that
/// prose under its own error code, while the parameter refusal above carries none of it.
#[tokio::test]
async fn a_stored_configuration_keeps_the_certificate_requirements_prose() {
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
