// SPDX-License-Identifier: CC0-1.0

//! Handing WAF an Amazon Bedrock Guardrails role from a credential the TOKEN SERVICE minted.
//!
//! The rule under test is the hand-over rule
//! ([`crate::guardrails_role_pass_authorization`] drives it over principals this crate writes
//! itself): a web ACL save whose rules configure the AI security managed rule group with a
//! `BedrockGuardrails` role asks WAF to act AS that role, which is `iam:PassRole` performed on
//! the ROLE — an action of IAM's own namespace, decided separately from the permission to write
//! the web ACL — so the save is served only where the identity-based policies in force on the
//! principal that SIGNED allow that action on every role its rules name, and is otherwise
//! refused with the AWS-common `AccessDeniedException` carrying IAM's own sentence, with NOTHING
//! of the request applied. The alternative that turns the guardrails off names no role, hands
//! nothing over, and is decided by nothing here.
//!
//! What this suite adds to that sibling is the PATH the credential came by: the session here is
//! one the token service MINTED through `AssumeRole`, so the principal a refusal blames is the
//! session ARN that service reported rather than a record any suite wrote — which is why it
//! mounts the token service beside IAM and WAFv2 on one engine
//! ([`Waf::mounting_iam_and_sts`]), exactly as the assembled emulator mounts them.
//!
//! The rows differ along what the rule generalises over: which `BedrockGuardrails` alternative
//! the configuration states (the one that names no role and both that name one), what the
//! session's documents say about `iam:PassRole` (nothing at all, every resource, exactly the
//! role handed over, another role only, and an explicit deny beside a wildcard allow), and which
//! of the two operations that save a rule list is called.

use serde_json::{json, Value};

use crate::ai_security_rule_group::{ai_security_rule, create_body, role_arn};
use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, form_encode, no_policy_allows, not_authorized, put_role_policy,
    xml_element, Principal,
};
use crate::web_acl_lifecycle::{visibility, Waf, TEST_REGION};

/// The namespace every web ACL below lives in.
const SCOPE: &str = "REGIONAL";

/// The IAM action handing a role to a service performs, taken from the gate that asks about it
/// so a rename there fails here rather than silently testing another action.
const PASS_ROLE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::service::pass_role::PASS_ROLE_ACTION;

/// Every WAF action on every resource: what each session below holds for the SAVE itself, so the
/// only thing a refused row lacks is the permission to hand the role over.
fn waf_editor() -> String {
    allow(json!("wafv2:*"), json!("*"))
}

/// A policy document whose one statement states `effect` for `action` on `resource`.
fn statement(effect: &str, action: Value, resource: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": action, "Resource": resource }],
    })
    .to_string()
}

/// One awsQuery call to `signing_name`, signed as the ACCOUNT, which has to succeed: the setup
/// legs that write IAM's records and mint the session.
async fn query(
    waf: &Waf,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.amazonaws.com");
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={}/20260101/{TEST_REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=00",
                Waf::DEFAULT_ACCESS_KEY_ID
            ),
        )
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let (status, text) = waf.dispatch(request).await;
    assert_eq!(
        status, 200,
        "setup: {action} must answer 200, got {status} with {text}"
    );
    text
}

/// Create the IAM role `role_name` carrying `policies` as its inline documents, assume it
/// through the token service, and answer the credential that session is presented by.
///
/// Both halves are the owning services' own records: the role and its documents are written
/// through IAM's operations, and the credential is one `AssumeRole` minted — so the ARN a
/// refusal blames is the one the token service reported for it.
async fn assumed_session(
    waf: &Waf,
    role_name: &str,
    session_name: &str,
    policies: &[String],
) -> Principal {
    let account = ::engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        waf,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    for (index, policy) in policies.iter().enumerate() {
        put_role_policy(waf, role_name, &format!("inline-{index}"), policy).await;
    }
    let assumed = query(
        waf,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(role_name)),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await;
    let member = |name: &str| {
        xml_element(&assumed, name)
            .unwrap_or_else(|| panic!("AssumeRole answers {name}, got {assumed}"))
    };
    Principal {
        access_key_id: member("AccessKeyId"),
        arn: member("Arn"),
    }
}

