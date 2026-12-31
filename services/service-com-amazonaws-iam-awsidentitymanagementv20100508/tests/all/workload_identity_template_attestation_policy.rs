// SPDX-License-Identifier: CC0-1.0

//! The ATTESTATION POLICY a workload identity template holds, end to end over the awsQuery
//! wire: the one its create supplied, and the one a later set
//! (`PutWorkloadIdentityTemplateAttestationPolicy`) supersedes it with.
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
//! The set is an UPSERT — "the operation is an upsert, so any previous policy is superseded"
//! (`PutWorkloadIdentityTemplateAttestationPolicy`) — so the policy the read reports is the one
//! written last, whatever the template held before, and it is held to that same reading of a
//! policy document, plus the one thing a stored pattern decides: "the policy's conditions must
//! fit the template's stored PathPattern" ($AttestationPolicy). The removal "leaves the template
//! itself in place" and "a template that holds no policy returns NoSuchEntityException rather
//! than success" (`DeleteWorkloadIdentityTemplateAttestationPolicy`), so the policy is the only
//! thing a removal forgets and no removal reads as having cleared one that was not there.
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

/// The attestation policy documents the upsert rows below move a template between: the
/// statement forms an attestation policy is written in, so a row's "before" and "after" differ
/// in more than a renamed value. Each condition is keyed on an attestation context key
/// `PATH_PATTERN` renders, which is what a set requires of a policy's conditions.
const POLICY_STATEMENT_LIST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"}]}"#;
const POLICY_SINGLE_STATEMENT: &str = r#"{"Version":"2012-10-17","Statement":{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"}}"#;
const POLICY_CONDITIONED: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:WorkloadAttestation/aws/eks/ClusterName":"payments"}}}]}"#;

/// Set `attestation_policy` on the template at `template_arn`.
async fn put_policy(
    router: &MultiServiceRouter,
    template_arn: &str,
    attestation_policy: &str,
) -> (u16, String) {
    call(
        router,
        "PutWorkloadIdentityTemplateAttestationPolicy",
        &[
            ("WorkloadIdentityTemplateArn", template_arn),
            ("AttestationPolicy", attestation_policy),
        ],
    )
    .await
}

/// Read back the policy the template at `template_arn` holds.
async fn read_policy(router: &MultiServiceRouter, template_arn: &str) -> (u16, String) {
    call(
        router,
        "GetWorkloadIdentityTemplateAttestationPolicy",
        &[("WorkloadIdentityTemplateArn", template_arn)],
    )
    .await
}

/// Create a template named `name`, carrying `attestation_policy` when one is supplied.
async fn create_template_maybe_policy(
    router: &MultiServiceRouter,
    provider_arn: &str,
    name: &str,
    attestation_policy: Option<&str>,
) -> (u16, String) {
    let mut params = vec![
        ("Name", name),
        ("WorkloadIdentityProviderArn", provider_arn),
        ("PathPattern", PATH_PATTERN),
    ];
    if let Some(policy) = attestation_policy {
        params.push(("AttestationPolicy", policy));
    }
    call(router, "CreateWorkloadIdentityTemplate", &params).await
}

