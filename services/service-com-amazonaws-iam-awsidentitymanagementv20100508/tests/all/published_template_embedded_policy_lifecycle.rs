// SPDX-License-Identifier: CC0-1.0

//! The inline policies a PUBLISHED role template embeds, from the acquisition that creates
//! the role through to the delete that removes it, end to end over the awsQuery wire.
//!
//! RULE: a role template an AWS service publishes resolves in every account without anything
//! having recorded it — "indicates that the role template is managed by an Amazon Web Services
//! service" (`RoleTemplateVersion$ManagedByType`, whose `managedByTypeType` declares the single
//! value `Service`) and no operation of this API creates one — so `AcquireRole` naming one
//! creates the role that template version describes, at the template's own path, and embeds
//! "a list of inline policy templates that the service embeds in roles that you create from
//! this template" (`RoleTemplateVersion$InlinePolicyTemplates`) in it, each name and document
//! rendered through the template's `@{parameter}` substitution. Those policies are then the
//! ones the role's own readers report, the ones a delete removes and the ones that go with the
//! role: `GetRolePolicy` answers 200 with the rendered document for every (role, policy) pair
//! the template embedded, `DeleteRolePolicy` removes one, and `DeleteRole` then deletes the
//! role itself. An ARN no service publishes a template under is the only thing
//! `NoSuchEntityException` answers here.
//!
//! The rows are EVERY entry of the published catalog that embeds an inline policy
//! (`state::PUBLISHED_ROLE_TEMPLATES`): the Amazon RDS snapshot-export role, the AWS Secrets
//! Manager rotation role and the Amazon Cognito Sync identity-pool push-synchronization role.
//! They differ along what the rule generalises over: the publishing service, the path the
//! template files the role under, how many parameters the rendering resolves and which of them
//! the request supplies rather than leaving to a published default, and whether the embedded
//! document names a resource the acquisition parameterises or the wildcard. What each row
//! expects is read from the CATALOG entry rather than written out again, so an entry whose
//! patterns change fails here rather than agreeing with itself.
//!
//! The awsQuery harness (`call`, `element`, `document_element`, `error_code`,
//! `router_with_engine`) is the one `tests/all/user_lifecycle.rs` owns, and `acquire` (the
//! `ReplacementValues` map encoding) is `tests/all/role_template_acquisition.rs`'s.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::role_template_acquisition::acquire;
use crate::user_lifecycle::{call, document_element, element, error_code, router_with_engine};

/// The replacement values one row acquires its role with: the parameter name and the single
/// value supplied for it.
///
/// Every value is one the parameter's own type admits — an account number for an account, a
/// bucket name for a bucket, a key's ARN for a key — because what the rows differ along is the
/// template being acquired, not whether a value fits its parameter.
type Values = &'static [(&'static str, &'static [&'static str])];

/// One row: a published template that embeds an inline policy, and the values its rendering
/// resolves.
struct Row {
    /// The publishing service and the template's name, as the catalog carries them.
    managed_by_value: &'static str,
    template_name: &'static str,
    /// The replacement values the acquisition supplies.
    values: Values,
    /// The role name the rendering produces from `values`, which is also the name the
    /// embedded policies are read under.
    role_name: &'static str,
}

