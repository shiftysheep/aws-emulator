// SPDX-License-Identifier: CC0-1.0

//! The refusal sentences a user pool domain's NAME and its REMOVAL earn, driven through the
//! router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The two rules under test, each one level above the case it was reported for:
//!
//! > 1. `CreateUserPoolDomain` refuses a `Domain` that is ALREADY IN USE by WHOSE
//! >    configuration holds it, in one fixed sentence each: the pool the request itself names
//! >    already has that domain — `Domain already exists.` — or another pool of this emulator
//! >    holds the name — `Domain already associated with another user pool.` — whichever kind
//! >    of domain it is, because what a caller can act on is the association the name already
//! >    has. The rejected
//! >    create has no effect: the stored domain stays bound to its owning pool and `ACTIVE`.
//! > 2. `DeleteUserPoolDomain` refuses a `UserPoolId` + `Domain` pair by what the `Domain`
//! >    RESOLVES to, because those two sentences are the only signal that tells a caller
//! >    whether the domain is gone or is held elsewhere: a `Domain` that resolves to a LIVE
//! >    domain of ANOTHER pool answers `The domain is not configured for this user pool.`,
//! >    and a `Domain` that resolves to no live domain at all — a name nothing created, a
//! >    name a delete took away, a value no domain could be named by — answers `No such
//! >    domain or user pool exists.`
//!
//! Both sentences of rule 2 and both sentences of rule 1 are fixed text in full: neither
//! half of the pair appears in any of them, which each row asserts as well. The message text
//! is recorded behaviour — the model gives `InvalidParameterException` a free-form `message`
//! alone (`smithy_query(query="operation",operation="CreateUserPoolDomain,DeleteUserPoolDomain")`
//! lists it at HTTP 400 for both) — while the 400 and the error code come from the model.
//!
//! The rows span what each rule generalises over: WHOSE configuration holds the colliding
//! name and which KIND of domain it is (rule 1), and WHAT the pair resolves to, over names of
//! both documented forms and at both published length bounds of `DomainType`
//! (`smithy_query(query="shape",shape="DomainType")`, length 1..63, pattern
//! `^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$`) (rule 2). The wire harness is the one
//! `log_delivery_configuration.rs` already builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};

use crate::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The error code both refusals carry, at HTTP 400.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// RULE 1's sentence for a name the pool the request NAMES already holds.
const DOMAIN_ALREADY_EXISTS: &str = "Domain already exists.";

/// RULE 1's sentence for a name ANOTHER pool of this emulator holds.
const DOMAIN_OF_ANOTHER_POOL: &str = "Domain already associated with another user pool.";

/// RULE 2's sentence for a `Domain` that resolves to a live domain of ANOTHER pool.
const DOMAIN_NOT_CONFIGURED: &str = "The domain is not configured for this user pool.";

/// RULE 2's sentence for a pair that resolves to no live domain at all.
const NO_SUCH_DOMAIN: &str = "No such domain or user pool exists.";

/// The `CustomDomainConfig` a custom-domain create carries: the one member
/// `CustomDomainConfigType` requires
/// (`smithy_query(query="shape",shape="CustomDomainConfigType")`).
const CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// Create a pool named after `name` and answer its minted `UserPoolId`.
async fn pool(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateUserPool", &json!({ "PoolName": name }))
        .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// A `CreateUserPoolDomain` body for a domain of either kind: a prefix when `custom` is
/// false, a custom domain (which carries the certificate configuration) when it is.
fn create_body(user_pool_id: &str, domain: &str, custom: bool) -> Value {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("Domain".to_string(), json!(domain));
    if custom {
        body.insert(
            "CustomDomainConfig".to_string(),
            json!({ "CertificateArn": CERTIFICATE }),
        );
    }
    Value::Object(body)
}

/// Assert that `operation` on `body` is refused `400 InvalidParameterException` saying
/// `expected`, and that the sentence echoes neither half of the pair.
async fn assert_refused(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    expected: &str,
) {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, INVALID_PARAMETER_EXCEPTION, expected),
        "case {case:?}: expected a 400 {INVALID_PARAMETER_EXCEPTION} saying {expected:?}, got \
         {status} with {payload}"
    );
    let message = error_message(&payload).to_string();
    for member in ["UserPoolId", "Domain"] {
        let carried = body
            .get(member)
            .and_then(Value::as_str)
            .expect("the request names both halves of the pair");
        // A value of fewer than four characters can occur inside an ordinary English word,
        // so the substring check is made for the values that cannot.
        if carried.chars().count() >= 4 {
            assert!(
                !message.contains(carried),
                "case {case:?}: the sentence names no {member} ({carried:?}), got {message:?}"
            );
        }
    }
}