/// RULE: setting a template's attestation policy is an UPSERT — "the operation is an upsert, so
/// any previous policy is superseded" (`PutWorkloadIdentityTemplateAttestationPolicy`) — so the
/// document the call supplies becomes the one the policy read reports, whatever the template
/// held before: the policy its create set, a policy an earlier set put there, or none at all.
#[tokio::test]
async fn a_put_supersedes_whatever_policy_the_template_held() {
    let router = router();
    let provider_arn = provider(&router).await;
    // Rows differ along what the rule generalises over: the policy the template held when the
    // set arrived (one from its create, none at all, one an earlier set wrote), how many sets
    // follow one another, and the statement form each document is written in.
    let rows: [(&str, Option<&str>, &[&str]); 4] = [
        (
            "a template created with a policy",
            Some(POLICY_STATEMENT_LIST),
            &[POLICY_SINGLE_STATEMENT],
        ),
        (
            "a template created without one",
            None,
            &[POLICY_CONDITIONED],
        ),
        (
            "a template whose policy was already superseded once",
            Some(POLICY_STATEMENT_LIST),
            &[POLICY_SINGLE_STATEMENT, POLICY_CONDITIONED],
        ),
        (
            "the document the template already holds, set again",
            Some(POLICY_STATEMENT_LIST),
            &[POLICY_STATEMENT_LIST],
        ),
    ];
    for (row, (case, created_with, sets)) in rows.into_iter().enumerate() {
        let name = format!("upsert-{row}");
        let (status, body) =
            create_template_maybe_policy(&router, &provider_arn, &name, created_with).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture template must be created, got {status}: {body}"
        );
        let arn = element(&body, "Arn");

        for (step, attestation_policy) in sets.iter().enumerate() {
            let (status, put) = put_policy(&router, &arn, attestation_policy).await;
            assert_eq!(
                status, 200,
                "case {case:?} set {step}: the policy must be set, got {status}: {put}"
            );

            // Read back through a DIFFERENT operation than the write, so a set that stored
            // nothing cannot pass.
            let (status, read) = read_policy(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?} set {step}: the set policy must read back, got {status}: {read}"
            );
            assert_eq!(
                document_element(&read, "AttestationPolicy"),
                *attestation_policy,
                "case {case:?} set {step}: expected the policy just set, got {read}"
            );
            assert_eq!(
                element(&read, "WorkloadIdentityTemplateArn"),
                arn,
                "case {case:?} set {step}: expected the template ARN echoed, got {read}"
            );
        }

        // The set writes the POLICY and nothing else: the template still reads back with the
        // pattern and the provider its create supplied.
        let (status, template) = call(
            &router,
            "GetWorkloadIdentityTemplate",
            &[("WorkloadIdentityTemplateArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the template must still read back, got {status}: {template}"
        );
        assert_eq!(
            element(&template, "PathPattern"),
            PATH_PATTERN,
            "case {case:?}: expected the template's pattern untouched, got {template}"
        );
        assert_eq!(
            element(&template, "WorkloadIdentityProviderArn"),
            provider_arn,
            "case {case:?}: expected the template's provider untouched, got {template}"
        );
    }
}

/// RULE: the policy a set supplies is held to the same reading of a policy document the create
/// holds its own to — "a policy supplied here is equivalent to one supplied later by
/// PutWorkloadIdentityTemplateAttestationPolicy"
/// (`CreateWorkloadIdentityTemplateRequest$AttestationPolicy`) — so a text that is no policy
/// document is refused with the sentence naming the member and why, and the policy the template
/// already holds stands.
#[tokio::test]
async fn a_set_of_a_text_that_is_no_policy_document_is_refused_and_the_stored_policy_stands() {
    let router = router();
    let provider_arn = provider(&router).await;
    let (status, body) = create_template_maybe_policy(
        &router,
        &provider_arn,
        "policy-stands",
        Some(POLICY_STATEMENT_LIST),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture template must be created, got {status}: {body}"
    );
    let arn = element(&body, "Arn");

    // Rows: how the text fails to be a policy document, and the reason the refusal states —
    // the same class the create's own refusal spans.
    let rows: [(&str, &str, &str); 4] = [
        (
            "an object declaring no statement",
            r#"{"Version":"2012-10-17"}"#,
            "Policy has no statements.",
        ),
        ("an empty object", "{}", "Policy has no statements."),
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
    ];
    for (case, attestation_policy, reason) in rows {
        let (status, refused) = put_policy(&router, &arn, attestation_policy).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "InvalidInput",
            "case {case:?}: expected InvalidInput, got {code:?}: {refused}"
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message,
            format!("Invalid AttestationPolicy: {reason}"),
            "case {case:?}: expected the member named and the reason stated, got {message:?}"
        );

        // The refused set wrote nothing: the template still holds the policy it held before.
        let (status, read) = read_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored policy must still read back, got {status}: {read}"
        );
        assert_eq!(
            document_element(&read, "AttestationPolicy"),
            POLICY_STATEMENT_LIST,
            "case {case:?}: expected the stored policy untouched, got {read}"
        );
    }
}

