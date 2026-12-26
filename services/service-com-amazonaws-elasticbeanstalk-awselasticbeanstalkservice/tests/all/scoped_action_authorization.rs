// SPDX-License-Identifier: CC0-1.0

//! WHICH resources a scoped principal may act on, and under WHICH conditions, driven
//! end to end over this service's awsQuery surface with the IAM service mounted beside
//! it on one shared engine.
//!
//! RULE: every action of this service is decided against the identity-based IAM
//! policies in force on the principal the request's access key id speaks for, as
//! `elasticbeanstalk:<OperationName>` on the ARN of the resource the REQUEST
//! addresses and with the condition keys that request carries — the application the
//! resource is in (`elasticbeanstalk:InApplication`), the solution stack it is created
//! from (`elasticbeanstalk:FromSolutionStack`) and the tags the request passes
//! (`aws:RequestTag/<key>`, `aws:TagKeys`) — BEFORE the handler reads or writes
//! anything. A request no statement in force allows is refused `AccessDenied` with
//! HTTP 403 and IAM's own sentence, and performs nothing; and a LISTING — which
//! addresses the whole COLLECTION of the resources it reports rather than one of
//! them — reports nothing at all when the policies do not allow the action on that
//! collection.
//!
//! The rows span what the rule generalises over: the operation (a create, a read and a
//! listing), the kind of resource the ARN names (a saved configuration, an application
//! version, a platform version), and WHAT the grant is scoped by (one resource ARN, an
//! ARN pattern, each of the three condition keys, and the value the request carries for
//! one of them).
//!
//! The role, its policies and the session live in the IAM store of the SAME shared
//! engine — the records `iam:CreateRole`, `iam:PutRolePolicy` and `sts:AssumeRole`
//! write — so the documents under test are the ones that service holds and the
//! principal is the one the credential was minted for. The seeding is
//! [`crate::request_authorization`]'s, the one place this crate's suites record that
//! role and session.

use crate::lifecycle::{account, Emulator, TEST_REGION};
use crate::request_authorization::{given_role_policy, given_session, session_arn, SESSION_KEY_ID};

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The two applications every row works in: the one a scoped grant names, and another.
const GRANTED_APPLICATION: &str = "scoped-granted-app";
const OTHER_APPLICATION: &str = "scoped-other-app";

/// The ARN of the saved configuration `template` of `application`, as this service
/// builds it.
fn template_arn(application: &str, template: &str) -> String {
    format!(
        "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:configurationtemplate/{application}/{template}",
        account()
    )
}

/// The ARN of the version `label` of `application`.
fn version_arn(application: &str, label: &str) -> String {
    format!(
        "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:applicationversion/{application}/{label}",
        account()
    )
}

/// The ARN of `application` — the value of `elasticbeanstalk:InApplication` for a
/// resource inside it.
fn application_arn(application: &str) -> String {
    format!(
        "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:application/{application}",
        account()
    )
}

/// The ARN of the solution stack `name` — the value of
/// `elasticbeanstalk:FromSolutionStack` for a configuration created from it. A solution
/// stack is published by the service rather than held by an account, so the ARN names
/// no account.
fn solution_stack_arn(name: &str) -> String {
    format!("arn:aws:elasticbeanstalk:{TEST_REGION}::solutionstack/{name}")
}

/// The two published solution stacks the `FromSolutionStack` rows are about, read off
/// the service's own catalog so no row transcribes a platform name.
fn published_stacks() -> (String, String) {
    let mut names = service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice::state::SOLUTION_STACKS
        .iter()
        .map(|stack| stack.name());
    (
        names.next().expect("the catalog publishes a solution stack"),
        names
            .next()
            .expect("the catalog publishes a second solution stack"),
    )
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, scoped
/// by nothing but the role's own policies.
fn given_scoped_session(emulator: &Emulator) {
    given_session(emulator, iam::SessionPolicies::default());
}

/// A document allowing `action` on `resource` alone.
fn allow_on(action: &str, resource: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{resource}"}}]}}"#
    )
}

/// A document allowing `action` on every resource only under `condition`.
fn allow_under(action: &str, condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*","Condition":{condition}}}]}}"#
    )
}

/// The sentence IAM refuses an unauthorized request with, for `action` on `resource`.
fn not_authorized(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: elasticbeanstalk:{action} on resource: {resource}",
        session_arn()
    )
}

