// SPDX-License-Identifier: CC0-1.0

//! How IAM refuses a value outside the CHARACTER CLASS its member's shape publishes, end to
//! end over the awsQuery wire.
//!
//! RULE under test: for a member whose published form is a character class, IAM answers ONE
//! fixed sentence — `The specified value for <member> is invalid. It must <the published
//! form>.` — with no envelope, no clause and nothing of the value, and that sentence answers
//! for an EMPTY value too, since every one of these expressions requires at least one
//! character. The sentence belongs to the published FORM, so one sentence answers for every
//! member of every operation whose shape publishes that form:
//!
//! * the printable text a certificate body, a certificate chain, a private key and a policy
//!   document are written in (`smithy_query(query="shape",
//!   shape="certificateBodyType,certificateChainType,privateKeyType,policyDocumentType")`:
//!   `^[\u0009\u000A\u000D\u0020-\u00FF]+$`) — "It must contain only printable ASCII
//!   characters.";
//! * the alphabet a signing certificate's id is written in
//!   (`smithy_query(query="shape", shape="certificateIdType")`: `^[\w]+$`) — "It must contain
//!   only alphanumeric characters.";
//! * the six digits an MFA authentication code is (`smithy_query(query="shape",
//!   shape="authenticationCodeType")`: length 6..6, `^[\d]+$`) — "It must be a six-digit
//!   decimal number.", which names the code member as IAM publishes the form rather than by
//!   the numbered member a request carried it at.
//!
//! The CONTRAST rows are the other half of the rule: a member IAM takes through the
//! model-level constraint walk keeps that walk's clause, and the walk quotes the expression as
//! AWS publishes it — without the pair of anchors the model writes around a whole-value
//! expression — so a password and an access key id off their class are stated as clauses while
//! their class-mates above are stated as sentences.
//!
//! The rows differ along what the rule generalises over: which member carries the value, which
//! operation takes it, which published class it is outside of, and HOW it is outside (a
//! character above the class, a control character the class leaves out, and no characters at
//! all).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`) rather than a handler called directly.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares.

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's input under, written out
/// rather than read from the implementation: what this suite pins is the code a client
/// branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The first character above the printable class a certificate body, a chain, a private key
/// and a policy document are written in — the class runs to U+00FF.
const ABOVE_THE_PRINTABLE_CLASS: char = '\u{0100}';

/// A control character that class leaves out: it admits the tab, the line feed and the
/// carriage return and nothing else below the space.
const BELOW_THE_PRINTABLE_CLASS: char = '\u{0001}';

/// AWS's sentence for a value outside the printable class, for the member `member`.
fn printable_text_sentence(member: &str) -> String {
    format!(
        "The specified value for {member} is invalid. It must contain only printable ASCII \
         characters."
    )
}

/// A well-formed PEM body, so a row about ONE member's class is not also a row about another
/// member's. Nothing reads it: every refusal below is reached before any handler runs.
const PEM_BODY: &str = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n";

/// A policy document inside every form a policy document publishes.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// One row: the call to make and the whole message its refusal must carry.
struct FormCase {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
}

