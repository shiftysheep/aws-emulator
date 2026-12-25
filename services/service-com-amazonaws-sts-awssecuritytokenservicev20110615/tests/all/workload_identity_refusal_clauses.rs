// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service puts where the VALUE goes.
//!
//! Three rules, each asserted over a table of requests rather than over one recorded call.
//!
//! **The value is quoted in full, however long the member is declared.** An AWS constraint
//! clause quotes the value the request carried — `Value '<value>' at '<member path>' failed to
//! satisfy constraint: <requirement>` — and a value that BREAKS a declared maximum is longer
//! than that maximum, so a model declaring a member longer than a renderer's own echo ceiling
//! has refusals whose value has to be quoted past it. `certificateSigningRequestType` is
//! `@length` 1..32768 (`smithy_query(query="shape",
//! shape="certificateSigningRequestType")`), the longest member of this model whose value a
//! clause quotes, so its refusals are the ones that show the rule.
//!
//! **The attested facts a calling service presents are not quoted back.** A clause about the
//! attestation document names the member and the requirement and states no value for the
//! content it carried; a request that carried the member at all is the only one that rule is
//! about, so an ABSENT one keeps the `null` the framework writes for it.
//!
//! **A value outside the template ARN's modelled FORM is refused by naming the member.** The
//! clause is `Invalid value at '<member path>'`, with neither the expression nor the value;
//! every other constraint class of that same member, and every other member's expression,
//! keeps the standard clause.
//!
//! Every call goes over the awsQuery wire through the same `MultiServiceRouter` the emulator
//! serves with.

use super::sts_sessions::{call, element, emulator, member, LONG_TERM_KEY};

/// The error code STS answers a constraint violation with, and the status it carries.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// `certificateSigningRequestType`'s declared maximum: `@length` 1..32768
/// (`smithy_query(query="shape", shape="certificateSigningRequestType")`).
const CSR_MAX: usize = 32_768;

/// `attestationDocumentType`'s declared maximum: `@length` 1..2048
/// (`smithy_query(query="shape", shape="attestationDocumentType")`).
const ATTESTATION_MAX: usize = 2_048;

/// `encodedMessageType`'s declared maximum: `@length` 1..10240
/// (`smithy_query(query="shape", shape="encodedMessageType")`).
const ENCODED_MESSAGE_MAX: usize = 10_240;

/// An attestation document the model admits: a single JSON object of one key, inside the
/// declared length — carried by every row whose refusal is about ANOTHER member, so that row
/// is refused for the member under test and nothing else.
const ADMITTED_ATTESTATION: &str = r#"{"workload":"checkout"}"#;

/// A workload identity template ARN of the form the model declares, for the same reason.
const ADMITTED_TEMPLATE_ARN: &str =
    "arn:aws:iam::000000000000:workload-identity-template/builders";

