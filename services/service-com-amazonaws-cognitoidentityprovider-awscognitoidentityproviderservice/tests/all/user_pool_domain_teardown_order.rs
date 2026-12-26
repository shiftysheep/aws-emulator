// SPDX-License-Identifier: CC0-1.0

//! The order a pool and its hosted domain are torn down in, over the wire,
//! driven through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a hosted domain is a resource the pool HOLDS — "the
//! domain prefix, if the user pool has a domain associated with it"
//! (`UserPoolType.Domain`, with `CustomDomain` beside it in this service's
//! model) — so while a pool still holds one, `DeleteUserPool` is refused
//! `400 InvalidParameterException` and nothing changes: the pool still describes
//! as itself and the domain is still reported. Once the operation that owns a
//! domain (`DeleteUserPoolDomain`) has removed every one of them, the delete is
//! served and the pool reads back as the `ResourceNotFoundException` it now is.
//!
//! The rows differ along what the rule generalises over: which of the pool's two
//! domain slots holds a domain (the Amazon Cognito prefix domain, a custom
//! domain, both at once) and a pool holding none, which the rule does not reach.
//! Every assertion names the case and reports the value it saw.
//!
//! Note on the domain strings below: `DomainType`'s modelled pattern
//! `^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$` admits no dots, and the framework
//! refuses a modelled-constraint violation before the handler runs, so even the
//! custom-domain rows name dotless domain strings.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence `DeleteUserPool` refuses a pool that still holds a domain with.
const DOMAIN_CONFIGURED: &str =
    "User pool cannot be deleted. It has a domain configured that should be deleted first.";

/// An ACM certificate ARN, which is what makes a request a CUSTOM domain
/// (`CreateUserPoolDomain.CustomDomainConfig`).
const CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// One row: the domains a pool holds when the delete is attempted.
struct TeardownCase {
    case: &'static str,
    /// The Amazon Cognito prefix domain the pool holds, where it holds one.
    prefix_domain: Option<&'static str>,
    /// The custom domain the pool holds, where it holds one.
    custom_domain: Option<&'static str>,
}

/// The table: each row differs along which of the pool's two domain slots is
/// filled.
fn teardown_cases() -> Vec<TeardownCase> {
    vec![
        TeardownCase {
            case: "a pool holding a prefix domain",
            prefix_domain: Some("teardown-prefix"),
            custom_domain: None,
        },
        TeardownCase {
            case: "a pool holding a custom domain",
            prefix_domain: None,
            custom_domain: Some("teardown-custom"),
        },
        TeardownCase {
            case: "a pool holding one domain in each slot",
            prefix_domain: Some("teardown-both-prefix"),
            custom_domain: Some("teardown-both-custom"),
        },
        TeardownCase {
            case: "a pool holding no domain at all",
            prefix_domain: None,
            custom_domain: None,
        },
    ]
}

/// The pool `user_pool_id`, as `DescribeUserPool` answers for it.
async fn describe_pool(router: &MultiServiceRouter, user_pool_id: &str) -> (u16, Value) {
    let answered = call(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    (answered.status, answered.payload)
}

#[tokio::test]
async fn a_pool_is_deleted_only_once_the_domains_it_holds_are() {
    let router = router();

    for (index, case) in teardown_cases().iter().enumerate() {
        let label = case.case;
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({ "PoolName": format!("domain-teardown-{index}") }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .expect("a minted pool id")
            .to_string();

        let mut domains: Vec<&str> = Vec::new();
        if let Some(domain) = case.prefix_domain {
            ok(
                &router,
                "CreateUserPoolDomain",
                &json!({ "UserPoolId": &user_pool_id, "Domain": domain }),
            )
            .await;
            domains.push(domain);
        }
        if let Some(domain) = case.custom_domain {
            ok(
                &router,
                "CreateUserPoolDomain",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "Domain": domain,
                    "CustomDomainConfig": { "CertificateArn": CERTIFICATE },
                }),
            )
            .await;
            domains.push(domain);
        }

        // Every domain the pool holds has to go before the pool does, so a pool
        // with two of them refuses the delete twice.
        for (removed, domain) in domains.iter().enumerate() {
            let answered = call(
                &router,
                "DeleteUserPool",
                &json!({ "UserPoolId": &user_pool_id }),
            )
            .await;
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    answered.payload["message"].as_str().unwrap_or("<none>")
                ),
                (REFUSED, "InvalidParameterException", DOMAIN_CONFIGURED),
                "case {label:?}: with {} domain(s) still held, the delete must be refused, got \
                 {} with {}",
                domains.len() - removed,
                answered.status,
                answered.payload
            );
            // The refused call changed nothing: the pool is still itself and the
            // domain is still reported.
            let (status, payload) = describe_pool(&router, &user_pool_id).await;
            assert_eq!(
                (status, payload["UserPool"]["Id"].as_str()),
                (200, Some(user_pool_id.as_str())),
                "case {label:?}: a refused delete leaves the pool readable, got {status} with \
                 {payload}"
            );
            let reported = ok(
                &router,
                "DescribeUserPoolDomain",
                &json!({ "Domain": domain }),
            )
            .await;
            assert_eq!(
                reported["DomainDescription"]["UserPoolId"].as_str(),
                Some(user_pool_id.as_str()),
                "case {label:?}: a refused delete leaves {domain:?} registered, got {reported}"
            );

            ok(
                &router,
                "DeleteUserPoolDomain",
                &json!({ "UserPoolId": &user_pool_id, "Domain": domain }),
            )
            .await;
        }

        // With no domain left, the delete is served and the pool is gone.
        let answered = call(
            &router,
            "DeleteUserPool",
            &json!({ "UserPoolId": &user_pool_id }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {label:?}: with no domain held, the delete must be served, got {} with {}",
            answered.status, answered.payload
        );
        let (status, payload) = describe_pool(&router, &user_pool_id).await;
        assert_eq!(
            (
                status,
                error_code(&payload),
                payload["message"].as_str().unwrap_or("<none>")
            ),
            (
                REFUSED,
                "ResourceNotFoundException",
                format!("User pool {user_pool_id} does not exist.").as_str()
            ),
            "case {label:?}: the deleted pool must read back as absent, got {status} with \
             {payload}"
        );
    }
}