/// The rows: one per (published class, member, operation, way of being outside it).
fn form_cases() -> Vec<FormCase> {
    let outside = ABOVE_THE_PRINTABLE_CLASS.to_string();
    let body_outside_the_class = format!("{PEM_BODY}{ABOVE_THE_PRINTABLE_CLASS}");
    let document_outside_the_class = format!("{POLICY_DOCUMENT}{ABOVE_THE_PRINTABLE_CLASS}");
    let document_below_the_class = format!("{POLICY_DOCUMENT}{BELOW_THE_PRINTABLE_CLASS}");
    // `certificateIdType` is length 24..128, so a value of that length carrying one
    // character outside `^[\w]+$` breaks the class and nothing else.
    let off_class_certificate_id = format!("{}-", "A".repeat(23));
    vec![
        FormCase {
            case: "a certificate body carrying a character above the class",
            action: "UploadServerCertificate",
            params: vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", &body_outside_the_class),
                param("PrivateKey", PEM_BODY),
            ],
            expected: printable_text_sentence("certificateBody"),
        },
        FormCase {
            case: "a certificate chain carrying a character above the class",
            action: "UploadServerCertificate",
            params: vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", PEM_BODY),
                param("PrivateKey", PEM_BODY),
                param("CertificateChain", &body_outside_the_class),
            ],
            expected: printable_text_sentence("certificateChain"),
        },
        FormCase {
            // The chain's class requires at least one character, so an EMPTY chain is
            // outside the form rather than under a length bound: the form's sentence
            // answers, and the member's length is not stated beside it.
            case: "an empty certificate chain",
            action: "UploadServerCertificate",
            params: vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", PEM_BODY),
                param("PrivateKey", PEM_BODY),
                param("CertificateChain", ""),
            ],
            expected: printable_text_sentence("certificateChain"),
        },
        FormCase {
            // A `@sensitive` member: the clause the walk would have written already states
            // no value, and the sentence states none either.
            case: "a private key carrying a character above the class",
            action: "UploadServerCertificate",
            params: vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", PEM_BODY),
                param("PrivateKey", &body_outside_the_class),
            ],
            expected: printable_text_sentence("privateKey"),
        },
        FormCase {
            case: "a certificate body on the SIGNING certificate upload",
            action: "UploadSigningCertificate",
            params: vec![
                param("UserName", "a-user"),
                param("CertificateBody", &body_outside_the_class),
            ],
            expected: printable_text_sentence("certificateBody"),
        },
        FormCase {
            case: "a policy document carrying a character above the class",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", &document_outside_the_class),
            ],
            expected: printable_text_sentence("policyDocument"),
        },
        FormCase {
            case: "a policy document carrying a control character the class leaves out",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", &document_below_the_class),
            ],
            expected: printable_text_sentence("policyDocument"),
        },
        FormCase {
            case: "an empty policy document",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", ""),
            ],
            expected: printable_text_sentence("policyDocument"),
        },
        FormCase {
            case: "a trust policy document carrying a character above the class",
            action: "CreateRole",
            params: vec![
                param("RoleName", "a-role"),
                param("AssumeRolePolicyDocument", &document_outside_the_class),
            ],
            expected: printable_text_sentence("assumeRolePolicyDocument"),
        },
        FormCase {
            case: "a signing certificate id outside its alphabet",
            action: "UpdateSigningCertificate",
            params: vec![
                param("UserName", "a-user"),
                param("CertificateId", &off_class_certificate_id),
                param("Status", "Active"),
            ],
            expected: "The specified value for certificateId is invalid. It must contain only \
                       alphanumeric characters."
                .to_string(),
        },
        FormCase {
            case: "the same id on the signing certificate DELETE",
            action: "DeleteSigningCertificate",
            params: vec![
                param("UserName", "a-user"),
                param("CertificateId", &off_class_certificate_id),
            ],
            expected: "The specified value for certificateId is invalid. It must contain only \
                       alphanumeric characters."
                .to_string(),
        },
        FormCase {
            case: "an MFA authentication code carrying a letter",
            action: "EnableMFADevice",
            params: vec![
                param("UserName", "a-user"),
                param("SerialNumber", "GAHT12345678"),
                param("AuthenticationCode1", "12345a"),
                param("AuthenticationCode2", "123456"),
            ],
            expected: "The specified value for authenticationCode is invalid. It must be a \
                       six-digit decimal number."
                .to_string(),
        },
        FormCase {
            case: "the SECOND code of a resynchronisation carrying punctuation",
            action: "ResyncMFADevice",
            params: vec![
                param("UserName", "a-user"),
                param("SerialNumber", "GAHT12345678"),
                param("AuthenticationCode1", "123456"),
                param("AuthenticationCode2", "12345-"),
            ],
            expected: "The specified value for authenticationCode is invalid. It must be a \
                       six-digit decimal number."
                .to_string(),
        },
        FormCase {
            case: "an MFA code of six characters none of which is a digit",
            action: "EnableMFADevice",
            params: vec![
                param("UserName", "a-user"),
                param("SerialNumber", "GAHT12345678"),
                param("AuthenticationCode1", "abcdef"),
                param("AuthenticationCode2", "123456"),
            ],
            expected: "The specified value for authenticationCode is invalid. It must be a \
                       six-digit decimal number."
                .to_string(),
        },
        FormCase {
            case: "a value outside the class on a member of a nameless signing certificate",
            action: "UpdateSigningCertificate",
            params: vec![
                param("CertificateId", &off_class_certificate_id),
                param("Status", "Active"),
            ],
            expected: "The specified value for certificateId is invalid. It must contain only \
                       alphanumeric characters."
                .to_string(),
        },
        FormCase {
            case: "a certificate chain whose only fault is one character far into the text",
            action: "UploadServerCertificate",
            params: vec![
                param("ServerCertificateName", "a-certificate"),
                param("CertificateBody", PEM_BODY),
                param("PrivateKey", PEM_BODY),
                param(
                    "CertificateChain",
                    &format!("{}{outside}{}", PEM_BODY.repeat(4), PEM_BODY),
                ),
            ],
            expected: printable_text_sentence("certificateChain"),
        },
    ]
}