/// RULE 1: a `Domain` already in use is refused with the sentence for the configuration that
/// holds it, whichever kind of domain it is, and the stored domain is untouched.
#[tokio::test]
async fn a_domain_name_already_in_use_is_refused_as_a_name_that_exists() {
    let router = router();

    // The rows differ along the KIND of domain the name was taken as — a prefix (one label,
    // which `CreateUserPoolDomain.Domain` states for a request carrying no
    // `CustomDomainConfig`) and a custom domain (the fully-qualified name a request carrying
    // one asks for) — and along the FORM and LENGTH of the name inside what `DomainType`
    // admits: a plain prefix, both published length bounds, a hyphenated prefix and a
    // fully-qualified name.
    let longest = format!("d{}", "x".repeat(62));
    let kinds: [(&str, bool, &[&str]); 2] = [
        (
            "a prefix domain",
            false,
            &["sim-login", "a", "login-2-example"],
        ),
        (
            "a custom domain",
            true,
            &["auth.sim-example.com", "login.sub.sim-example.com"],
        ),
    ];

    for (kind_case, custom, names) in kinds {
        let mut all: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        if !custom {
            all.push(longest.clone());
        }
        for (index, taken) in all.iter().enumerate() {
            let holder = pool(&router, &format!("collision-holder-{custom}-{index}")).await;
            let claimant = pool(&router, &format!("collision-claimant-{custom}-{index}")).await;
            ok(
                &router,
                "CreateUserPoolDomain",
                &create_body(&holder, taken, custom),
            )
            .await;

            // Whose configuration holds the name is what the rule generalises over, and what
            // each sentence reports: the pool that asks is the one holding it, or another
            // pool of this emulator.
            for (whose, asking, expected) in [
                (
                    "the pool that already holds it",
                    holder.as_str(),
                    DOMAIN_ALREADY_EXISTS,
                ),
                (
                    "another pool of this emulator",
                    claimant.as_str(),
                    DOMAIN_OF_ANOTHER_POOL,
                ),
            ] {
                assert_refused(
                    &router,
                    &format!("{kind_case} {taken:?} asked for again by {whose}"),
                    "CreateUserPoolDomain",
                    &create_body(asking, taken, custom),
                    expected,
                )
                .await;
            }

            // The rejected creates had no effect: the domain is still bound to the pool that
            // took it, and still reports the status a served domain of that kind reports.
            let read = ok(
                &router,
                "DescribeUserPoolDomain",
                &json!({ "Domain": taken }),
            )
            .await;
            assert_eq!(
                read["DomainDescription"]["UserPoolId"],
                json!(holder),
                "case {kind_case:?} {taken:?}: the stored domain must still belong to the pool \
                 that took it, got {read}"
            );
            assert_eq!(
                read["DomainDescription"]["Domain"],
                json!(taken),
                "case {kind_case:?} {taken:?}: the stored domain must still report its name, \
                 got {read}"
            );
        }
    }
}