/// The web ACL names `ListWebACLs` reports, read with the account's own credential so what a
/// refused session did or did not store is observed independently of its permissions.
async fn listed_names(waf: &Waf) -> Vec<String> {
    let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
    listed["WebACLs"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["Name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a session minted by the token service may save a web ACL running the AI security
/// managed rule group, and may hand WAF the guardrails roles its rules name only where its own
/// IAM documents allow `iam:PassRole` on each of them — a served save storing the configuration
/// it was given, a refused one storing nothing.
#[tokio::test]
async fn a_minted_session_saves_the_ai_security_group_only_where_it_may_pass_its_roles() {
    let waf = Waf::mounting_iam_and_sts();
    let handed = role_arn("waf-guardrails-handed");
    let another = role_arn("waf-guardrails-other");

    // (case, the `BedrockGuardrails` stated, what the session holds beside every WAF action,
    //  whether the save is served)
    let rows: Vec<(&str, Value, Vec<String>, bool)> = vec![
        (
            "the guardrails turned off, by a session holding no hand-over grant",
            json!({ "Disable": {} }),
            Vec::new(),
            true,
        ),
        (
            "a role the session holds no hand-over grant for",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            Vec::new(),
            false,
        ),
        (
            "a grant on exactly the role handed over",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!(&handed))],
            true,
        ),
        (
            "a grant on every resource",
            json!({ "ProtectRequestAndResponse": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!("*"))],
            true,
        ),
        (
            "a grant on another role only",
            json!({ "ProtectRequestAndResponse": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!(&another))],
            false,
        ),
        (
            "an explicit deny beside a wildcard allow",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            vec![
                statement("Allow", json!("*"), json!("*")),
                statement("Deny", json!(PASS_ROLE), json!(&handed)),
            ],
            false,
        ),
    ];

    for (index, (case, guardrails, pass_role, served)) in rows.iter().enumerate() {
        let mut policies = vec![waf_editor()];
        policies.extend(pass_role.iter().cloned());
        let session = assumed_session(
            &waf,
            &format!("waf-minted-passer-{index}"),
            &format!("passer{index}"),
            &policies,
        )
        .await;
        let name = format!("guardrails-session-{index}");
        let rules = json!([ai_security_rule("ai-security", guardrails.clone())]);
        let (status, body) = waf
            .call_as(
                &session.access_key_id,
                "CreateWebACL",
                create_body(SCOPE, &name, rules.clone()),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the save must be served, got {status} with {body}"
            );
            let id = body["Summary"]["Id"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the served save answers Summary.Id, got {body}")
            });
            // Read back with the account's own credential: the managed rule group resolved and
            // its configuration was STORED rather than accepted and dropped.
            let reported = waf
                .ok(
                    "GetWebACL",
                    json!({ "Name": &name, "Scope": SCOPE, "Id": id }),
                )
                .await;
            assert_eq!(
                reported["WebACL"]["Rules"], rules,
                "case {case:?}: the stored rules must be the ones saved, got {reported}"
            );
            continue;
        }
        assert_access_denied(case, status, &body);
        assert!(
            body.get("Summary").is_none(),
            "case {case:?}: a refused save must answer no Summary, got {body}"
        );
        let names = listed_names(&waf).await;
        assert!(
            !names.contains(&name),
            "case {case:?}: the refused save must store nothing, got {names:?}"
        );
    }
}

