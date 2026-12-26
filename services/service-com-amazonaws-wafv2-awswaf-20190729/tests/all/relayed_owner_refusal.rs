// SPDX-License-Identifier: CC0-1.0

//! How a refusal that came from the service OWNING the protected resource reaches the
//! caller — end to end over the wire.
//!
//! The rule under test: putting a web ACL in front of a protected resource and taking it
//! away act on a resource another service owns, so WAF makes the change by CALLING that
//! service and the permission it needs is the one that service publishes — "this call
//! requires permissions that are specific to the protected resource type" (both operations'
//! own documentation). When the owning service refuses that call for want of the permission,
//! the caller is answered the refusal WAF received: WAF's permissions sentence, then the
//! sentence the owning service refused with, then the clause an AWS service error carries
//! the answered call in — the service that answered, the status and the error code it
//! answered under, and the id of that one call. That envelope is what tells a caller the
//! refusal came from the resource's OWNER rather than from WAF.
//!
//! Which service answered, under which code and which status, belongs to that service, so it
//! is carried per protected-resource KIND: a kind whose owner's answer this service does not
//! carry is answered the refusal as it was worded, and a decision taken on WAF's OWN action
//! (the web ACL read behind `GetWebACLForResource`) is WAF's own refusal, with no envelope
//! at all.
//!
//! The tables span what the rule generalises over rather than the one reported call: both
//! directions, pools in several Regions, both of IAM's refusal rules (its default deny and
//! an explicit deny), which KIND of principal presents the credential (a role session, an
//! IAM user), and which KIND of resource is addressed (one whose owner's answer is carried,
//! one whose is not, and one whose decision is taken on WAF's own action).

use serde_json::json;

use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, no_policy_allows, not_authorized, role_session, user,
    web_acl_in_front_of, EXPLICIT_DENY,
};
use crate::web_acl_lifecycle::{create_web_acl, Waf};

// The ARN form of an Amazon Cognito user pool, as the suite that tests who may change a
// pool's binding spells it — one spelling of the form, shared.
use crate::cognito_user_pool_association_permissions::pool_arn;

/// The action Amazon Cognito publishes for putting a web ACL in front of one of its user
/// pools, as this service's catalogue of protected-resource kinds carries it.
const ASSOCIATE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION;

/// The action it publishes for taking that web ACL away again.
const DISASSOCIATE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION;

/// The sentence WAF opens a relayed permissions refusal with, as AWS words it — spelled out
/// here rather than read from the code under test.
pub(crate) const REQUIRED_PERMISSIONS: &str =
    "You don't have the permissions that are required to perform this operation.";

/// The service the clause names when the refusal came from an Amazon Cognito user pool: the
/// internal identity-provider service, as it reports itself.
pub(crate) const COGNITO_RELAY_SERVICE: &str = "AWSCognitoIdentityProviderInternalService";

/// The status Amazon Cognito answered the relayed call under.
pub(crate) const COGNITO_RELAY_STATUS: u16 = 400;

/// The error code it answered under: its OWN authorization class, not WAF's.
pub(crate) const COGNITO_RELAY_CODE: &str = "NotAuthorizedException";

