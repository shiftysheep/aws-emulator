// SPDX-License-Identifier: CC0-1.0

//! WHICH layer takes a member whose shape publishes a FORM this service has a sentence of its
//! own for: the member decides, not the form.
//!
//! IAM answers one fixed sentence for some members ("The specified value for <member> is
//! invalid. It must …") and the model-level constraint walk's clause ("N validation error
//! detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular
//! expression pattern: <expression>") for others, and a published character class is shared by
//! many members: the minted-identifier class `^[\w]+$` is declared by `certificateIdType` and
//! by `serviceSpecificCredentialId` alike, and the printable-text class
//! `^[\u0009\u000A\u000D\u0020-\u00FF]+$` by `certificateBodyType` and `publicKeyMaterialType`
//! alike. So the class cannot decide which layer answers — the MEMBER does, and this suite
//! drives both sides of that split over the two classes two members of this service each
//! share.
//!
//! `tests/all/validation_error_clauses.rs` owns the clause and the sentence themselves; this
//! one owns the split, and reuses that suite's assertion so a refusal is read exactly one way
//! across this crate.
//!
//! Sources: `smithy_query(query="operation",operation="DeleteServiceSpecificCredential,\
//! ResetServiceSpecificCredential,UploadSSHPublicKey,DeleteSigningCertificate,\
//! UploadServerCertificate")` and `smithy_query(query="shape",shape="serviceSpecificCredentialId,\
//! certificateIdType,publicKeyMaterialType,certificateBodyType")` over
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json`.

use crate::role_lifecycle::param;
use crate::user_lifecycle::router;
use crate::validation_error_clauses::{assert_refused, outside_pattern, RefusalCase};

/// The minted-identifier class, as AWS publishes it: `^[\w]+$` without the whole-value pair.
const MINTED_IDENTIFIER_CLASS: &str = r"[\w]+";

/// The printable-text class, likewise: `^[\u0009\u000A\u000D\u0020-\u00FF]+$` without it, with
/// the range spelled as the model spells it.
const PRINTABLE_TEXT_CLASS: &str = r"[\u0009\u000A\u000D\u0020-\u00FF]+";

/// A `ServiceSpecificCredentialId` inside the member's published length (20..128) and outside
/// its published class: the hyphen is the one character outside `[\w]`.
const CREDENTIAL_ID_OFF_THE_CLASS: &str = "ACCA1234567890-1234567";

/// A `CertificateId` inside `certificateIdType`'s published length (24..128) and outside the
/// SAME class, for the complement rows.
const CERTIFICATE_ID_OFF_THE_CLASS: &str = "ASCA1234567890-1234567890123";

/// Key material carrying a character above the printable-text class's declared range (U+00FF
/// is its last member), inside the member's published length.
fn key_material_off_the_class() -> String {
    format!("ssh-rsa AAAAB3NzaC1yc2E{} probe@example.com", '\u{0100}')
}

/// AWS's fixed sentence for a value outside the minted-identifier class, as the members IAM
/// takes ITSELF state it.
fn minted_identifier_sentence(member: &str) -> String {
    format!("The specified value for {member} is invalid. It must contain only alphanumeric characters.")
}

/// AWS's fixed sentence for a value outside the printable-text class, likewise.
fn printable_text_sentence(member: &str) -> String {
    format!(
        "The specified value for {member} is invalid. It must contain only printable ASCII \
         characters."
    )
}

/// One row of the walk-taken table: the case, the call, the parameters it carries, the member
/// the clause names, the expression AWS publishes for it, and the value the refusal must not
/// echo.
type WalkRow = (
    &'static str,
    &'static str,
    Vec<(String, String)>,
    &'static str,
    &'static str,
    String,
);

/// One row of the fixed-sentence table: the case, the call, the parameters it carries, the
/// whole sentence the refusal states, and the value it must not echo.
type SentenceRow = (
    &'static str,
    &'static str,
    Vec<(String, String)>,
    String,
    String,
);

/// RULE: a member recorded refused inside the model-level walk's envelope states that walk's
/// clause — the member, the published expression with its whole-value anchors dropped and
/// nothing of the value — even though the class its shape publishes is one this service states
/// a fixed sentence for on OTHER members.
///
/// The rows span both shared classes, three operations and two members, the id of a
/// service-specific credential on each of the two operations that address one, and key
/// material that leaves the class by a character above its declared range.
#[tokio::test]
async fn a_walk_taken_member_states_the_walks_clause_for_a_class_others_state_a_sentence_for() {
    let router = router();
    let key_material = key_material_off_the_class();
    // (the case, the action, the parameters, the member the clause names, the published
    // expression, the value the refusal must not echo)
    let rows: Vec<WalkRow> = vec![
        (
            "a service-specific credential delete whose id leaves the class",
            "DeleteServiceSpecificCredential",
            vec![
                param("UserName", "a-user"),
                param("ServiceSpecificCredentialId", CREDENTIAL_ID_OFF_THE_CLASS),
            ],
            "serviceSpecificCredentialId",
            MINTED_IDENTIFIER_CLASS,
            CREDENTIAL_ID_OFF_THE_CLASS.to_string(),
        ),
        (
            "a service-specific credential reset whose id leaves the class",
            "ResetServiceSpecificCredential",
            vec![
                param("UserName", "a-user"),
                param("ServiceSpecificCredentialId", CREDENTIAL_ID_OFF_THE_CLASS),
            ],
            "serviceSpecificCredentialId",
            MINTED_IDENTIFIER_CLASS,
            CREDENTIAL_ID_OFF_THE_CLASS.to_string(),
        ),
        (
            "an SSH public key whose material carries a character above the class",
            "UploadSSHPublicKey",
            vec![
                param("UserName", "a-user"),
                param("SSHPublicKeyBody", &key_material),
            ],
            "sSHPublicKeyBody",
            PRINTABLE_TEXT_CLASS,
            key_material.clone(),
        ),
    ];
    for (case, action, params, member, published, rejected) in rows {
        assert_refused(
            &router,
            RefusalCase {
                case: case.to_string(),
                action,
                params,
                expected: outside_pattern(member, published),
                rejected: Some(rejected),
            },
        )
        .await;
    }
}

/// RULE (the other side of the split): a member of the SAME published class that IAM takes
/// itself keeps AWS's one fixed sentence, so what the two tables differ in is the member and
/// nothing else.
#[tokio::test]
async fn a_self_taken_member_of_the_same_class_keeps_the_fixed_sentence() {
    let router = router();
    let certificate_body = key_material_off_the_class();
    // (the case, the action, the parameters, the whole sentence, the value it must not echo)
    let rows: Vec<SentenceRow> = vec![
        (
            "a signing certificate delete whose id leaves the minted-identifier class",
            "DeleteSigningCertificate",
            vec![
                param("UserName", "a-user"),
                param("CertificateId", CERTIFICATE_ID_OFF_THE_CLASS),
            ],
            minted_identifier_sentence("certificateId"),
            CERTIFICATE_ID_OFF_THE_CLASS.to_string(),
        ),
        (
            "a server certificate upload whose body leaves the printable-text class",
            "UploadServerCertificate",
            vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", &certificate_body),
                param("PrivateKey", "-----BEGIN PRIVATE KEY-----"),
            ],
            printable_text_sentence("certificateBody"),
            certificate_body.clone(),
        ),
    ];
    for (case, action, params, expected, rejected) in rows {
        assert_refused(
            &router,
            RefusalCase {
                case: case.to_string(),
                action,
                params,
                expected,
                rejected: Some(rejected),
            },
        )
        .await;
    }
}
