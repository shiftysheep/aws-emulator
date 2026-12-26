// SPDX-License-Identifier: CC0-1.0

//! The tags `aws:PrincipalTag/<key>` answers for a calling credential, and which of the two
//! sources of them wins.
//!
//! RULE: the tags a principal carries are the tags of the IAM identity in force for its
//! credential — a role's or a user's own tags, as the account tagged it — with the SESSION tags
//! the credential's mint attached OVER them: "session tags override role tags with the same key"
//! (AWS, *Passing session tags in STS*), and a tag key is read without case, because tag keys
//! "are not case sensitive, but case is preserved" (`AssumeRoleRequest$Tags`, this service's
//! model). So a trust policy gated on `aws:PrincipalTag/<key>` is decided from the role's own
//! tag for a session that passed none, and from the session tag for one that passed a tag with
//! that key in ANY letter case.
//!
//! The rows differ along what the rule generalises over: whether the calling session carries a
//! session tag with the role's tag key at all, which letter case it spells that key in, which
//! value the target role's clause names (the role tag's and the session tag's), and whether the
//! caller is a role session or an IAM user's own long-term key — a user carries tags of its own
//! the same way.
//!
//! IAM is mounted beside this service on one shared engine, so the tags these decisions read are
//! the ones `iam:CreateRole` / `iam:TagUser` stored.

use super::sts_sessions::{
    call, element, emulator_account, emulator_with_iam, iam_fixture, member, trust_policy_for,
    LONG_TERM_KEY,
};

/// The tag key every clause below is written over, and the two values the sources carry.
const TAG_KEY: &str = "Project";
const ROLE_TAG_VALUE: &str = "atlas";
const SESSION_TAG_VALUE: &str = "orion";

/// The role whose own tag answers for its sessions, and the user that carries one of its own.
const TAGGED_ROLE: &str = "tagged-delegate";
const TAGGED_USER: &str = "tagged-operator";

/// A trust policy admitting `principal` to assume the role and to tag the session, `when` the
/// calling principal carries `value` under [`TAG_KEY`].
fn trust_gated_on_the_tag(principal: &str, value: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{principal}"}},"Action":["sts:AssumeRole","sts:TagSession"],"Condition":{{"StringEquals":{{"aws:PrincipalTag/{TAG_KEY}":"{value}"}}}}}}]}}"#
    )
}