/// RULE: a template is addressed by its ARN, so an ARN the collection holds no template under
/// names no template to set a policy on and the set is refused as an absent entity rather than
/// creating one.
#[tokio::test]
async fn a_set_addressing_a_template_that_does_not_exist_is_refused() {
    let router = router();
    let provider_arn = provider(&router).await;
    // A template that WAS created and then deleted, so one row addresses an ARN that resolved
    // before and one addresses an ARN that never did.
    let (status, body) =
        create_template_maybe_policy(&router, &provider_arn, "gone-template", None).await;
    assert_eq!(
        status, 200,
        "the fixture template must be created, got {status}: {body}"
    );
    let deleted_arn = element(&body, "Arn");
    let (status, deleted) = call(
        &router,
        "DeleteWorkloadIdentityTemplate",
        &[("WorkloadIdentityTemplateArn", deleted_arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture template must be deleted, got {status}: {deleted}"
    );

    let never_created = format!(
        "arn:aws:iam::{}:workload-identity-template/never-created",
        crate::user_lifecycle::account_id()
    );
    for (case, template_arn, name) in [
        (
            "an ARN no template was ever created under",
            never_created.as_str(),
            "never-created",
        ),
        (
            "the ARN of a template that was deleted",
            deleted_arn.as_str(),
            "gone-template",
        ),
    ] {
        let (status, refused) = put_policy(&router, template_arn, POLICY_STATEMENT_LIST).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status}: {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {code:?}: {refused}"
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message,
            format!("The Workload Identity Template with name {name} cannot be found."),
            "case {case:?}: expected the absent template named, got {message:?}"
        );

        // Nothing was created by the refused set: the ARN still holds no template.
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityTemplate",
            &[("WorkloadIdentityTemplateArn", template_arn)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused set must have stored nothing, got {status}: {read}"
        );
    }
}

/// RULE: "the policy's conditions must fit the template's stored PathPattern. A policy that
/// does not returns InvalidInputException"
/// (`PutWorkloadIdentityTemplateAttestationPolicyRequest$AttestationPolicy`) — the pattern names
/// the attestation context keys the template renders its identifiers from, so a condition keyed
/// on an attestation context key it does not name is refused, while a condition on a key the
/// pattern renders, or on anything that is no attestation context key at all, is served.
#[tokio::test]
async fn a_set_whose_conditions_do_not_fit_the_stored_pattern_is_refused() {
    let router = router();
    let provider_arn = provider(&router).await;
    let (status, body) = create_template_maybe_policy(
        &router,
        &provider_arn,
        "conditioned",
        Some(POLICY_STATEMENT_LIST),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture template must be created, got {status}: {body}"
    );
    let arn = element(&body, "Arn");

    // Rows differ along what the rule generalises over: whether a condition's key is an
    // attestation context key at all, whether the stored pattern renders it, how it is spelled,
    // and which statement of the document carries it. The pattern under test renders exactly
    // one key, `aws:WorkloadAttestation/aws/eks/ClusterName` (`PATH_PATTERN`).
    let rows: [(&str, &str, Option<&str>); 5] = [
        (
            "a condition on the key the pattern renders",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringLike":{"aws:WorkloadAttestation/aws/eks/ClusterName":"pay*"}}}]}"#,
            None,
        ),
        (
            "that key spelled in another case",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:workloadattestation/aws/eks/clustername":"payments"}}}]}"#,
            None,
        ),
        (
            "a condition on no attestation context key at all",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:PrincipalTag/team":"payments"}}}]}"#,
            None,
        ),
        (
            "a condition on an attestation context key the pattern does not render",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:WorkloadAttestation/aws/eks/Namespace":"prod"}}}]}"#,
            Some("aws:WorkloadAttestation/aws/eks/Namespace"),
        ),
        (
            "a second statement conditioning on another source's key",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"},{"Effect":"Deny","Action":"sts:AssumeWorkloadIdentity","Principal":"*","Condition":{"StringEquals":{"aws:WorkloadAttestation/aws/ec2/InstanceId":"i-0123456789abcdef0"}}}]}"#,
            Some("aws:WorkloadAttestation/aws/ec2/InstanceId"),
        ),
    ];
    // What the template holds, so a refused set can be shown to have written nothing.
    let mut held = POLICY_STATEMENT_LIST.to_string();
    for (case, attestation_policy, misfit) in rows {
        let (status, answer) = put_policy(&router, &arn, attestation_policy).await;
        match misfit {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the policy must be set, got {status}: {answer}"
                );
                held = attestation_policy.to_string();
            }
            Some(condition_key) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status}: {answer}"
                );
                let code = error_code(&answer);
                assert_eq!(
                    code, "InvalidInput",
                    "case {case:?}: expected InvalidInput, got {code:?}: {answer}"
                );
                let message = element(&answer, "Message");
                assert_eq!(
                    message,
                    format!(
                        "Invalid AttestationPolicy: The condition key {condition_key} is not \
                         rendered by the template's PathPattern."
                    ),
                    "case {case:?}: expected the condition key named, got {message:?}"
                );
            }
        }

        // Whatever the answer, the policy the template holds is the one last accepted.
        let (status, read) = read_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the held policy must read back, got {status}: {read}"
        );
        assert_eq!(
            document_element(&read, "AttestationPolicy"),
            held,
            "case {case:?}: expected the last accepted policy, got {read}"
        );
    }
}