/// An emulator with IAM beside this service, the session seeded, `document` in force on
/// its role, and the two fixture applications created by the ACCOUNT's own credential —
/// which holds no policies, so the fixtures are not what the row is deciding.
async fn given(document: &str) -> Emulator {
    let emulator = Emulator::with_identity_services();
    given_scoped_session(&emulator);
    given_role_policy(&emulator, Some(document));
    for application in [GRANTED_APPLICATION, OTHER_APPLICATION] {
        let created = emulator
            .call("CreateApplication", &[("ApplicationName", application)])
            .await;
        assert_eq!(
            created.status, 200,
            "the fixture application {application} must be created, got {} and body {}",
            created.status, created.body
        );
    }
    emulator
}

/// Assert that `answer` is the 403 `AccessDenied` refusal of `action` on `resource`.
fn assert_refused(case: &str, answer: &crate::lifecycle::Answer, action: &str, resource: &str) {
    assert_eq!(
        answer.status, 403,
        "case {case:?}: expected the call to be refused with HTTP 403, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "AccessDenied",
        "case {case:?}: expected the AccessDenied code, got body {}",
        answer.body
    );
    assert_eq!(
        answer.error_message(),
        not_authorized(action, resource),
        "case {case:?}: expected IAM's refusal naming the principal, the action and the \
         resource, got {:?}",
        answer.error_message()
    );
}

/// Create the saved configuration `template` in `application` as the scoped session,
/// naming `stack` and passing `tags`.
async fn create_template_as_session(
    emulator: &Emulator,
    application: &str,
    template: &str,
    stack: &str,
) -> crate::lifecycle::Answer {
    emulator
        .call_as(
            SESSION_KEY_ID,
            TEST_REGION,
            "CreateConfigurationTemplate",
            &[
                ("ApplicationName", application),
                ("TemplateName", template),
                ("SolutionStackName", stack),
            ],
        )
        .await
}

/// RULE: a grant scoped to ONE resource ARN covers that resource's calls and no
/// sibling's — asserted on a read (`DescribeConfigurationSettings`), where a caller
/// outside the grant learns nothing about the resource.
#[tokio::test]
async fn a_grant_on_one_resource_arn_covers_that_resource_alone() {
    let granted_template = "scoped-granted-template";
    let other_template = "scoped-other-template";
    let emulator = given(&allow_on(
        "elasticbeanstalk:DescribeConfigurationSettings",
        &template_arn(GRANTED_APPLICATION, granted_template),
    ))
    .await;
    let (stack, _) = published_stacks();
    // Both saved configurations exist, created by the account's own credential.
    for (application, template) in [
        (GRANTED_APPLICATION, granted_template),
        (GRANTED_APPLICATION, other_template),
    ] {
        let created = emulator
            .call(
                "CreateConfigurationTemplate",
                &[
                    ("ApplicationName", application),
                    ("TemplateName", template),
                    ("SolutionStackName", stack.as_str()),
                ],
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the fixture template {template} must be created, got {} and body {}",
            created.status, created.body
        );
    }

    // (case, the template read, whether the read is served)
    let rows: &[(&str, &str, bool)] = &[
        ("the template the grant names", granted_template, true),
        ("another template of the same application", other_template, false),
    ];
    for (case, template, served) in rows {
        let answer = emulator
            .call_as(
                SESSION_KEY_ID,
                TEST_REGION,
                "DescribeConfigurationSettings",
                &[
                    ("ApplicationName", GRANTED_APPLICATION),
                    ("TemplateName", template),
                ],
            )
            .await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the read to be served, got {} and body {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.value("ConfigurationSettings/member/TemplateName"),
                Some(*template),
                "case {case:?}: expected the configuration set of that template, got body {}",
                answer.body
            );
            continue;
        }
        assert_refused(
            case,
            &answer,
            "DescribeConfigurationSettings",
            &template_arn(GRANTED_APPLICATION, template),
        );
        // And the refused read reported NO configuration set at all.
        assert!(
            answer.value("ConfigurationSettings/member/TemplateName").is_none(),
            "case {case:?}: a refused read reports no configuration set, got body {}",
            answer.body
        );
    }
}

