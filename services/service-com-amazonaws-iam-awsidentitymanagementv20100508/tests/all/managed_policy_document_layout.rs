// SPDX-License-Identifier: CC0-1.0

//! How a managed policy's document is MEASURED, end to end over the awsQuery wire.
//!
//! RULE under test: what bounds a policy document is the SIZE of the policy, and IAM "doesn't
//! count whitespace when calculating the size of a policy against this limitation" ("IAM and
//! STS character quotas", IAM User Guide) — so the character count `policyDocumentType`
//! declares (`smithy_query(query="shape", shape="policyDocumentType")`: `@length 1..131072`)
//! is no bound on the TEXT a request may carry. A document laid out past that count with
//! whitespace carries a policy inside every size IAM publishes and is ACCEPTED; a document
//! whose own characters pass the policy-size quota is refused for that QUOTA
//! (`LimitExceeded`), which is the bound IAM states, and the verdict on the size is reached
//! BEFORE the document is read as a policy, so a document too large to hold is refused for its
//! size whether or not the text parses.
//!
//! The rows differ along what the rule generalises over: WHERE the whitespace sits (before the
//! document, inside it between its tokens, after it), WHICH whitespace it is (spaces, tabs,
//! line feeds, carriage returns — the four the published class admits), how far past the
//! declared count the text runs, and which of the two operations that write a managed policy's
//! document takes it.
//!
//! Every accepted document is read back through a DIFFERENT operation than the write
//! (`GetPolicyVersion`), so a create that stored nothing cannot pass, and the text read back is
//! the text submitted — the padding included, since every document is held verbatim.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use crate::user_lifecycle::{call, document_element, element, error_code, router};

/// The character count `policyDocumentType` declares, which this suite shows is not a bound on
/// the text: `@length 1..131072` (`smithy_query(query="shape", shape="policyDocumentType")`).
const DECLARED_DOCUMENT_CHARACTERS: usize = 131_072;

/// A policy document inside every size IAM publishes for a managed policy.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// `POLICY_DOCUMENT` with `padding` repeated `count` times inserted at `at` — a layout of the
/// same policy, stating the same statement.
fn padded(at: Padding, padding: &str, count: usize) -> String {
    let run = padding.repeat(count);
    match at {
        Padding::Before => format!("{run}{POLICY_DOCUMENT}"),
        Padding::After => format!("{POLICY_DOCUMENT}{run}"),
        // Between the document's own tokens: after the opening brace, where the JSON grammar
        // admits any amount of whitespace.
        Padding::Inside => {
            let (open, rest) = POLICY_DOCUMENT.split_at(1);
            format!("{open}{run}{rest}")
        }
    }
}

/// Where a row puts its padding.
#[derive(Clone, Copy)]
enum Padding {
    Before,
    Inside,
    After,
}