/// `true` when `value` is shaped like the id of one call: the 8-4-4-4-12 hexadecimal form
/// every identifier this emulator mints takes.
fn is_call_id(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .map(|group| group.len())
            .eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Assert that `message` is `owner_sentence` as the owning service's own refusal, relayed:
/// the permissions sentence, that sentence, and the clause naming the call that answered it.
/// Answers the relayed call's id, so a caller can check it identifies ONE call.
pub(crate) fn assert_relayed(
    case: &str,
    message: &str,
    owner_sentence: &str,
    service: &str,
    status: u16,
    code: &str,
) -> String {
    let head = format!("{REQUIRED_PERMISSIONS} {owner_sentence} (Service: {service}; Status Code: \
         {status}; Error Code: {code}; Request ID: ");
    let Some(tail) = message.strip_prefix(&head) else {
        panic!("case {case:?}: expected the message to open {head:?}, got {message:?}");
    };
    let Some(request_id) = tail.strip_suffix("; Proxy: null)") else {
        panic!("case {case:?}: expected the clause to close the message, got {message:?}");
    };
    assert!(
        is_call_id(request_id),
        "case {case:?}: expected the relayed call's own id, got {request_id:?}"
    );
    request_id.to_string()
}

/// One refused call a row of the table below drives: which pool, which direction, what the
/// caller's policies say, and how the pool's owner refuses it.
struct RefusedCall {
    /// What this row is, named in every assertion.
    case: &'static str,
    /// The user pool the call addresses.
    pool: String,
    /// The operation made against it.
    operation: &'static str,
    /// The inline policy documents in force on the caller.
    policies: Vec<String>,
    /// The action the pool's owner publishes for that direction.
    action: &'static str,
    /// The clause IAM closes its refusal sentence with.
    reason: String,
}

/// RULE: a refusal for want of the user pool's own permission is Amazon Cognito's, so it
/// reaches the caller inside WAF's permissions sentence and the clause naming that service,
/// its status, its error code and the relayed call's id — in either direction, for either of
/// IAM's refusal rules and whichever kind of principal was refused.
#[tokio::test]
async fn a_pools_own_refusal_reaches_the_caller_as_cognito_answered_it() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "pool-front-door", json!([])).await;

    let waf_only = allow(json!("wafv2:*"), json!("*"));
    let rows: Vec<RefusedCall> = vec![
        RefusedCall {
            case: "the attach, refused by IAM's default deny",
            pool: pool_arn("us-west-2", "us-west-2_aBcDeFgHi"),
            operation: "AssociateWebACL",
            policies: vec![waf_only.clone()],
            action: ASSOCIATE,
            reason: no_policy_allows(ASSOCIATE),
        },
        RefusedCall {
            case: "the attach, with no policy at all",
            pool: pool_arn("us-west-2", "us-west-2_jKlMnOpQr"),
            operation: "AssociateWebACL",
            policies: Vec::new(),
            action: ASSOCIATE,
            reason: no_policy_allows(ASSOCIATE),
        },
        RefusedCall {
            case: "the attach, denied explicitly beside a wildcard allow",
            pool: pool_arn("us-west-2", "us-west-2_sTuVwXyZa"),
            operation: "AssociateWebACL",
            policies: vec![
                allow(json!("*"), json!("*")),
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        "Action": ASSOCIATE,
                        "Resource": pool_arn("us-west-2", "us-west-2_sTuVwXyZa"),
                    }],
                })
                .to_string(),
            ],
            action: ASSOCIATE,
            reason: EXPLICIT_DENY.to_string(),
        },
        RefusedCall {
            case: "the detach, refused by IAM's default deny",
            pool: pool_arn("us-west-2", "us-west-2_bCdEfGhIj"),
            operation: "DisassociateWebACL",
            policies: vec![waf_only.clone()],
            action: DISASSOCIATE,
            reason: no_policy_allows(DISASSOCIATE),
        },
        RefusedCall {
            case: "the detach, held back by the attach grant alone",
            pool: pool_arn("us-west-2", "us-west-2_kLmNoPqRs"),
            operation: "DisassociateWebACL",
            policies: vec![allow(json!(ASSOCIATE), json!("*"))],
            action: DISASSOCIATE,
            reason: no_policy_allows(DISASSOCIATE),
        },
    ];

    let mut relayed_ids: Vec<String> = Vec::new();
    for (
        index,
        RefusedCall {
            case,
            pool,
            operation,
            policies,
            action,
            reason,
        },
    ) in rows.iter().enumerate()
    {
        // Every row starts from a pool that IS protected, written with the account's own
        // credential, so what the refused call did or did not change is observable.
        waf.ok(
            "AssociateWebACL",
            json!({ "ResourceArn": pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
        let principal = role_session(
            &waf,
            &engine,
            &format!("pool-relay-{index}"),
            "/emulator/",
            &format!("relay{index}"),
            policies,
        )
        .await;
        let request = match *operation {
            "AssociateWebACL" => json!({ "ResourceArn": pool, "WebACLArn": &web_acl_arn }),
            _ => json!({ "ResourceArn": pool }),
        };
        let (status, body) = waf
            .call_as(&principal.access_key_id, operation, request)
            .await;
        assert_access_denied(case, status, &body);
        relayed_ids.push(assert_relayed(
            case,
            body["Message"].as_str().unwrap_or_default(),
            &not_authorized(&principal.arn, action, pool, reason),
            COGNITO_RELAY_SERVICE,
            COGNITO_RELAY_STATUS,
            COGNITO_RELAY_CODE,
        ));
        // The refused call changed nothing: the binding the row started from is still there.
        let still = web_acl_in_front_of(&waf, pool).await;
        assert_eq!(
            still.as_deref(),
            Some(web_acl_arn.as_str()),
            "case {case:?}: the refused call must leave the binding alone, got {still:?}"
        );
    }

    // The id names ONE relayed call, so no two refusals carry the same one.
    let mut unique = relayed_ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        relayed_ids.len(),
        "expected one id per relayed call, got {relayed_ids:?}"
    );
}

/// RULE: the envelope belongs to the service that answered, so it is carried per KIND — a
/// protected-resource kind whose owner's answer this service does not carry is refused in
/// the sentence as it was worded, and a decision taken on WAF's OWN action is WAF's own
/// refusal with no envelope at all.
#[tokio::test]
async fn only_a_kind_whose_owners_answer_is_carried_is_relayed() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "mixed-kinds", json!([])).await;
    let set_web_acl =
        service_com_amazonaws_wafv2_awswaf_20190729::state::API_GATEWAY_SET_WEB_ACL_ACTION;
    let get_web_acl = service_com_amazonaws_wafv2_awswaf_20190729::state::GET_WEB_ACL_ACTION;

    // An API Gateway REST API stage: its owner publishes the action the decision is taken
    // on, and this service carries no answer of that owner's, so the sentence stands alone.
    let stage = "arn:aws:apigateway:us-west-2::/restapis/a1b2c3d4e5/stages/prod".to_string();
    let principal = role_session(
        &waf,
        &engine,
        "stage-operator",
        "/emulator/",
        "stage",
        &[allow(json!("wafv2:*"), json!("*"))],
    )
    .await;
    let (status, body) = waf
        .call_as(
            &principal.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &stage, "WebACLArn": &web_acl_arn }),
        )
        .await;
    let case = "a kind whose owner's answer is not carried";
    assert_access_denied(case, status, &body);
    assert_eq!(
        body["Message"].as_str().unwrap_or_default(),
        not_authorized(
            &principal.arn,
            set_web_acl,
            &stage,
            &no_policy_allows(set_web_acl)
        ),
        "case {case:?}: expected the sentence as it was worded, got {body}"
    );

    // Reporting the web ACL in front of a user pool is decided on WAF's own read of that web
    // ACL, so the refusal is WAF's own however the pool's own calls are answered.
    let pool = pool_arn("us-west-2", "us-west-2_rEpOrTeDd");
    waf.ok(
        "AssociateWebACL",
        json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
    )
    .await;
    let reader = user(
        &waf,
        "pool-reader",
        &allow(json!(["wafv2:AssociateWebACL", "cognito-idp:*"]), json!("*")),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &reader.access_key_id,
            "GetWebACLForResource",
            json!({ "ResourceArn": &pool }),
        )
        .await;
    let case = "a decision taken on WAF's own action";
    assert_access_denied(case, status, &body);
    assert_eq!(
        body["Message"].as_str().unwrap_or_default(),
        not_authorized(
            &reader.arn,
            get_web_acl,
            &web_acl_arn,
            &no_policy_allows(get_web_acl)
        ),
        "case {case:?}: expected WAF's own refusal sentence, got {body}"
    );
}

