// SPDX-License-Identifier: CC0-1.0

//! Whether a statement of an INLINE policy may name a principal, end to end over the
//! awsQuery wire.
//!
//! THE RULE: an inline policy is an IDENTITY-based policy — it is embedded in the user,
//! role or group whose permissions it states, and that identity IS its principal — so no
//! statement of one carries the `Principal` element or its complement `NotPrincipal`. A
//! document that states one describes a grant IAM cannot read as an identity policy, so
//! every operation that embeds an inline policy refuses it with the modelled
//! `MalformedPolicyDocumentException` (awsQuery code `MalformedPolicyDocument`, HTTP 400)
//! and the fixed sentence IAM words that defect with, and NOTHING is stored: the read of
//! that policy name answers as it does for a name the entity never held.
//!
//! The element is what a RESOURCE-based policy names its trusted party in, and a role's
//! trust document is one, so the same statement is accepted there — required, even. That
//! contrast is what keeps the refusal about the CLASS of document rather than about the
//! element, and it is the last test below.
//!
//! The rows differ along what the rule generalises over: which of the two spellings the
//! statement carries, which form its value takes (a type-keyed map, the whole-element
//! wildcard, a list of values), which statement of the document carries it, whether the
//! document is written as a statement list or as the single statement object the grammar
//! admits, and which entity type the policy is embedded in. Every accepted row is the same
//! document with that element removed, so what the refusals turn on is the element alone.
//!
//! The awsQuery harness and the three-entity table are the ones
//! `tests/all/user_lifecycle.rs` and `tests/all/inline_policy_document_shape.rs` own, so
//! this suite and the sibling one over the same write drive one emulator.

use crate::inline_policy_document_shape::Embeds;
use crate::user_lifecycle::{account_id, call, document_element, element, error_code, router};

/// The awsQuery error code the model fixes for `MalformedPolicyDocumentException`
/// (`awsQueryError` on the error shape), which is what a client branches on.
const MALFORMED: &str = "MalformedPolicyDocument";

/// The awsQuery error code a read of an inline policy the entity does not hold answers
/// with — what a refused write must leave behind.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// The fixed sentence IAM refuses an identity-based policy document whose statement names a
/// principal with.
const STATES_PRINCIPAL: &str = "Policy document should not specify a principal.";

/// The sentence IAM refuses a document that OMITS an element the policy language requires
/// of it with, naming that element — what a resource-based policy stating no principal is
/// answered with.
const MISSING_PRINCIPAL: &str = "Missing required field Principal";

/// A role's trust document, which is the RESOURCE-based policy attached to the role: the
/// statement names the party the role trusts under the very element an identity policy may
/// not carry.
const TRUSTING: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"codecommit.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The same trust document with the principal element removed: a trust statement naming no
/// principal trusts nobody, so this is the document class that REQUIRES what the identity
/// class prohibits.
const TRUSTING_NOBODY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeRole"}]}"#;

/// One row: a document whose statement names a principal, and the same document with that
/// element removed.
struct Row {
    case: &'static str,
    stated: String,
    without: String,
}

/// Every form a statement names a principal in that this rule is about, each paired with
/// the document it becomes once the element is gone.
fn rows() -> Vec<Row> {
    let account = account_id();
    vec![
        Row {
            case: "a Principal naming this account's root user",
            stated: format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{account}:root"}},"Action":"codecommit:GetFile","Resource":"*"}}]}}"#
            ),
            without: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"codecommit:GetFile","Resource":"*"}]}"#.to_string(),
        },
        Row {
            case: "a Principal naming every principal, the one scalar the element takes",
            stated: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"logs:PutLogEvents","Resource":"*"}]}"#.to_string(),
            without: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"logs:PutLogEvents","Resource":"*"}]}"#.to_string(),
        },
        Row {
            case: "a Principal naming a service",
            stated: r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"codecommit.amazonaws.com"},"Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*"}]}"#.to_string(),
            without: r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*"}]}"#.to_string(),
        },
        Row {
            case: "a Principal naming a list of identities",
            stated: format!(
                r#"{{"Statement":[{{"Effect":"Allow","Principal":{{"AWS":["arn:aws:iam::{account}:user/Mary_Major","arn:aws:iam::{account}:role/Reader"]}},"Action":"codecommit:GetRepository","Resource":"*"}}]}}"#
            ),
            without: r#"{"Statement":[{"Effect":"Allow","Action":"codecommit:GetRepository","Resource":"*"}]}"#.to_string(),
        },
        Row {
            case: "the SECOND statement naming one, by the complement element",
            stated: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"codecommit:GetFile","Resource":"*"},{"Effect":"Deny","NotPrincipal":{"Service":"codecommit.amazonaws.com"},"Action":"codecommit:DeleteRepository","Resource":"*"}]}"#.to_string(),
            without: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"codecommit:GetFile","Resource":"*"},{"Effect":"Deny","Action":"codecommit:DeleteRepository","Resource":"*"}]}"#.to_string(),
        },
        Row {
            case: "the single statement object the grammar admits, naming one",
            stated: r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow","Principal":{"AWS":"*"},"Action":"codecommit:ListRepositories","Resource":"*"}}"#.to_string(),
            without: r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow","Action":"codecommit:ListRepositories","Resource":"*"}}"#.to_string(),
        },
        Row {
            case: "a NotPrincipal naming every principal",
            stated: r#"{"Statement":[{"Effect":"Deny","NotPrincipal":"*","Action":"codecommit:PutFile","Resource":"*"}]}"#.to_string(),
            without: r#"{"Statement":[{"Effect":"Deny","Action":"codecommit:PutFile","Resource":"*"}]}"#.to_string(),
        },
    ]
}