/// RULE: the refusal is IAM's own sentence about the SIGNING principal — which, for a credential
/// the token service minted, is the session ARN that service reported — the action, and the ARN
/// of the role the request named; and it is taken before any member of the save is applied, so a
/// refused update changes nothing a later caller sees.
#[tokio::test]
async fn the_refusal_blames_the_session_the_token_service_reported_and_applies_nothing() {
    let waf = Waf::mounting_iam_and_sts();
    let refused_role = role_arn("waf-guardrails-sentence");

    // A web ACL naming no role, saved by the account: what the update row rewrites.
    let name = "guardrails-sentence";
    let rules_before = json!([ai_security_rule("ai-security", json!({ "Disable": {} }))]);
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Block": {} },
                "VisibilityConfig": visibility(name),
                "Rules": rules_before.clone(),
            }),
        )
        .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .expect("the setup create answers Summary.Id")
        .to_string();
    let lock_token = created["Summary"]["LockToken"]
        .as_str()
        .expect("the setup create answers Summary.LockToken")
        .to_string();

    // One session that may write any web ACL and holds no hand-over grant at all.
    let editor_role = "waf-minted-passer-sentence";
    let session = assumed_session(&waf, editor_role, "sentence", &[waf_editor()]).await;
    assert!(
        session.arn.contains("assumed-role"),
        "setup: the token service must report a session ARN, got {:?}",
        session.arn
    );

    // The update switches the default action AND the guardrails configuration at once.
    let update = json!({
        "Name": name,
        "Scope": SCOPE,
        "Id": &id,
        "LockToken": &lock_token,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [ai_security_rule(
            "ai-security",
            json!({ "ProtectRequestOnly": { "RoleArn": &refused_role } }),
        )],
    });

    // (case, the operation, the request it carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a create naming a role the session may not hand over",
            "CreateWebACL",
            create_body(
                SCOPE,
                "guardrails-sentence-create",
                json!([ai_security_rule(
                    "ai-security",
                    json!({ "ProtectRequestAndResponse": { "RoleArn": &refused_role } }),
                )]),
            ),
        ),
        (
            "an update naming a role the session may not hand over",
            "UpdateWebACL",
            update.clone(),
        ),
    ];
    for (case, operation, request) in &rows {
        let (status, body) = waf
            .call_as(&session.access_key_id, operation, request.clone())
            .await;
        assert_access_denied(case, status, &body);
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            not_authorized(
                &session.arn,
                PASS_ROLE,
                &refused_role,
                &no_policy_allows(PASS_ROLE)
            ),
            "case {case:?}: expected IAM's refusal sentence about the role, got {body}"
        );
    }

    // Not one member of the refused update was applied, and the lock token did not rotate.
    let reported = waf
        .ok(
            "GetWebACL",
            json!({ "Name": name, "Scope": SCOPE, "Id": &id }),
        )
        .await;
    let case = "an update naming a role the session may not hand over";
    assert_eq!(
        reported["WebACL"]["DefaultAction"],
        json!({ "Block": {} }),
        "case {case:?}: the stored default action must be the one created, got {reported}"
    );
    assert_eq!(
        reported["WebACL"]["Rules"], rules_before,
        "case {case:?}: the stored rules must be the ones created, got {reported}"
    );
    assert_eq!(
        reported["LockToken"].as_str().unwrap_or_default(),
        lock_token,
        "case {case:?}: the lock token must not rotate, got {reported}"
    );

    // Granted `iam:PassRole` on exactly that role, the IDENTICAL update is served and the
    // configuration it names is stored.
    put_role_policy(
        &waf,
        editor_role,
        "pass-the-guardrails-role",
        &statement("Allow", json!(PASS_ROLE), json!(&refused_role)),
    )
    .await;
    let served = "the identical update, once the hand-over is granted";
    let (status, body) = waf
        .call_as(&session.access_key_id, "UpdateWebACL", update)
        .await;
    assert_eq!(
        status, 200,
        "case {served:?}: the update must be served, got {status} with {body}"
    );
    assert!(
        body["NextLockToken"].is_string(),
        "case {served:?}: the served update must answer a NextLockToken, got {body}"
    );
    let reported = waf
        .ok(
            "GetWebACL",
            json!({ "Name": name, "Scope": SCOPE, "Id": &id }),
        )
        .await;
    assert_eq!(
        reported["WebACL"]["Rules"],
        json!([ai_security_rule(
            "ai-security",
            json!({ "ProtectRequestOnly": { "RoleArn": &refused_role } }),
        )]),
        "case {served:?}: the stored rules must be the ones the update named, got {reported}"
    );
}