/// RULE: a value outside the character class its member's shape publishes is refused 400 under
/// the one input code with AWS's fixed sentence for that form, naming the member and nothing
/// of the value.
#[tokio::test]
async fn a_value_outside_a_published_class_is_refused_with_that_forms_sentence() {
    let router = router();
    for FormCase {
        case,
        action,
        params,
        expected,
    } in form_cases()
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALUE_REFUSAL_CODE,
            "case {case:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The sentence replaces the model-level walk's envelope rather than joining it.
        assert!(
            !message.contains("validation error"),
            "case {case:?}: the sentence carries no validation envelope, got {message:?}"
        );
    }
}

/// The clause the model-level walk states for a value outside `member`'s `@pattern`: the
/// member and the expression AWS publishes for its shape, with nothing of the value.
fn pattern_clause(member: &str, published: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {published}"
    )
}

/// One contrast row: the call to make and the whole clause its refusal must carry.
struct WalkCase {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
}

/// RULE (the contrast): a member IAM takes through the model-level walk keeps that walk's
/// clause, and the clause quotes the expression as AWS publishes it — without the pair of
/// anchors the model writes around a whole-value expression — even where the member's shape
/// publishes the same class a member stated as a SENTENCE above does.
#[tokio::test]
async fn a_walk_taken_member_keeps_the_walks_clause_with_the_published_expression() {
    let router = router();
    // Rows: the call, and the whole message. `passwordType` publishes the very class
    // `certificateBodyType` does, and `accessKeyIdType` the one `certificateIdType` does, so
    // these rows are what shows the sentence is per MEMBER and not per expression.
    let rows: Vec<WalkCase> = vec![
        WalkCase {
            case: "a password carrying a character above the printable class",
            action: "ChangePassword",
            params: vec![
                param(
                    "OldPassword",
                    &format!("S3cret{ABOVE_THE_PRINTABLE_CLASS}"),
                ),
                param("NewPassword", "N3w-password"),
            ],
            expected: pattern_clause("oldPassword", r"[\u0009\u000A\u000D\u0020-\u00FF]+"),
        },
        WalkCase {
            case: "an access key id outside the minted-identifier alphabet",
            action: "DeleteAccessKey",
            params: vec![param("AccessKeyId", "AKIA/NOT/VALID/ID")],
            expected: pattern_clause("accessKeyId", r"[\w]+"),
        },
    ];
    for WalkCase {
        case,
        action,
        params,
        expected,
    } in rows
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE (control): a value INSIDE the published class reaches the handler, so the sentence is
/// about the form and is not a blanket refusal of the member.
#[tokio::test]
async fn a_value_inside_the_published_class_reaches_the_handler() {
    let router = router();
    // A policy document written with every character the class admits at its edges: the tab,
    // the line feed, the carriage return, and a Latin-1 character inside a string value.
    let document = format!(
        "\t\r\n{}\t",
        POLICY_DOCUMENT.replace("s3:GetObject", "s3:Get\u{00FF}bject")
    );
    let (status, body) = call(
        &router,
        "CreatePolicy",
        &[("PolicyName", "inside-the-class"), ("PolicyDocument", &document)],
    )
    .await;
    assert_eq!(
        status, 200,
        "a document inside the published class must reach the handler, got {status}: {body}"
    );

    // ...and so is a 24-character alphanumeric certificate id, at the edge of what its own
    // class admits: what answers is the handler's own reading of the member — the account
    // holds no such certificate — rather than a clause about the input.
    let (status, body) = call(
        &router,
        "DeleteSigningCertificate",
        &[("UserName", "a-user"), ("CertificateId", &"A1".repeat(12))],
    )
    .await;
    let code = error_code(&body);
    assert_ne!(
        code, VALUE_REFUSAL_CODE,
        "an id inside the published alphabet must reach the handler, got {status}: {body}"
    );
}