/// RULE: a statement naming a principal is refused by every operation that embeds an inline
/// policy, with `MalformedPolicyDocument` and IAM's sentence for that defect, and nothing is
/// stored.
#[tokio::test]
async fn an_inline_statement_naming_a_principal_is_refused_and_stores_nothing() {
    let router = router();

    for embeds in Embeds::ALL {
        for (row, case) in rows().iter().enumerate() {
            let label = format!("{} on {}", case.case, embeds.put());
            let name = format!("principal{row}");
            embeds.create(&router, &name).await;

            let (status, body) = embeds.embed(&router, &name, &case.stated).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                MALFORMED,
                "case {label:?}: expected the error code {MALFORMED}, got {:?}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                STATES_PRINCIPAL,
                "case {label:?}: expected the refusal worded {STATES_PRINCIPAL:?}, got {:?}",
                element(&body, "Message")
            );

            // Nothing was embedded: the read answers as it does for a policy name the
            // entity never held.
            let (read_status, read) = embeds.read(&router, &name).await;
            assert_eq!(
                read_status, 404,
                "case {label:?}: a refused write must store nothing, got {read_status}: {read}"
            );
            assert_eq!(
                error_code(&read),
                NO_SUCH_ENTITY,
                "case {label:?}: expected the read to answer {NO_SUCH_ENTITY}, got {read}"
            );
        }
    }
}

/// RULE: the same document with the principal element removed IS an identity policy, so
/// every one of those operations stores it and reads it back byte for byte — the refusals
/// above turn on that element and on nothing else of the document.
#[tokio::test]
async fn the_same_statement_without_the_principal_is_stored_and_reads_back_verbatim() {
    let router = router();

    for embeds in Embeds::ALL {
        for (row, case) in rows().iter().enumerate() {
            let label = format!("{} on {}", case.case, embeds.put());
            let name = format!("without{row}");
            embeds.create(&router, &name).await;

            let (status, body) = embeds.embed(&router, &name, &case.without).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected the write to succeed, got {status}: {body}"
            );

            let (read_status, read) = embeds.read(&router, &name).await;
            assert_eq!(
                read_status, 200,
                "case {label:?}: the stored policy must be readable, got {read_status}: {read}"
            );
            assert_eq!(
                document_element(&read, "PolicyDocument"),
                case.without,
                "case {label:?}: expected the document to read back as it was embedded, got {:?}",
                document_element(&read, "PolicyDocument")
            );
        }
    }
}

/// RULE: the element an identity policy may not carry is the one a RESOURCE-based policy
/// states its trusted party in, so a role's trust document carrying it is accepted and reads
/// back, while one that carries none is refused for the element it is MISSING.
#[tokio::test]
async fn a_role_trust_document_requires_the_element_an_inline_policy_may_not_carry() {
    let router = router();

    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", "Trusting"),
            ("AssumeRolePolicyDocument", TRUSTING),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a trust document naming a principal\": expected the role to be created, got \
         {status}: {body}"
    );
    let (read_status, read) = call(&router, "GetRole", &[("RoleName", "Trusting")]).await;
    assert_eq!(
        read_status, 200,
        "case \"a trust document naming a principal\": the role must be readable, got \
         {read_status}: {read}"
    );
    assert_eq!(
        document_element(&read, "AssumeRolePolicyDocument"),
        TRUSTING,
        "case \"a trust document naming a principal\": expected the document to read back as \
         it was written, got {:?}",
        document_element(&read, "AssumeRolePolicyDocument")
    );

    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", "TrustingNobody"),
            ("AssumeRolePolicyDocument", TRUSTING_NOBODY),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a trust document naming no principal\": expected HTTP 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        MALFORMED,
        "case \"a trust document naming no principal\": expected the error code {MALFORMED}, \
         got {:?}",
        error_code(&body)
    );
    assert_eq!(
        element(&body, "Message"),
        MISSING_PRINCIPAL,
        "case \"a trust document naming no principal\": expected the refusal worded \
         {MISSING_PRINCIPAL:?}, got {:?}",
        element(&body, "Message")
    );
}
