// SPDX-License-Identifier: CC0-1.0

//! Which refusal class each SIDE of an association failure carries, end to end over
//! the wire.
//!
//! The rule: `AssociateWebACL` names two resources, and a failure to resolve one is
//! not the same class as a failure to resolve the other. The ASSOCIATION TARGET
//! (`ResourceArn`) belongs to another service, which WAF has to RETRIEVE it from, so
//! a target that service reports nothing for and says nothing further about — every
//! target below — is the propagation-aware
//! `WAFUnavailableEntityException` — "WAF couldn't retrieve a resource that you
//! specified for this operation … you might just need to wait a few minutes"
//! (`smithy_query(query="shape",shape="WAFUnavailableEntityException")`), the class
//! whose advice is to retry. The web ACL (`WebACLArn`) is WAFv2's OWN resource, whose
//! absence this service can state, so an ARN naming no stored web ACL is the terminal
//! `WAFNonexistentItemException` — "WAF couldn't perform the operation because your
//! resource doesn't exist"
//! (`smithy_query(query="shape",shape="WAFNonexistentItemException")`). Both are HTTP
//! 400, and each carries the fixed sentence of its own class: a caller that branches
//! on the error type must be able to tell a target it should wait for from a web ACL
//! that is simply not there.
//!
//! The sentences the rows below assert are the WIRE messages WAF answers with, which
//! the service's own constants carry; the quotes above are the model's prose about
//! each class, which is longer and worded for documentation — so the two reading
//! differently is expected rather than a defect.
//!
//! The table below spans the class along the axis that rule generalises over: WHICH
//! side of the pair fails to resolve, and the several ways each side can fail — a
//! target identifier nothing minted, a target that existed and was deleted, a target
//! one character from a real one; a web ACL ARN naming nothing stored, an ARN of
//! another WAFv2 resource kind, and an ARN of the other namespace naming nothing
//! stored. Every row differs from the control — the pair that binds — by that failure
//! alone. The other axis the rule generalises over, the KIND of protected resource,
//! is spanned by [`crate::web_acl_associations`].

use serde_json::json;

use crate::web_acl_associations::{listed_resources, web_acl_for_resource};
use crate::web_acl_lifecycle::{create_ip_set, create_web_acl, Waf};

/// The sentence `WAFUnavailableEntityException` carries — the class an unretrievable
/// association TARGET is refused with. Spelled out here rather than imported, so this
/// suite pins the text a client sees and not merely its reuse.
const UNAVAILABLE_ENTITY: &str =
    "AWS WAF couldn’t retrieve the resource that you requested. Retry your request.";

/// The sentence `WAFNonexistentItemException` carries — the class a `WebACLArn`
/// naming no stored web ACL is refused with.
const NONEXISTENT_ITEM: &str =
    "AWS WAF couldn’t perform the operation because your resource doesn’t exist.";

/// Which side of the pair a row makes unresolvable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The association target, `ResourceArn`.
    Target,
    /// The web ACL being put in front of it, `WebACLArn`.
    WebAcl,
}

impl Side {
    /// The error code WAF refuses a request whose resource on this side resolves to
    /// nothing with.
    fn code(self) -> &'static str {
        match self {
            Self::Target => "WAFUnavailableEntityException",
            Self::WebAcl => "WAFNonexistentItemException",
        }
    }

    /// The sentence that refusal carries.
    fn message(self) -> &'static str {
        match self {
            Self::Target => UNAVAILABLE_ENTITY,
            Self::WebAcl => NONEXISTENT_ITEM,
        }
    }
}