/// The `<Message>` of the refusal `action` earns for `fields`, asserted to be a constraint
/// refusal first: the status and the code are part of the class under test.
async fn refusal_message(case: &str, action: &str, fields: &[(&str, String)]) -> String {
    let (router, _engine) = emulator();
    let (status, body) = call(&router, LONG_TERM_KEY, action, fields).await;
    assert_eq!(
        (status, element(&body, "Code").as_deref()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case {case:?}: expected a constraint refusal, got {status} {body}"
    );
    super::malformed_session_policy::decode_xml_text(&member(case, &body, "Message"))
}

/// RULE: a clause quotes the value the request carried IN FULL, including for the member this
/// model declares longer than a renderer's own echo ceiling — so no refusal carries a prefix
/// and a byte count where AWS carries the value.
///
/// The rows span what the rule generalises over: which operation and member carry the value,
/// which bound it broke (a ceiling above the shared echo ceiling, one below it), how far past
/// its bound it reaches, and which constraint class the clause is about (a length bound, a
/// numeric range).
#[tokio::test]
async fn a_clause_quotes_the_whole_value_the_request_carried() {
    // (case, action, the form fields, the member path, the value the clause quotes, the
    //  requirement it states)
    type Row = (&'static str, &'static str, Vec<(&'static str, String)>, &'static str, String, String);
    let rows: Vec<Row> = vec![
        (
            "a certificate signing request one character past its ceiling",
            "GetCertificate",
            vec![("CertificateSigningRequest", "A".repeat(CSR_MAX + 1))],
            "certificateSigningRequest",
            "A".repeat(CSR_MAX + 1),
            format!("Member must have length less than or equal to {CSR_MAX}"),
        ),
        (
            "the same member well past its ceiling",
            "GetCertificate",
            vec![("CertificateSigningRequest", "B".repeat(CSR_MAX + 7_232))],
            "certificateSigningRequest",
            "B".repeat(CSR_MAX + 7_232),
            format!("Member must have length less than or equal to {CSR_MAX}"),
        ),
        (
            "another class of the same operation: a duration below its range",
            "GetCertificate",
            vec![
                ("CertificateSigningRequest", "A".repeat(16)),
                ("MaxDurationSeconds", "100".to_string()),
            ],
            "maxDurationSeconds",
            "100".to_string(),
            "Member must have value greater than or equal to 3600".to_string(),
        ),
        (
            "another operation's member, declared under the shared ceiling",
            "DecodeAuthorizationMessage",
            vec![("EncodedMessage", "c".repeat(ENCODED_MESSAGE_MAX + 1))],
            "encodedMessage",
            "c".repeat(ENCODED_MESSAGE_MAX + 1),
            format!("Member must have length less than or equal to {ENCODED_MESSAGE_MAX}"),
        ),
    ];

    for (case, action, fields, member_path, quoted, requirement) in rows {
        let message = refusal_message(case, action, &fields).await;
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{member_path}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            message.len(),
            expected.len(),
            "case {case:?}: expected a clause of {} bytes quoting the whole value, got {} bytes",
            expected.len(),
            message.len()
        );
        assert!(
            message == expected,
            "case {case:?}: expected the clause to quote the value as sent and state \
             {requirement:?} at {member_path:?}, got a {} byte message starting {:?}",
            message.len(),
            &message[..message.len().min(96)]
        );
    }
}

/// RULE: the attested facts a calling service presents are not quoted back — the clause names
/// the member and the requirement and states no value for the content the request carried —
/// while a request that carried no such content at all keeps the `null` the framework writes.
///
/// The rows span what the rule generalises over: which bound the document broke (its ceiling,
/// its floor, being absent altogether), how far past the ceiling it reaches, and what the
/// document is made of.
#[tokio::test]
async fn the_attested_document_is_not_quoted_back_but_its_absence_is_stated() {
    // (case, the form fields, the clause the refusal states)
    type Row = (&'static str, Vec<(&'static str, String)>, String);
    let rows: Vec<Row> = vec![
        (
            "a document one character past its ceiling",
            vec![(
                "AttestationDocument",
                format!(r#"{{"k":"{}"}}"#, "a".repeat(ATTESTATION_MAX)),
            )],
            format!(
                "1 validation error detected: Value at 'attestationDocument' failed to satisfy \
                 constraint: Member must have length less than or equal to {ATTESTATION_MAX}"
            ),
        ),
        (
            "a document far past its ceiling, written in other characters",
            vec![("AttestationDocument", "z".repeat(ATTESTATION_MAX * 4))],
            format!(
                "1 validation error detected: Value at 'attestationDocument' failed to satisfy \
                 constraint: Member must have length less than or equal to {ATTESTATION_MAX}"
            ),
        ),
        (
            "a document below its floor",
            vec![("AttestationDocument", String::new())],
            "1 validation error detected: Value at 'attestationDocument' failed to satisfy \
             constraint: Member must have length greater than or equal to 1"
                .to_string(),
        ),
        (
            "no document at all, which carried no content to withhold",
            vec![("TargetRoleArn", "arn:aws:iam::000000000000:role/w".to_string())],
            "1 validation error detected: Value null at 'attestationDocument' failed to satisfy \
             constraint: Member must not be null"
                .to_string(),
        ),
    ];

    for (case, fields, expected) in rows {
        let message = refusal_message(case, "IssueWorkloadIdentityContext", &fields).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        for carried in fields.iter().filter(|(name, _)| *name == "AttestationDocument") {
            assert!(
                carried.1.is_empty() || !message.contains(&carried.1),
                "case {case:?}: the message must carry none of the attested content, got \
                 {message:?}"
            );
        }
    }
}

/// RULE: a value outside the modelled FORM of a workload identity template ARN is refused by
/// naming the member alone — `Invalid value at '<member path>'` — with neither the expression
/// nor the value.
///
/// The rows span what the rule generalises over: what the value is (another resource's ARN of
/// the same service, an ARN of another service, a value that is no ARN at all, an account id
/// of the wrong length, a template name carrying a character the form excludes).
#[tokio::test]
async fn a_value_outside_the_template_arns_form_is_refused_by_naming_the_member() {
    let expected = "1 validation error detected: Invalid value at 'workloadIdentityTemplateArn'";
    // (case, the template ARN the request carries)
    let rows: Vec<(&str, String)> = vec![
        (
            "the ARN of another resource of the same service",
            "arn:aws:iam::000000000000:role/builders".to_string(),
        ),
        (
            "the ARN of another service's resource",
            "arn:aws:sts::000000000000:workload-identity-template/builders".to_string(),
        ),
        (
            "an account id of the wrong length",
            "arn:aws:iam::12345:workload-identity-template/builders".to_string(),
        ),
        (
            "a template name carrying a character the form excludes",
            "arn:aws:iam::000000000000:workload-identity-template/build ers".to_string(),
        ),
        (
            "a value that is no ARN at all, inside the member's length bounds",
            "a-template-of-this-account".to_string(),
        ),
    ];

    for (case, template_arn) in rows {
        let message = refusal_message(
            case,
            "IssueWorkloadIdentityContext",
            &[
                ("WorkloadIdentityTemplateArn", template_arn.clone()),
                ("AttestationDocument", ADMITTED_ATTESTATION.to_string()),
            ],
        )
        .await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&template_arn) && !message.contains("workload-identity-template/["),
            "case {case:?}: the clause states neither the value nor the expression, got \
             {message:?}"
        );
    }
}

