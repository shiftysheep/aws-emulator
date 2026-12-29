// SPDX-License-Identifier: CC0-1.0

//! WHO MAY TURN OFF Default Host Management Configuration (DHMC) for the account and Region.
//!
//! RULE under test: **the deregistration of DHMC is a signed call decided against the CALLER's
//! own identity-based policies before anything is written, about the account-wide resource of
//! this service — `arn:aws:ssm:<region>:<account>:*`, the resource an action published with no
//! resource type is decided against — so a principal no readable document allows the action to
//! is refused `AccessDeniedException` (HTTP 400) naming the principal, the action, that
//! resource and the rule that withheld the grant, and the registration it would have removed
//! still stands.**
//!
//! Why it matters beyond the refusal: DHMC is what makes every EC2 instance of the account a
//! managed node. A read-only principal that can switch it off takes the whole account's nodes
//! out of management, and a policy test written around that denial passes wrongly against an
//! emulator that serves the call.
//!
//! Every case goes through the front door: `AmazonSSM.<Operation>` over `awsJson1_1`, signed
//! with the access key id of the principal under test, with the roles and their policies made
//! through IAM's own `awsQuery` operations and the sessions minted by STS's `AssumeRole`.
//!
//! The rows differ along what the policy in force SAYS — nothing at all, the account's own
//! ambient credential, a grant of the READ of the setting alone (the grant the operation's own
//! documented permissions start from), a grant of the deregistration itself, every action of
//! this service on every resource, every action on the account-wide resource, a grant scoped
//! to one parameter's ARN (which cannot cover an action that takes no resource type), and a
//! grant of everything with an explicit deny of this action on top.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::identity_refusal::{not_authorized, ssm_action, Decided};
use crate::just_in_time_node_access::{assumed_role, call_as, emulator, query, Principal};
use crate::parameter_store::{call, error_code, error_message, ACCOUNT, REGION};

/// The operation under test, and the read of the same setting its own documented permissions
/// name beside it.
const DEREGISTER: &str = "DeregisterDefaultHostManagementConfiguration";
const GET_SETTING: &str = "GetServiceSetting";

/// The `SettingId` a DHMC registration lives under.
const SETTING_ID: &str = "/ssm/managed-instance/default-ec2-instance-management-role";

/// The value that setting reports while the account has registered no role.
const UNSET_VALUE: &str = "$None";

/// The role a `SELF_MANAGED` registration registers in these rows.
const ROLE_NAME: &str = "DHMCDeregistrationRole";

/// The access key id the account's own published credential presents: neither IAM nor STS
/// holds a record for it, so it resolves to the account's ambient identity, which carries no
/// identity-based policy to bound.
const ACCOUNT_KEY: &str = "AKIDTEST";

/// The resource an action that takes no resource type is decided against: every resource of
/// this service in the Region, the resource field spelled with IAM's own wildcard.
fn every_resource() -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:*")
}

/// The ARN of the role the rows register.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{ROLE_NAME}")
}

/// Create the role a registration needs: one IAM holds whose trust policy admits this
/// service's own principal, because that is what a registration requires — "This IAM role must
/// provide AssumeRole permissions for the Amazon Web Services Systems Manager service principal
/// ssm.amazonaws.com".
async fn given_role(router: &MultiServiceRouter) {
    let trust = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
         \"Principal\":{\"Service\":\"ssm.amazonaws.com\"},\
         \"Action\":\"sts:AssumeRole\"}]}"
        .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
}