/// RULE: `elasticbeanstalk:InApplication` decides a create against the application the
/// resource it creates is in — asserted over the two creates that make a resource
/// inside an application.
#[tokio::test]
async fn the_in_application_condition_decides_which_application_a_create_may_be_made_in() {
    let condition = format!(
        r#"{{"ArnEquals":{{"elasticbeanstalk:InApplication":"{}"}}}}"#,
        application_arn(GRANTED_APPLICATION)
    );
    let document = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":["elasticbeanstalk:CreateConfigurationTemplate","elasticbeanstalk:CreateApplicationVersion"],"Resource":"*","Condition":{condition}}}]}}"#
    );
    let emulator = given(&document).await;
    let (stack, _) = published_stacks();

    // (case, the application the create is made in, whether it is served)
    let rows: &[(&str, &str, bool)] = &[
        ("the application the condition names", GRANTED_APPLICATION, true),
        ("another application", OTHER_APPLICATION, false),
    ];
    for (case, application, served) in rows {
        let template = "in-application-template";
        let answer = create_template_as_session(&emulator, application, template, &stack).await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} and body {}",
                answer.status, answer.body
            );
        } else {
            assert_refused(
                case,
                &answer,
                "CreateConfigurationTemplate",
                &template_arn(application, template),
            );
        }

        // The same condition decides the OTHER create of a resource inside an
        // application, which is what makes this a rule rather than one handler's check.
        let label = "in-application-version";
        let version = emulator
            .call_as(
                SESSION_KEY_ID,
                TEST_REGION,
                "CreateApplicationVersion",
                &[
                    ("ApplicationName", application),
                    ("VersionLabel", label),
                ],
            )
            .await;
        if *served {
            assert_eq!(
                version.status, 200,
                "case {case:?}: expected the version create to be served, got {} and body {}",
                version.status, version.body
            );
        } else {
            assert_refused(
                case,
                &version,
                "CreateApplicationVersion",
                &version_arn(application, label),
            );
        }

        // Nothing a refused create names exists afterwards: the decision is taken
        // before the handler writes.
        let described = emulator
            .call(
                "DescribeApplicationVersions",
                &[
                    ("ApplicationName", application),
                    ("VersionLabels.member.1", label),
                ],
            )
            .await;
        assert_eq!(
            described.value("ApplicationVersions/member/VersionLabel").is_some(),
            *served,
            "case {case:?}: a refused create must record nothing, got body {}",
            described.body
        );
    }
}

/// RULE: `elasticbeanstalk:FromSolutionStack` decides a configuration create against
/// the solution stack it is created from.
#[tokio::test]
async fn the_from_solution_stack_condition_decides_which_stack_a_configuration_may_name() {
    let (granted_stack, other_stack) = published_stacks();
    let condition = format!(
        r#"{{"ArnEquals":{{"elasticbeanstalk:FromSolutionStack":"{}"}}}}"#,
        solution_stack_arn(&granted_stack)
    );
    let emulator = given(&allow_under(
        "elasticbeanstalk:CreateConfigurationTemplate",
        &condition,
    ))
    .await;

    // (case, the stack the create names, whether it is served)
    let rows: &[(&str, &str, bool)] = &[
        ("the stack the condition names", granted_stack.as_str(), true),
        ("another published stack", other_stack.as_str(), false),
    ];
    for (case, stack, served) in rows {
        let template = match served {
            true => "from-stack-granted",
            false => "from-stack-refused",
        };
        let answer =
            create_template_as_session(&emulator, GRANTED_APPLICATION, template, stack).await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} and body {}",
                answer.status, answer.body
            );
        } else {
            assert_refused(
                case,
                &answer,
                "CreateConfigurationTemplate",
                &template_arn(GRANTED_APPLICATION, template),
            );
        }
        // The refused create left no saved configuration behind.
        let settings = emulator
            .call(
                "DescribeConfigurationSettings",
                &[
                    ("ApplicationName", GRANTED_APPLICATION),
                    ("TemplateName", template),
                ],
            )
            .await;
        assert_eq!(
            settings.status == 200,
            *served,
            "case {case:?}: a refused create must record no template, got body {}",
            settings.body
        );
    }
}

/// RULE: `aws:RequestTag/<key>` decides a create against the tags the request itself
/// passes, so tag-on-create governance admits the value the grant names and refuses
/// every other — including a create that passes no tag at all.
#[tokio::test]
async fn the_request_tag_condition_decides_which_tags_a_create_may_pass() {
    let tag_key = "team";
    let granted_value = "platform";
    let condition =
        format!(r#"{{"StringEquals":{{"aws:RequestTag/{tag_key}":"{granted_value}"}}}}"#);
    let emulator = given(&allow_under(
        "elasticbeanstalk:CreateApplicationVersion",
        &condition,
    ))
    .await;

    // (case, the tag value the create passes, whether it is served)
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("the tag value the condition names", Some(granted_value), true),
        ("another value under the same key", Some("search"), false),
        ("no tag at all", None, false),
    ];
    for (case, value, served) in rows {
        let label = match value {
            Some(value) => format!("tagged-{value}"),
            None => "untagged".to_string(),
        };
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", GRANTED_APPLICATION),
            ("VersionLabel", label.as_str()),
        ];
        if let Some(value) = value {
            params.push(("Tags.member.1.Key", tag_key));
            params.push(("Tags.member.1.Value", value));
        }
        let answer = emulator
            .call_as(
                SESSION_KEY_ID,
                TEST_REGION,
                "CreateApplicationVersion",
                &params,
            )
            .await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} and body {}",
                answer.status, answer.body
            );
            continue;
        }
        assert_refused(
            case,
            &answer,
            "CreateApplicationVersion",
            &version_arn(GRANTED_APPLICATION, &label),
        );
    }
}

