// SPDX-License-Identifier: CC0-1.0

//! The ATTESTATION POLICY a workload identity template is created with, end to end over the
//! awsQuery wire.
//!
//! RULE under test: `AttestationPolicy` carries a POLICY DOCUMENT — "a policy supplied here is
//! equivalent to one supplied later by PutWorkloadIdentityTemplateAttestationPolicy"
//! (`CreateWorkloadIdentityTemplate$AttestationPolicy`) — so a text that is no policy document
//! at all is refused as "an invalid … or out-of-range value … supplied for an input parameter"
//! (`InvalidInput`) naming the member and WHY, and no template is created. What makes a text a
//! policy document is the policy grammar: it parses as a JSON object and declares a
//! `Statement`. Which ELEMENTS an attestation statement carries is the attestation language's
//! own business, so a statement an identity policy would be refused for is accepted here.
//!
//! The rows differ along what the rule generalises over: HOW the text fails to be a policy
//! document (not JSON at all, JSON that is not an object, an object declaring no statement),
//! and — on the accepting side — the statement forms an attestation policy is written in.
//!
//! Every accepted policy is read back through a DIFFERENT operation than the write
//! (`GetWorkloadIdentityTemplateAttestationPolicy`), so a create that stored nothing cannot
//! pass, and every refused create is read back as a template that does not exist.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, document_element, element, error_code, router};

/// A workload identity provider the templates below are created under, answering its ARN.
async fn provider(router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &[
            ("ProviderName", "a-provider"),
            ("Scheme", "SPIFFE"),
            ("WorkloadIdentityDomain", "workloads.example.com"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateWorkloadIdentityProvider must succeed, got {status}: {body}"
    );
    format!(
        "arn:aws:iam::{}:workload-identity-provider/a-provider",
        crate::user_lifecycle::account_id()
    )
}

/// The pattern every template below renders its workload identifiers from.
const PATH_PATTERN: &str = "{aws:WorkloadAttestation/aws/eks/ClusterName}/prod";

/// Create a template named `name` under `provider_arn`, carrying `attestation_policy`.
async fn create_template(
    router: &MultiServiceRouter,
    provider_arn: &str,
    name: &str,
    attestation_policy: &str,
) -> (u16, String) {
    call(
        router,
        "CreateWorkloadIdentityTemplate",
        &[
            ("Name", name),
            ("WorkloadIdentityProviderArn", provider_arn),
            ("PathPattern", PATH_PATTERN),
            ("AttestationPolicy", attestation_policy),
        ],
    )
    .await
}

/// RULE: a text that is no policy document is refused, with the sentence naming the member and
/// why, and no template is created for it.
#[tokio::test]
async fn a_malformed_attestation_policy_is_refused_and_no_template_is_created() {
    let router = router();
    let provider_arn = provider(&router).await;
    // Rows: how the text fails to be a policy document, and the reason the refusal states.
    let rows: [(&str, &str, &str); 5] = [
        (
            "an object declaring no statement",
            r#"{"Version":"2012-10-17"}"#,
            "Policy has no statements.",
        ),
        (
            "an empty object",
            "{}",
            "Policy has no statements.",
        ),
        (
            "text that is no JSON at all",
            "not a policy",
            "This policy contains invalid Json.",
        ),
        (
            "JSON that is not an object",
            r#"["Statement"]"#,
            "This policy contains invalid Json.",
        ),
        (
            "an object whose statement element is misspelled",
            r#"{"Version":"2012-10-17","Statements":[]}"#,
            "Policy has no statements.",
        ),
    ];
    for (row, (case, attestation_policy, reason)) in rows.into_iter().enumerate() {
        let name = format!("malformed-{row}");
        let (status, body) =
            create_template(&router, &provider_arn, &name, attestation_policy).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidInput",
            "case {case:?}: expected InvalidInput, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message,
            format!("Invalid AttestationPolicy: {reason}"),
            "case {case:?}: expected the member named and the reason stated, got {message:?}"
        );

        // Nothing was created: the template the refused create named does not exist.
        let arn = format!(
            "arn:aws:iam::{}:workload-identity-template/{name}",
            crate::user_lifecycle::account_id()
        );
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityTemplate",
            &[("WorkloadIdentityTemplateArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused create must have stored nothing, got {status}: {read}"
        );
    }
}

/// RULE: an attestation policy that IS a policy document is stored and reads back verbatim,
/// whatever its statements say — the grammar is what is asked of it, not the elements one class
/// of policy requires.
#[tokio::test]
async fn an_attestation_policy_that_is_a_policy_document_reads_back() {
    let router = router();
    let provider_arn = provider(&router).await;
    // Rows: the statement forms an attestation policy is written in — a list of statements, a
    // single statement object, a statement carrying a condition on an attestation claim, and
    // one naming a principal (which an IDENTITY policy would be refused for).
    let rows: [(&str, &str); 4] = [
        (
            "a statement list",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"}]}"#,
        ),
        (
            "a single statement object",
            r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"}}"#,
        ),
        (
            "a statement conditioned on an attestation claim",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:WorkloadAttestation/aws/eks/Namespace":"prod"}}}]}"#,
        ),
        (
            "a statement carrying no action at all",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":"*"}]}"#,
        ),
    ];
    for (row, (case, attestation_policy)) in rows.into_iter().enumerate() {
        let name = format!("attested-{row}");
        let (status, body) =
            create_template(&router, &provider_arn, &name, attestation_policy).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the template must be created, got {status}: {body}"
        );
        let arn = element(&body, "Arn");

        // Read back through a DIFFERENT operation than the write.
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityTemplateAttestationPolicy",
            &[("WorkloadIdentityTemplateArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored policy must read back, got {status}: {read}"
        );
        assert_eq!(
            document_element(&read, "AttestationPolicy"),
            attestation_policy,
            "case {case:?}: expected the policy stored verbatim, got {read}"
        );
        assert_eq!(
            element(&read, "WorkloadIdentityTemplateArn"),
            arn,
            "case {case:?}: expected the template ARN echoed, got {read}"
        );
    }
}

/// RULE: "NoSuchEntityException covers both a template that does not exist and a template that
/// holds no policy", so a template created WITHOUT an attestation policy answers that read as
/// an absence rather than with an empty policy.
#[tokio::test]
async fn a_template_holding_no_attestation_policy_reports_the_absence() {
    let router = router();
    let provider_arn = provider(&router).await;
    let (status, body) = call(
        &router,
        "CreateWorkloadIdentityTemplate",
        &[
            ("Name", "bare-template"),
            ("WorkloadIdentityProviderArn", provider_arn.as_str()),
            ("PathPattern", PATH_PATTERN),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the template must be created without a policy, got {status}: {body}"
    );
    let arn = element(&body, "Arn");

    for (case, template_arn) in [
        ("a template holding no policy", arn.as_str()),
        (
            "a template that does not exist",
            "arn:aws:iam::000000000000:workload-identity-template/never-created",
        ),
    ] {
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityTemplateAttestationPolicy",
            &[("WorkloadIdentityTemplateArn", template_arn)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the absence, got {status}: {read}"
        );
        let code = error_code(&read);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {code:?}: {read}"
        );
    }
}