/// Register DHMC with the account's own credential — the caller no document bounds — so the
/// rows below start from an account that HAS a registration to remove.
async fn given_registered(router: &MultiServiceRouter) {
    let (status, answered) = call(
        router,
        "RegisterDefaultHostManagementConfiguration",
        &json!({ "PermissionModel": "SELF_MANAGED", "RoleArn": role_arn(), "Overwrite": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the registration must stand before a deregistration is decided, got {status} {answered}"
    );
}

/// What `GetServiceSetting` reports the DHMC setting's value as, read with the account's own
/// credential.
async fn registered_role(router: &MultiServiceRouter) -> String {
    let (status, answered) = call(router, GET_SETTING, &json!({ "SettingId": SETTING_ID })).await;
    assert_eq!(
        status, 200,
        "the setting must be readable, got {status} {answered}"
    );
    answered["ServiceSetting"]["SettingValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE: the deregistration is decided against the account-wide resource of this service, so
/// only a document covering every resource allows it — and a principal allowed only to READ the
/// setting is refused.
#[tokio::test]
async fn the_deregistration_is_decided_against_every_resource_of_the_region() {
    let router = emulator();
    given_role(&router).await;

    // Only the READ of the setting: the grant this operation's own documented permissions start
    // from, and the one the rows prove does not carry the removal.
    let allow_the_read = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"ssm:GetServiceSetting","Resource":"*"}]}"#;
    // The deregistration itself, on every resource.
    let allow_the_deregistration = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":["ssm:GetServiceSetting","{}"],"Resource":"*"}}]}}"#,
        ssm_action(DEREGISTER)
    );
    // Every action of this service on every resource: the grant an administrator carries.
    let allow_everything = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"ssm:*","Resource":"*"}]}"#;
    // The same actions on the account-wide resource of THIS service, spelled as an ARN: the
    // narrowest statement that still covers an action taking no resource type.
    let allow_the_account_wide_resource = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":"ssm:*","Resource":"{}"}}]}}"#,
        every_resource()
    );
    // The same actions on ONE parameter's ARN: a statement scoped to one record, which cannot
    // cover an action that takes no resource type.
    let allow_one_parameter = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
        "Action":"ssm:*","Resource":"arn:aws:ssm:{REGION}:{ACCOUNT}:parameter/held"}}]}}"#
    );
    // A grant of everything with an explicit deny of this action on top of it.
    let deny_the_deregistration = format!(
        r#"{{"Version":"2012-10-17","Statement":[
        {{"Effect":"Allow","Action":"ssm:*","Resource":"*"}},
        {{"Effect":"Deny","Action":"{}","Resource":"*"}}]}}"#,
        ssm_action(DEREGISTER)
    );

    // (why, the principal, what the rule says about the deregistration)
    let rows: Vec<(&str, Principal, Decided)> = vec![
        (
            "the account's own published credential, which holds no identity policy",
            Principal {
                access_key_id: ACCOUNT_KEY.to_string(),
                arn: format!("arn:aws:iam::{ACCOUNT}:root"),
            },
            Decided::Served,
        ),
        (
            "a session carrying no policy at all",
            assumed_role(&router, "dhmc-nopolicy", None).await,
            Decided::NoGrant,
        ),
        (
            "a session allowed only to read the setting",
            assumed_role(&router, "dhmc-readonly", Some(allow_the_read)).await,
            Decided::NoGrant,
        ),
        (
            "a session allowed the deregistration itself",
            assumed_role(&router, "dhmc-deregister", Some(&allow_the_deregistration)).await,
            Decided::Served,
        ),
        (
            "a session allowed every action of this service on every resource",
            assumed_role(&router, "dhmc-admin", Some(allow_everything)).await,
            Decided::Served,
        ),
        (
            "a session allowed them on the account-wide resource of this service",
            assumed_role(
                &router,
                "dhmc-account-wide",
                Some(&allow_the_account_wide_resource),
            )
            .await,
            Decided::Served,
        ),
        (
            "a session allowed them on one parameter's ARN alone",
            assumed_role(&router, "dhmc-scoped", Some(&allow_one_parameter)).await,
            Decided::NoGrant,
        ),
        (
            "a session allowed everything with an explicit deny of the deregistration",
            assumed_role(&router, "dhmc-denied", Some(&deny_the_deregistration)).await,
            Decided::IdentityDeny,
        ),
    ];

    for (case, principal, decided) in &rows {
        given_registered(&router).await;
        let (status, answered) = call_as(
            &router,
            &principal.access_key_id,
            REGION,
            DEREGISTER,
            &json!({}),
        )
        .await;
        if *decided == Decided::Served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the allowed caller's deregistration to be served, got \
                 {status} {answered}"
            );
            let left = registered_role(&router).await;
            assert_eq!(
                left, UNSET_VALUE,
                "case {case:?}: expected the served deregistration to leave no registered role, \
                 got {left:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "AccessDeniedException"),
            "case {case:?}: expected the deregistration to be refused, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            not_authorized(
                &principal.arn,
                &ssm_action(DEREGISTER),
                &every_resource(),
                *decided
            ),
            "case {case:?}: expected the refusal to name the action and the account-wide \
             resource, got {answered}"
        );
        // A refused deregistration writes nothing: the role the account registered is still
        // registered, read back through the setting itself.
        let left = registered_role(&router).await;
        assert_eq!(
            left, ROLE_NAME,
            "case {case:?}: expected the refused deregistration to leave the registration \
             standing, got {left:?}"
        );
    }
}

/// RULE, the other half: the read-only statement that cannot allow the removal DOES allow the
/// read of the same setting — so the refusals above are the rule at work rather than a policy
/// that was never in force.
#[tokio::test]
async fn the_read_only_statement_still_allows_the_read_of_the_setting() {
    let router = emulator();
    given_role(&router).await;
    given_registered(&router).await;
    let allow_the_read = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"ssm:GetServiceSetting","Resource":"*"}]}"#;
    let principal = assumed_role(&router, "dhmc-readonly-control", Some(allow_the_read)).await;

    let (status, answered) = call_as(
        &router,
        &principal.access_key_id,
        REGION,
        GET_SETTING,
        &json!({ "SettingId": SETTING_ID }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the read-only statement to allow {GET_SETTING}, got {status} {answered}"
    );
    let reported: &Value = &answered["ServiceSetting"]["SettingValue"];
    assert_eq!(
        reported.as_str(),
        Some(ROLE_NAME),
        "expected the allowed read to report the registered role, got {answered}"
    );

    // ... and the removal the same statement cannot cover is still refused for this principal.
    let (status, refused) = call_as(
        &router,
        &principal.access_key_id,
        REGION,
        DEREGISTER,
        &json!({}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "AccessDeniedException"),
        "expected the read-only statement not to allow the deregistration, got {status} {refused}"
    );
    assert_eq!(
        error_message(&refused),
        not_authorized(
            &principal.arn,
            &ssm_action(DEREGISTER),
            &every_resource(),
            Decided::NoGrant
        ),
        "expected the refusal to name the action and the account-wide resource, got {refused}"
    );
}