/// RULE: a role session carries its ROLE's tags, and a session tag of the same key — in any
/// letter case — overrides them.
#[tokio::test]
async fn a_session_tag_overrides_a_role_tag_of_the_same_key_in_any_case() {
    let (router, _engine) = emulator_with_iam();
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");
    let delegate_arn = format!("arn:aws:iam::{account}:role/{TAGGED_ROLE}");

    // The delegating role, tagged by the account and assumable by it.
    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the tagged role",
        "CreateRole",
        &[
            ("RoleName", TAGGED_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust_policy_for(&root, &["sts:AssumeRole", "sts:TagSession"]),
            ),
            ("Tags.member.1.Key", TAG_KEY.to_string()),
            ("Tags.member.1.Value", ROLE_TAG_VALUE.to_string()),
        ],
    )
    .await;

    // Two targets: one admitting the principal that carries the ROLE's tag value, one admitting
    // the principal that carries the SESSION tag's.
    for (name, value) in [
        ("needs-role-tag", ROLE_TAG_VALUE),
        ("needs-session-tag", SESSION_TAG_VALUE),
    ] {
        iam_fixture(
            &router,
            LONG_TERM_KEY,
            name,
            "CreateRole",
            &[
                ("RoleName", name.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    trust_gated_on_the_tag(&delegate_arn, value),
                ),
            ],
        )
        .await;
    }

    // Each row: the case, the session tag the first assume passes if any, which target the
    // chain then addresses, and whether that target admits it.
    struct Row {
        case: &'static str,
        session_tag: Option<(String, String)>,
        target: &'static str,
        admitted: bool,
    }

    let rows = [
        Row {
            case: "a session carrying no tag of its own, against the role tag's value",
            session_tag: None,
            target: "needs-role-tag",
            admitted: true,
        },
        Row {
            case: "the same session against the session tag's value",
            session_tag: None,
            target: "needs-session-tag",
            admitted: false,
        },
        Row {
            case: "a session tag of the same key, against the session tag's value",
            session_tag: Some((TAG_KEY.to_string(), SESSION_TAG_VALUE.to_string())),
            target: "needs-session-tag",
            admitted: true,
        },
        Row {
            case: "a session tag of the same key, against the role tag's value",
            session_tag: Some((TAG_KEY.to_string(), SESSION_TAG_VALUE.to_string())),
            target: "needs-role-tag",
            admitted: false,
        },
        Row {
            case: "a session tag spelling that key in another case",
            session_tag: Some((TAG_KEY.to_uppercase(), SESSION_TAG_VALUE.to_string())),
            target: "needs-session-tag",
            admitted: true,
        },
        Row {
            case: "that same upper-case tag against the role tag's value",
            session_tag: Some((TAG_KEY.to_uppercase(), SESSION_TAG_VALUE.to_string())),
            target: "needs-role-tag",
            admitted: false,
        },
    ];

    for Row {
        case,
        session_tag,
        target,
        admitted,
    } in &rows
    {
        let mut params = vec![
            ("RoleArn", delegate_arn.clone()),
            ("RoleSessionName", "delegating".to_string()),
        ];
        if let Some((key, value)) = session_tag {
            params.push(("Tags.member.1.Key", key.clone()));
            params.push(("Tags.member.1.Value", value.clone()));
        }
        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: assuming the tagged role must succeed, got {status}: {body}"
        );
        let session_key = member(case, &body, "AccessKeyId");

        let (status, body) = call(
            &router,
            &session_key,
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{account}:role/{target}"),
                ),
                ("RoleSessionName", "chained".to_string()),
            ],
        )
        .await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the chained assume must be admitted, got {status}: {body}"
            );
            let arn = member(case, &body, "Arn");
            assert!(
                arn.contains(&format!(":assumed-role/{target}/")),
                "case {case:?}: the chained session must speak for {target}, got {arn:?}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the chained assume must be refused, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected an authorization denial, got {body}"
            );
        }
    }
}

/// RULE: the same reading for an IAM USER's own long-term key — `aws:PrincipalTag/<key>` answers
/// from the tags the account attached to that user.
#[tokio::test]
async fn a_long_term_key_carries_the_tags_of_the_user_that_holds_it() {
    let (router, _engine) = emulator_with_iam();
    let account = emulator_account();
    let user_arn = format!("arn:aws:iam::{account}:user/{TAGGED_USER}");

    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the tagged user",
        "CreateUser",
        &[
            ("UserName", TAGGED_USER.to_string()),
            ("Tags.member.1.Key", TAG_KEY.to_string()),
            ("Tags.member.1.Value", ROLE_TAG_VALUE.to_string()),
        ],
    )
    .await;
    let body = iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the user's key",
        "CreateAccessKey",
        &[("UserName", TAGGED_USER.to_string())],
    )
    .await;
    let user_key = member("the user's key", &body, "AccessKeyId");

    for (case, name, value, admitted) in [
        (
            "a target admitting the user's own tag value",
            "user-tag-admitted",
            ROLE_TAG_VALUE,
            true,
        ),
        (
            "a target admitting another value",
            "user-tag-refused",
            SESSION_TAG_VALUE,
            false,
        ),
    ] {
        iam_fixture(
            &router,
            LONG_TERM_KEY,
            case,
            "CreateRole",
            &[
                ("RoleName", name.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    trust_gated_on_the_tag(&user_arn, value),
                ),
            ],
        )
        .await;
        let (status, body) = call(
            &router,
            &user_key,
            "AssumeRole",
            &[
                ("RoleArn", format!("arn:aws:iam::{account}:role/{name}")),
                ("RoleSessionName", "tagged-user".to_string()),
            ],
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the assume must be admitted, got {status}: {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the assume must be refused, got {status}: {body}"
            );
        }
    }
}