/// An unresolvable target is the retry-me class and an unresolvable web ACL the
/// terminal one, each with its own sentence — and neither binds anything.
#[tokio::test]
async fn each_side_of_an_unresolvable_association_carries_its_own_refusal_class() {
    let waf = Waf::mounting_user_pools();
    let (_id, web_acl_arn, _lock_token) =
        create_web_acl(&waf, "REGIONAL", "association-sides-acl", json!([])).await;
    // Another WAFv2 resource of this account: a well-formed ARN of this service that
    // names no WEB ACL, so the web ACL side resolves to nothing.
    let (_ip_set_id, ip_set_arn, _ip_set_token) =
        create_ip_set(&waf, "REGIONAL", "association-sides-ip-set").await;

    // A target the owning service really holds, created through that service's own
    // wire, and a second one created and then deleted.
    let pool = user_pool(&waf, "association-sides-pool").await;
    let deleted = user_pool(&waf, "association-sides-deleted-pool").await;
    let deleted_id = deleted
        .rsplit('/')
        .next()
        .expect("a user pool ARN carries its id")
        .to_string();
    let (status, body) = waf
        .call_service(
            "us-west-2",
            "cognito-idp",
            "AWSCognitoIdentityProviderService",
            "DeleteUserPool",
            json!({ "UserPoolId": deleted_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the setup delete of the user pool must succeed, got status {status} and body \
         {body}"
    );

    // `(case, the side that fails, ResourceArn, WebACLArn)`. Each row leaves the OTHER
    // side resolvable, so what the refusal reports is the side named.
    let rows: Vec<(&str, Side, String, String)> = vec![
        (
            "a target id no create minted",
            Side::Target,
            "arn:aws:cognito-idp:us-west-2:123456789012:userpool/us-west-2_zZyYxXwWv".to_string(),
            web_acl_arn.clone(),
        ),
        (
            "a target that was deleted",
            Side::Target,
            deleted.clone(),
            web_acl_arn.clone(),
        ),
        (
            "a target one character from a real one",
            Side::Target,
            format!("{pool}X"),
            web_acl_arn.clone(),
        ),
        (
            "a web ACL ARN naming nothing stored",
            Side::WebAcl,
            pool.clone(),
            "arn:aws:wafv2:us-west-2:123456789012:regional/webacl/ghost/\
             12345678-1234-1234-1234-123456789012"
                .to_string(),
        ),
        (
            "a web ACL ARN of another WAFv2 resource kind",
            Side::WebAcl,
            pool.clone(),
            ip_set_arn.clone(),
        ),
        (
            "a web ACL ARN of the other namespace naming nothing stored",
            Side::WebAcl,
            pool.clone(),
            "arn:aws:wafv2:us-east-1:123456789012:global/webacl/ghost/\
             12345678-1234-1234-1234-123456789012"
                .to_string(),
        ),
    ];

    for (case, side, resource_arn, acl_arn) in &rows {
        let refusal = waf
            .refused(
                "AssociateWebACL",
                json!({ "ResourceArn": resource_arn, "WebACLArn": acl_arn }),
                side.code(),
                case,
            )
            .await;
        assert_eq!(
            refusal["Message"].as_str(),
            Some(side.message()),
            "case {case:?}: the {side:?} side must carry its own sentence, got {refusal}"
        );
    }

    // No refused row bound anything: the real target still reports a null web ACL and
    // the real web ACL still fronts nothing.
    let fronted = web_acl_for_resource(&waf, &pool).await;
    assert!(
        fronted.is_none(),
        "case \"after every refusal\": a refused association must bind nothing, yet the \
         target reports {fronted:?}"
    );
    let listed = listed_resources(&waf, &web_acl_arn, Some("COGNITO_USER_POOL")).await;
    assert!(
        listed.is_empty(),
        "case \"after every refusal\": a refused association must bind nothing, yet the \
         web ACL lists {listed:?}"
    );

    // The control: the same call with BOTH sides resolvable binds, and the binding
    // reads back — so every row above was refused for the side it names and not
    // because the pair could never bind.
    waf.ok(
        "AssociateWebACL",
        json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
    )
    .await;
    let bound = web_acl_for_resource(&waf, &pool)
        .await
        .expect("the bound target must report its web ACL");
    assert_eq!(
        bound["ARN"].as_str(),
        Some(web_acl_arn.as_str()),
        "case \"both sides resolvable\": the target must report the web ACL put in \
         front of it, got {bound}"
    );
}

/// Create the user pool `name` through the wire of the service that owns it, and
/// answer its ARN — an association target whose resource really exists.
async fn user_pool(waf: &Waf, name: &str) -> String {
    let (status, created) = waf
        .call_service(
            "us-west-2",
            "cognito-idp",
            "AWSCognitoIdentityProviderService",
            "CreateUserPool",
            json!({ "PoolName": name }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the setup CreateUserPool must succeed, got status {status} and body {created}"
    );
    created["UserPool"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must answer the pool's ARN, got {created}"))
        .to_string()
}