/// RULE (the boundary of the one above): the member-named clause is for a value outside the
/// FORM. Every other constraint class of that same member keeps the standard clause, which
/// states the bound it broke and quotes the value — and a template ARN the form admits is not
/// refused for that member at all.
#[tokio::test]
async fn another_class_of_the_same_member_keeps_the_standard_clause() {
    let case = "a template ARN under the member's length floor";
    let short = "arn:aws:iam".to_string();
    let message = refusal_message(
        case,
        "IssueWorkloadIdentityContext",
        &[
            ("WorkloadIdentityTemplateArn", short.clone()),
            ("AttestationDocument", ADMITTED_ATTESTATION.to_string()),
        ],
    )
    .await;
    let bound = format!(
        "Value '{short}' at 'workloadIdentityTemplateArn' failed to satisfy constraint: Member \
         must have length greater than or equal to 20"
    );
    assert!(
        message.contains(&bound),
        "case {case:?}: expected the length bound stated with the value quoted, got {message:?}"
    );

    // ... and a value the form admits earns no clause about that member: what the request is
    // refused for is the member that is still outside its own bound.
    let case = "a template ARN the form admits, beside a document past its ceiling";
    let message = refusal_message(
        case,
        "IssueWorkloadIdentityContext",
        &[
            ("WorkloadIdentityTemplateArn", ADMITTED_TEMPLATE_ARN.to_string()),
            ("AttestationDocument", "z".repeat(ATTESTATION_MAX + 1)),
        ],
    )
    .await;
    assert_eq!(
        message,
        format!(
            "1 validation error detected: Value at 'attestationDocument' failed to satisfy \
             constraint: Member must have length less than or equal to {ATTESTATION_MAX}"
        ),
        "case {case:?}: expected the only clause to be the document's, got {message:?}"
    );
}