/// The published templates that embed an inline policy, one row each.
const ROWS: &[Row] = &[
    Row {
        managed_by_value: "cognito-sync.amazonaws.com",
        template_name: "AmazonCognitoIdentityPoolPushSynchronizationRoleTemplate",
        values: &[
            ("RoleName", &["cognito-push-sync-role"]),
            ("accountId", &["111122223333"]),
            // A LIST-typed parameter, supplied with the several values an identity pool
            // registers: the embedded policy narrows the publish grant to exactly them.
            (
                "platformApplications",
                &["app/GCM/pool-android", "app/APNS/pool-ios"],
            ),
            ("region", &["us-east-1"]),
        ],
        role_name: "cognito-push-sync-role",
    },
    Row {
        managed_by_value: "rds.amazonaws.com",
        template_name: "AmazonRDSExportToS3RoleTemplate",
        values: &[
            ("RoleName", &["rds-export-role"]),
            ("accountId", &["111122223333"]),
            ("bucketName", &["export-bucket.example"]),
        ],
        role_name: "rds-export-role",
    },
    Row {
        managed_by_value: "secretsmanager.amazonaws.com",
        template_name: "AWSSecretsManagerRotationRoleTemplate",
        // Only the required parameters are supplied, so the rest of this template's rendering
        // comes from the defaults the publisher states for them.
        values: &[
            ("RoleName", &["secrets-rotation-role"]),
            ("accountId", &["111122223333"]),
        ],
        role_name: "secrets-rotation-role",
    },
];

impl Row {
    /// The catalog entry this row acquires, found by the identity its ARN is built from, so a
    /// row naming a template the catalog does not carry fails loudly rather than silently
    /// testing nothing.
    fn published(&self) -> &'static state::PublishedRoleTemplate {
        state::PUBLISHED_ROLE_TEMPLATES
            .iter()
            .find(|template| {
                template.managed_by_value == self.managed_by_value
                    && template.template_name == self.template_name
            })
            .unwrap_or_else(|| {
                panic!(
                    "the published catalog must carry {}/{}",
                    self.managed_by_value, self.template_name
                )
            })
    }

    /// The values this row's rendering resolves, as the substitution reads them: the values
    /// the request supplies, and the published default of every parameter it leaves out.
    fn rendered(&self) -> std::collections::BTreeMap<String, String> {
        let mut rendered = std::collections::BTreeMap::new();
        for parameter in self.published().parameters {
            let supplied = self
                .values
                .iter()
                .find(|(name, _)| *name == parameter.name)
                .map(|(_, values)| values.join(","));
            if let Some(value) = supplied.or_else(|| parameter.default_value.map(str::to_string)) {
                rendered.insert(parameter.name.to_string(), value);
            }
        }
        rendered
    }
}

/// One `GetRolePolicy` call.
async fn get_role_policy(
    router: &MultiServiceRouter,
    role_name: &str,
    policy_name: &str,
) -> (u16, String) {
    call(
        router,
        "GetRolePolicy",
        &[("RoleName", role_name), ("PolicyName", policy_name)],
    )
    .await
}