/// RULE: the envelope reports a refusal and nothing else — so granting the pool's own action
/// to the principal that was just answered it makes the identical call succeed and attach.
#[tokio::test]
async fn granting_the_pools_action_clears_the_relayed_refusal() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "relay-granted", json!([])).await;
    let pool = pool_arn("us-west-2", "us-west-2_gRaNtEdPo");
    let principal = role_session(
        &waf,
        &engine,
        "relay-granted-role",
        "/emulator/",
        "granted",
        &[allow(json!(["wafv2:AssociateWebACL", "wafv2:GetWebACL"]), json!("*"))],
    )
    .await;

    let (status, body) = waf
        .call_as(
            &principal.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
    let case = "before the pool's action is granted";
    assert_access_denied(case, status, &body);
    assert_relayed(
        case,
        body["Message"].as_str().unwrap_or_default(),
        &not_authorized(&principal.arn, ASSOCIATE, &pool, &no_policy_allows(ASSOCIATE)),
        COGNITO_RELAY_SERVICE,
        COGNITO_RELAY_STATUS,
        COGNITO_RELAY_CODE,
    );
    let bound = web_acl_in_front_of(&waf, &pool).await;
    assert_eq!(
        bound, None,
        "case {case:?}: a refused attach must bind nothing, got {bound:?}"
    );

    crate::protected_resource_association_authorization::put_role_policy(
        &waf,
        "relay-granted-role",
        "pool-association",
        &allow(json!(ASSOCIATE), json!(&pool)),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &principal.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"after the grant\": expected the same call to be served, got {status} with {body}"
    );
    let bound = web_acl_in_front_of(&waf, &pool).await;
    assert_eq!(
        bound.as_deref(),
        Some(web_acl_arn.as_str()),
        "case \"after the grant\": expected the web ACL in front of the pool, got {bound:?}"
    );
}