/// The `PlatformArn` values `ListPlatformVersions` reports for this caller.
async fn listed_platforms(emulator: &Emulator, access_key_id: &str) -> Vec<String> {
    let answer = emulator
        .call_as(access_key_id, TEST_REGION, "ListPlatformVersions", &[])
        .await;
    assert_eq!(
        answer.status, 200,
        "expected 200 from ListPlatformVersions, got {} and body {}",
        answer.status, answer.body
    );
    answer
        .values_at("PlatformSummaryList/member/PlatformArn")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// RULE: a listing addresses the WHOLE collection of the resources it reports, so the
/// action is decided against that collection: a caller whose grant does not cover it
/// reports an empty list rather than the catalog, and one whose grant does covers every
/// resource in it.
#[tokio::test]
async fn a_listing_is_decided_against_the_collection_it_addresses() {
    let unscoped = Emulator::with_identity_services();
    given_scoped_session(&unscoped);
    given_role_policy(&unscoped, Some(&allow_on("elasticbeanstalk:*", "*")));
    let every = listed_platforms(&unscoped, SESSION_KEY_ID).await;
    assert!(
        every.len() > 1,
        "case \"an unscoped grant\": expected the published catalog to list platform versions, \
         got {every:?}"
    );
    // A platform name the published catalog does carry, taken from the catalog itself
    // so the rows below name no platform of their own.
    let listed_name = |arn: &str| {
        arn.rsplit_once('/')
            .and_then(|(head, _)| head.rsplit_once('/').map(|(_, name)| name.to_string()))
            .unwrap_or_default()
    };
    let published_name = listed_name(&every[0]);
    assert!(
        !published_name.is_empty(),
        "case \"an unscoped grant\": expected a platform name in {:?}",
        every[0]
    );

    // (case, the resource the grant is scoped to, how many versions are listed)
    let rows: Vec<(&str, String, usize)> = vec![
        (
            "a grant on every platform version of this Region",
            format!("arn:aws:elasticbeanstalk:{TEST_REGION}::platform/*"),
            every.len(),
        ),
        (
            "a grant on every resource of this service",
            "arn:aws:elasticbeanstalk:*:*:*".to_string(),
            every.len(),
        ),
        (
            // A grant on SOME platform ARNs does not allow the action on the collection
            // a listing addresses, so the listing reports nothing.
            "a grant on one published platform's versions",
            format!("arn:aws:elasticbeanstalk:{TEST_REGION}::platform/{published_name}/*"),
            0,
        ),
        (
            // The published platform versions belong to Elastic Beanstalk rather than
            // to the account, so their ARNs name no account: a grant written over this
            // ACCOUNT's platform ARNs covers neither them nor the collection.
            "a grant on this account's platform ARNs",
            format!(
                "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:platform/*",
                account()
            ),
            0,
        ),
        (
            "a grant on another Region's platform versions",
            "arn:aws:elasticbeanstalk:eu-central-1::platform/*".to_string(),
            0,
        ),
    ];
    for (case, resource, expected) in rows {
        let emulator = Emulator::with_identity_services();
        given_scoped_session(&emulator);
        given_role_policy(
            &emulator,
            Some(&allow_on("elasticbeanstalk:ListPlatformVersions", &resource)),
        );
        let listed = listed_platforms(&emulator, SESSION_KEY_ID).await;
        assert_eq!(
            listed.len(),
            expected,
            "case {case:?}: expected {expected} platform version(s) listed, got {} ({:?})",
            listed.len(),
            listed.iter().take(3).collect::<Vec<&String>>()
        );
        assert!(
            listed.iter().all(|arn| every.contains(arn)),
            "case {case:?}: a listing reports only versions the catalog publishes, got {listed:?}"
        );
    }
}