/// Remove the policy the template at `template_arn` holds.
async fn delete_policy(router: &MultiServiceRouter, template_arn: &str) -> (u16, String) {
    call(
        router,
        "DeleteWorkloadIdentityTemplateAttestationPolicy",
        &[("WorkloadIdentityTemplateArn", template_arn)],
    )
    .await
}

/// RULE: removing a template's attestation policy "leaves the template itself in place. The
/// template admits nothing until a policy is set again"
/// (`DeleteWorkloadIdentityTemplateAttestationPolicy`), so the policy read answers the absence
/// afterwards while the template still reads back, and a later set fills it again.
#[tokio::test]
async fn a_removal_clears_the_policy_and_leaves_the_template_in_place() {
    let router = router();
    let provider_arn = provider(&router).await;
    // Rows differ along where the policy the removal clears came from, and which statement form
    // it was written in.
    let rows: [(&str, Option<&str>, Option<&str>); 3] = [
        (
            "a policy the create supplied",
            Some(POLICY_STATEMENT_LIST),
            None,
        ),
        (
            "a policy a later set supplied",
            None,
            Some(POLICY_SINGLE_STATEMENT),
        ),
        (
            "a policy a set superseded the create's with",
            Some(POLICY_STATEMENT_LIST),
            Some(POLICY_CONDITIONED),
        ),
    ];
    for (row, (case, created_with, then_set)) in rows.into_iter().enumerate() {
        let name = format!("cleared-{row}");
        let (status, body) =
            create_template_maybe_policy(&router, &provider_arn, &name, created_with).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture template must be created, got {status}: {body}"
        );
        let arn = element(&body, "Arn");
        if let Some(policy) = then_set {
            let (status, put) = put_policy(&router, &arn, policy).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture set must succeed, got {status}: {put}"
            );
        }

        let (status, removed) = delete_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the policy must be removed, got {status}: {removed}"
        );

        // The policy is gone: the read answers the absence it answers for a template that was
        // never given one.
        let (status, read) = read_policy(&router, &arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the cleared policy to read as an absence, got {status}: \
             {read}"
        );
        let code = error_code(&read);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {code:?}: {read}"
        );

        // The TEMPLATE is still there, carrying what its create supplied.
        let (status, template) = call(
            &router,
            "GetWorkloadIdentityTemplate",
            &[("WorkloadIdentityTemplateArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the template must stay in place, got {status}: {template}"
        );
        assert_eq!(
            element(&template, "PathPattern"),
            PATH_PATTERN,
            "case {case:?}: expected the template's pattern untouched, got {template}"
        );

        // "Until a policy is set again": a set after the removal fills it once more.
        let (status, put) = put_policy(&router, &arn, POLICY_CONDITIONED).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a policy must be settable again, got {status}: {put}"
        );
        let (status, read) = read_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the newly set policy must read back, got {status}: {read}"
        );
        assert_eq!(
            document_element(&read, "AttestationPolicy"),
            POLICY_CONDITIONED,
            "case {case:?}: expected the policy set after the removal, got {read}"
        );
    }
}