/// RULE: acquiring a published template creates the role it describes and embeds the inline
/// policies it publishes, each rendered with the acquisition's values; those policies are what
/// the role's reader reports, what a delete removes, and what goes with the role.
#[tokio::test]
async fn a_published_template_embeds_the_inline_policies_its_roles_are_read_and_deleted_with() {
    for row in ROWS {
        let case = format!("{}/{}", row.managed_by_value, row.template_name);
        // One account per row, so no row reads a role another row created.
        let (router, _engine) = router_with_engine();
        let published = row.published();
        let template_arn = published.arn();
        let rendered = row.rendered();

        let (status, created) = acquire(&router, None, &template_arn, None, row.values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published template must create its role, got {status}: {created}"
        );
        assert_eq!(
            element(&created, "RoleName"),
            row.role_name,
            "case {case:?}: expected the name the template renders, got {:?}",
            element(&created, "RoleName")
        );
        assert_eq!(
            element(&created, "Path"),
            published.role_path_pattern,
            "case {case:?}: expected the template's own path, got {:?}",
            element(&created, "Path")
        );

        // The role the acquisition created is the one the role reads report.
        let (status, read) = call(&router, "GetRole", &[("RoleName", row.role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created role must be readable, got {status}: {read}"
        );
        assert_eq!(
            element(&read, "Arn"),
            element(&created, "Arn"),
            "case {case:?}: the read must report the role the acquisition answered with, got {:?}",
            element(&read, "Arn")
        );

        // The policies the template embeds: each one is read back under the name the template
        // publishes, carrying that template's document rendered with this row's values.
        assert!(
            !published.inline_policies.is_empty(),
            "case {case:?}: the row must name a template that embeds an inline policy"
        );
        for embedded in published.inline_policies {
            let policy_name = state::substitute_parameters(embedded.policy_name, &rendered);
            let expected = state::substitute_parameters(embedded.policy_document, &rendered);
            let (status, body) = get_role_policy(&router, row.role_name, &policy_name).await;
            assert_eq!(
                status, 200,
                "case {case:?}/{policy_name}: the embedded policy must be readable, got \
                 {status}: {body}"
            );
            assert_eq!(
                document_element(&body, "PolicyDocument"),
                expected,
                "case {case:?}/{policy_name}: expected the rendered document {expected:?}, got \
                 {:?}",
                document_element(&body, "PolicyDocument")
            );

            // The delete removes exactly that policy, and the read then reports it absent.
            let (status, body) = call(
                &router,
                "DeleteRolePolicy",
                &[("RoleName", row.role_name), ("PolicyName", &policy_name)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}/{policy_name}: the embedded policy must be deletable, got \
                 {status}: {body}"
            );
            let (status, body) = get_role_policy(&router, row.role_name, &policy_name).await;
            assert_eq!(
                status, 404,
                "case {case:?}/{policy_name}: a deleted policy must be gone, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "NoSuchEntity",
                "case {case:?}/{policy_name}: expected the modelled awsQuery code, got {body}"
            );
        }

        // With its embedded policies gone the role itself is deleted, and the account holds it
        // no longer.
        let (status, body) = call(&router, "DeleteRole", &[("RoleName", row.role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the acquired role must be deletable, got {status}: {body}"
        );
        let (status, body) = call(&router, "GetRole", &[("RoleName", row.role_name)]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a deleted role must be gone, got {status}: {body}"
        );
    }
}

/// RULE, the other half: `NoSuchEntityException` is for an ARN in the role-template namespace
/// that no service publishes a template under and nothing in the account recorded — never for
/// one the catalog carries.
///
/// The rows differ along how the addressed template misses the catalog: the publishing service
/// of a real entry with another template's name, a real template's name under another
/// publisher, and a minor version no published template carries.
#[tokio::test]
async fn only_an_arn_the_catalog_does_not_carry_is_refused_as_a_missing_template() {
    let (router, _engine) = router_with_engine();

    let rows: Vec<(String, String, Option<i32>)> = vec![
        (
            "a name no publisher carries".to_string(),
            "arn:aws:iam::aws:role-template/cognito-sync.amazonaws.com/NoSuchRoleTemplate:1"
                .to_string(),
            None,
        ),
        (
            "a published name under another publisher".to_string(),
            "arn:aws:iam::aws:role-template/sns.amazonaws.com/\
             AmazonCognitoIdentityPoolPushSynchronizationRoleTemplate:1"
                .to_string(),
            None,
        ),
        (
            "a major version nothing publishes".to_string(),
            "arn:aws:iam::aws:role-template/cognito-sync.amazonaws.com/\
             AmazonCognitoIdentityPoolPushSynchronizationRoleTemplate:2"
                .to_string(),
            None,
        ),
        (
            "a minor version the published template does not carry".to_string(),
            "arn:aws:iam::aws:role-template/cognito-sync.amazonaws.com/\
             AmazonCognitoIdentityPoolPushSynchronizationRoleTemplate:1"
                .to_string(),
            Some(7),
        ),
    ];

    for (case, template_arn, minor_version) in rows {
        let (status, body) = acquire(
            &router,
            None,
            &template_arn,
            minor_version,
            &[("RoleName", &["unreachable-role"])],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the missing template to be refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected the modelled awsQuery code, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            format!("Role template not found: {template_arn}"),
            "case {case:?}: expected the sentence naming the template the request addressed, \
             got {:?}",
            element(&body, "Message")
        );
    }
}