/// RULE: a document laid out past the declared character count with whitespace is created, and
/// the version reads back carrying the text exactly as it was submitted.
#[tokio::test]
async fn a_document_laid_out_past_the_declared_count_is_created_and_reads_back() {
    let router = router();
    // Rows: where the padding sits, which whitespace it is made of, and how long the run is —
    // each one taking the text past the declared count, which is the layout the rule is about.
    let rows: [(&str, Padding, &str, usize); 5] = [
        (
            "one space run past the declared count, after the document",
            Padding::After,
            " ",
            DECLARED_DOCUMENT_CHARACTERS,
        ),
        (
            "a line-feed run before the document",
            Padding::Before,
            "\n",
            DECLARED_DOCUMENT_CHARACTERS + 1,
        ),
        (
            "tabs between the document's own tokens",
            Padding::Inside,
            "\t",
            DECLARED_DOCUMENT_CHARACTERS * 2,
        ),
        (
            "every whitespace the published class admits, after the document",
            Padding::After,
            "\t\n\r ",
            DECLARED_DOCUMENT_CHARACTERS,
        ),
        (
            "a run of carriage returns far past the declared count",
            Padding::Before,
            "\r",
            DECLARED_DOCUMENT_CHARACTERS * 4,
        ),
    ];
    for (row, (case, at, padding, count)) in rows.into_iter().enumerate() {
        let document = padded(at, padding, count);
        assert!(
            document.chars().count() > DECLARED_DOCUMENT_CHARACTERS,
            "case {case:?}: the row must lay the text out past the declared count"
        );
        let policy_name = format!("laid-out-{row}");
        let (status, body) = call(
            &router,
            "CreatePolicy",
            &[
                ("PolicyName", policy_name.as_str()),
                ("PolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a document laid out past the declared count must be created, got \
             {status}: {body}"
        );
        let policy_arn = element(&body, "Arn");

        // Read back through a DIFFERENT operation: the version the create minted carries the
        // text the request submitted, padding included.
        let (status, version) = call(
            &router,
            "GetPolicyVersion",
            &[("PolicyArn", policy_arn.as_str()), ("VersionId", "v1")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created version must read back, got {status}: {version}"
        );
        let stored = document_element(&version, "Document");
        assert_eq!(
            stored, document,
            "case {case:?}: expected the document stored verbatim, got {} characters",
            stored.chars().count()
        );
    }
}

/// RULE: the same layout rule holds for the OTHER operation that writes a managed policy's
/// document — a version added to a held policy.
#[tokio::test]
async fn a_version_whose_document_is_laid_out_past_the_declared_count_is_created() {
    let router = router();
    let (status, created) = call(
        &router,
        "CreatePolicy",
        &[("PolicyName", "versioned"), ("PolicyDocument", POLICY_DOCUMENT)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreatePolicy must succeed, got {status}: {created}"
    );
    let policy_arn = element(&created, "Arn");

    let document = padded(Padding::Inside, " ", DECLARED_DOCUMENT_CHARACTERS + 1);
    let (status, body) = call(
        &router,
        "CreatePolicyVersion",
        &[
            ("PolicyArn", policy_arn.as_str()),
            ("PolicyDocument", document.as_str()),
            ("SetAsDefault", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "a version laid out past the declared count must be created, got {status}: {body}"
    );
    let version_id = element(&body, "VersionId");

    let (status, version) = call(
        &router,
        "GetPolicyVersion",
        &[
            ("PolicyArn", policy_arn.as_str()),
            ("VersionId", version_id.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the created version must read back, got {status}: {version}"
    );
    assert_eq!(
        document_element(&version, "Document"),
        document,
        "expected the document stored verbatim"
    );
}

/// RULE: a document whose OWN characters pass the policy-size quota is refused for that quota
/// — `LimitExceeded`, the bound IAM states — and not as a value outside a modelled bound, and
/// that verdict is reached before the document is read as a policy at all.
#[tokio::test]
async fn a_document_whose_own_characters_pass_the_quota_is_refused_for_the_quota() {
    let router = router();
    // Rows: a text far past the declared character count whose characters are all
    // significant, and the same size of text carrying a document that would also fail to
    // parse — both answered by the SIZE, since the size is reached first.
    let rows: [(&str, String); 2] = [
        (
            "significant characters past the declared count",
            format!("\"{}\"", "a".repeat(DECLARED_DOCUMENT_CHARACTERS)),
        ),
        (
            "significant characters that are no policy document either",
            "x".repeat(DECLARED_DOCUMENT_CHARACTERS + 1),
        ),
    ];
    for (row, (case, document)) in rows.into_iter().enumerate() {
        let policy_name = format!("over-quota-{row}");
        let (status, body) = call(
            &router,
            "CreatePolicy",
            &[
                ("PolicyName", policy_name.as_str()),
                ("PolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the quota refusal, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "LimitExceeded",
            "case {case:?}: expected LimitExceeded, got {code:?}: {body}"
        );
        // Nothing was created: the refused create left the name free.
        let (status, read) = call(
            &router,
            "GetPolicy",
            &[(
                "PolicyArn",
                format!(
                    "arn:aws:iam::{}:policy/{policy_name}",
                    crate::user_lifecycle::account_id()
                )
                .as_str(),
            )],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused create must have stored nothing, got {status}: {read}"
        );
    }
}