/// The sentence an attestation-policy call addressing a template the collection HOLDS, which
/// carries no policy, is refused with: fixed text naming the POLICY, carrying nothing of the
/// template the request addressed, since the template itself was resolved.
const NO_ATTESTATION_POLICY_ATTACHED: &str =
    "This Workload Identity Template has no attestation policy attached.";

/// RULE: "a template that holds no policy returns NoSuchEntityException rather than success"
/// (`DeleteWorkloadIdentityTemplateAttestationPolicy`), the same code an ARN no template is
/// held under answers — so a removal can never read as having cleared something it did not —
/// and the sentence names the entity that is MISSING: the policy for a template the collection
/// holds, the template for an ARN it holds none under.
#[tokio::test]
async fn a_removal_with_no_policy_to_clear_is_refused() {
    let router = router();
    let provider_arn = provider(&router).await;
    let (status, body) =
        create_template_maybe_policy(&router, &provider_arn, "bare-for-removal", None).await;
    assert_eq!(
        status, 200,
        "the fixture template must be created, got {status}: {body}"
    );
    let bare_arn = element(&body, "Arn");

    // A template whose policy was ALREADY removed, so one row is a template that never held a
    // policy and one is a template that held one and no longer does.
    let (status, body) = create_template_maybe_policy(
        &router,
        &provider_arn,
        "twice-removed",
        Some(POLICY_STATEMENT_LIST),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture template must be created, got {status}: {body}"
    );
    let twice_arn = element(&body, "Arn");
    let (status, removed) = delete_policy(&router, &twice_arn).await;
    assert_eq!(
        status, 200,
        "the fixture removal must succeed, got {status}: {removed}"
    );

    let never_created = format!(
        "arn:aws:iam::{}:workload-identity-template/never-created",
        crate::user_lifecycle::account_id()
    );
    for (case, template_arn, expected) in [
        (
            "a template that never held a policy",
            bare_arn.as_str(),
            NO_ATTESTATION_POLICY_ATTACHED.to_string(),
        ),
        (
            "a template whose policy was already removed",
            twice_arn.as_str(),
            NO_ATTESTATION_POLICY_ATTACHED.to_string(),
        ),
        (
            "an ARN no template is held under",
            never_created.as_str(),
            "The Workload Identity Template with name never-created cannot be found.".to_string(),
        ),
    ] {
        let (status, refused) = delete_policy(&router, template_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status}: {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {code:?}: {refused}"
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the missing entity named, got {message:?}"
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

    for (case, template_arn, expected) in [
        (
            "a template holding no policy",
            arn.as_str(),
            NO_ATTESTATION_POLICY_ATTACHED.to_string(),
        ),
        (
            "a template that does not exist",
            "arn:aws:iam::000000000000:workload-identity-template/never-created",
            "The Workload Identity Template with name never-created cannot be found.".to_string(),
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
        let message = element(&read, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the missing entity named, got {message:?}"
        );
    }
}

/// RULE: a `NoSuchEntity` an attestation-policy call raises names the entity that is MISSING —
/// the POLICY, in fixed text carrying nothing of the template, when the collection holds the
/// template the ARN addresses, and the TEMPLATE, named by the ARN's leaf, when it holds none —
/// so a caller learns whether to attach a policy or to create a template; and a policy a set
/// stores reads back through the read until a removal clears it, after which the policy's own
/// absence is what the read and the removal report.
#[tokio::test]
async fn an_attestation_policy_absence_names_the_missing_entity_across_its_operations() {
    let router = router();
    let provider_arn = provider(&router).await;
    // Rows differ along WHY no policy is there: a template created without one, a template whose
    // created policy was cleared, a template whose SET policy was cleared, and an ARN the
    // collection holds no template under at all.
    let rows: [(&str, Option<&str>, Option<&str>, bool); 4] = [
        ("a template created without a policy", Some("absent-bare"), None, false),
        (
            "a template whose created policy was cleared",
            Some("absent-cleared-create"),
            Some(POLICY_STATEMENT_LIST),
            true,
        ),
        (
            "a template whose set policy was cleared",
            Some("absent-cleared-set"),
            None,
            true,
        ),
        ("an ARN no template is held under", None, None, false),
    ];
    for (case, name, created_policy, clear_first) in rows {
        let template_arn = match name {
            Some(name) => {
                let (status, body) =
                    create_template_maybe_policy(&router, &provider_arn, name, created_policy)
                        .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the fixture template must be created, got {status}: {body}"
                );
                let template_arn = element(&body, "Arn");
                if clear_first {
                    if created_policy.is_none() {
                        let (status, body) =
                            put_policy(&router, &template_arn, POLICY_SINGLE_STATEMENT).await;
                        assert_eq!(
                            status, 200,
                            "case {case:?}: the fixture set must succeed, got {status}: {body}"
                        );
                    }
                    let (status, body) = delete_policy(&router, &template_arn).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: the fixture removal must succeed, got {status}: {body}"
                    );
                }
                template_arn
            }
            None => format!(
                "arn:aws:iam::{}:workload-identity-template/absent-template",
                crate::user_lifecycle::account_id()
            ),
        };
        // The entity the refusal names: the policy for a template the collection holds, the
        // template — by the leaf of the ARN the request carried — for one it does not.
        let expected = match name {
            Some(_) => NO_ATTESTATION_POLICY_ATTACHED.to_string(),
            None => {
                "The Workload Identity Template with name absent-template cannot be found."
                    .to_string()
            }
        };
        // Both operations that address an absent policy answer the same sentence.
        for (operation, (status, refused)) in [
            ("read", read_policy(&router, &template_arn).await),
            ("removal", delete_policy(&router, &template_arn).await),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?} ({operation}): expected HTTP 404, got {status}: {refused}"
            );
            let code = error_code(&refused);
            assert_eq!(
                code, "NoSuchEntity",
                "case {case:?} ({operation}): expected NoSuchEntity, got {code:?}: {refused}"
            );
            let message = element(&refused, "Message");
            assert_eq!(
                message, expected,
                "case {case:?} ({operation}): expected the missing entity named, got {message:?}"
            );
        }
        let Some(_) = name else {
            // An ARN no template is held under names no template to set a policy on either, and
            // the entity its refusal names is that template.
            let (status, refused) = put_policy(&router, &template_arn, POLICY_STATEMENT_LIST).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the set refused, got {status}: {refused}"
            );
            let code = error_code(&refused);
            assert_eq!(
                code, "NoSuchEntity",
                "case {case:?}: expected NoSuchEntity, got {code:?}: {refused}"
            );
            let message = element(&refused, "Message");
            assert_eq!(
                message, expected,
                "case {case:?}: expected the absent template named, got {message:?}"
            );
            continue;
        };
        // A set on a template the collection holds is read back verbatim, and a removal puts the
        // policy's own absence back.
        let (status, body) = put_policy(&router, &template_arn, POLICY_CONDITIONED).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the set must succeed, got {status}: {body}"
        );
        let (status, read) = read_policy(&router, &template_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored policy must read back, got {status}: {read}"
        );
        assert_eq!(
            document_element(&read, "AttestationPolicy"),
            POLICY_CONDITIONED,
            "case {case:?}: expected the policy the set stored, got {read}"
        );
        assert_eq!(
            element(&read, "WorkloadIdentityTemplateArn"),
            template_arn,
            "case {case:?}: expected the template ARN echoed, got {read}"
        );
        let (status, body) = delete_policy(&router, &template_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the removal must succeed, got {status}: {body}"
        );
        let (status, refused) = read_policy(&router, &template_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the absence after the removal, got {status}: {refused}"
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message, NO_ATTESTATION_POLICY_ATTACHED,
            "case {case:?}: expected the policy's own absence, got {message:?}"
        );
    }
}