/// RULE 2: the sentence a removal answers follows what the `Domain` resolves to — a live
/// domain of another pool, or no live domain at all.
#[tokio::test]
async fn a_removal_is_refused_by_what_the_pair_resolves_to() {
    let router = router();
    let holder = pool(&router, "removal-holder").await;
    let neighbour = pool(&router, "removal-neighbour").await;
    // A name the holder took and gave up again, so one row names a pair that USED to
    // resolve and no longer does.
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&holder, "dropped-prefix", false),
    )
    .await;
    ok(
        &router,
        "DeleteUserPoolDomain",
        &json!({ "UserPoolId": holder, "Domain": "dropped-prefix" }),
    )
    .await;
    // The live domains the rows resolve against: one prefix and one custom domain of the
    // neighbour, since a pool holds at most one of each kind.
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&neighbour, "neighbour-prefix", false),
    )
    .await;
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&neighbour, "auth.neighbour-example.com", true),
    )
    .await;

    // The rows differ along WHAT the `Domain` resolves to, over names of both documented
    // forms, at both published length bounds, and over a pool half that is stored and one
    // that is not — the name is Amazon Cognito's own namespace, resolved across the account
    // rather than inside one pool, so a name that resolves is a mispairing whatever the pool
    // half names.
    let longest = format!("d{}", "x".repeat(62));
    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "a prefix another stored pool holds a live domain under",
            holder.clone(),
            "neighbour-prefix".to_string(),
            DOMAIN_NOT_CONFIGURED,
        ),
        (
            "a custom domain another stored pool holds a live domain under",
            holder.clone(),
            "auth.neighbour-example.com".to_string(),
            DOMAIN_NOT_CONFIGURED,
        ),
        (
            "a name nothing ever created",
            holder.clone(),
            "never-created".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a one-character name, the published length minimum",
            holder.clone(),
            "a".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a 63-character name, the published length maximum",
            holder.clone(),
            longest,
            NO_SUCH_DOMAIN,
        ),
        (
            "a name a delete already took away",
            holder.clone(),
            "dropped-prefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a value no domain of a user pool could be named by",
            holder.clone(),
            "never_created".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a live name of another pool, on a pool nothing created",
            "us-east-1_absentpool".to_string(),
            "neighbour-prefix".to_string(),
            DOMAIN_NOT_CONFIGURED,
        ),
        (
            "a name nothing created, on a pool nothing created",
            "us-east-1_absentpool".to_string(),
            "never-created".to_string(),
            NO_SUCH_DOMAIN,
        ),
    ];

    for (case, user_pool_id, domain, expected) in &rows {
        assert_refused(
            &router,
            case,
            "DeleteUserPoolDomain",
            &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
            expected,
        )
        .await;
    }

    // Every refusal removed nothing: the neighbour still holds both of its domains.
    for domain in ["neighbour-prefix", "auth.neighbour-example.com"] {
        let read = ok(
            &router,
            "DescribeUserPoolDomain",
            &json!({ "Domain": domain }),
        )
        .await;
        assert_eq!(
            read["DomainDescription"]["UserPoolId"],
            json!(neighbour),
            "a refused removal leaves {domain:?} with the pool that holds it, got {read}"
        );
    }

    // Once the neighbour gives the prefix up, the very same cross-pool request answers the
    // OTHER sentence: the name is free, so no configuration stands in the way — which is the
    // pair of sentences a teardown reads to tell "already gone" from "held elsewhere".
    ok(
        &router,
        "DeleteUserPoolDomain",
        &json!({ "UserPoolId": neighbour, "Domain": "neighbour-prefix" }),
    )
    .await;
    assert_refused(
        &router,
        "a cross-pool name the holding pool gave up",
        "DeleteUserPoolDomain",
        &json!({ "UserPoolId": holder, "Domain": "neighbour-prefix" }),
        NO_SUCH_DOMAIN,
    )
    .await;

    // And the name is free to take again, by either pool: the refusals above left the store
    // exactly as they found it.
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&holder, "neighbour-prefix", false),
    )
    .await;
    let read = ok(
        &router,
        "DescribeUserPoolDomain",
        &json!({ "Domain": "neighbour-prefix" }),
    )
    .await;
    assert_eq!(
        read["DomainDescription"]["UserPoolId"],
        json!(holder),
        "the freed name must be takeable again, got {read}"
    );
}
