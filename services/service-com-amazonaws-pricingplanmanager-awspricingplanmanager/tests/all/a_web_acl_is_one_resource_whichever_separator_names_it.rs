// SPDX-License-Identifier: CC0-1.0

//! A WAF web ACL is ONE resource whichever separator its ARN writes between the resource
//! type and the id — including when the service asks which KIND of resource an entry names.
//!
//! RULE: an ARN's resource field writes its resource type and the segments under that type
//! with either separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — so the two
//! spellings carry the same six fields, the same type and the same id and name ONE resource;
//! every question this service asks about an entry, whether two entries are the same
//! resource AND which kind of resource one is, is answered on that one reading. So the kind
//! a resource is COUNTED as for the composition a plan family documents — "For subscriptions
//! in the CloudFront plan family, the resources must include exactly one Amazon CloudFront
//! distribution and exactly one WAF web ACL"
//! (`smithy_query(query="doc",shape="CreateSubscriptionInput",member="resourceArns")`) — is
//! the same kind under either spelling: a set naming a distribution and one colon-spelled web
//! ACL is the pair that family requires, a set naming a second web ACL in either spelling
//! names two and is refused, and the web ACL a subscription covers is covered however a later
//! request spells it.
//!
//! The rows differ along what the rule generalises over: the separator each entry is written
//! with, the namespace the web ACL carries (`global` and `regional`), which spelling the
//! stored side and which the requesting side uses, how many entries the request names and
//! where the contested one sits, the resources of no required kind beside them, the plan tier
//! and the operation that weighs the set (the create and the association). The sibling suite
//! `one_resource_whichever_separator_names_it` pins the same reading for the resource kinds
//! whose ARN carries only a type and an id.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness, the body builder, the ARN builders and the read-back are the sibling
// suites' — the ONE harness of this crate's integration tests — and the expected plan-tier
// sentence is the one the suite that owns that wording writes. Only the colon spellings below
// are this suite's own.
use super::plan_tier_incompatibility_refusal::incompatible_with_tier;
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, read_back, web_acl,
};
use super::subscription_wire_form::{call, create, router, Answer};

/// The account every emulated ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The plan family whose composition the model documents.
const FAMILY: &str = "CloudFront";

/// The Region the harness's `web_acl` writes into a CloudFront-scope web ACL's ARN, so the
/// colon spelling below names the SAME resource as that builder's slash spelling.
const REGION: &str = "us-west-2";

/// The ARN of a CloudFront-scope WAF web ACL written with the OTHER separator between the
/// resource type and what follows it:
/// `arn:aws:wafv2:<region>:<account>:global:webacl/<name>/<id>`. The slash spelling is the
/// harness's `web_acl`.
fn web_acl_colon(name: &str) -> String {
    format!(
        "arn:aws:wafv2:{REGION}:{ACCOUNT}:global:webacl/{name}/\
         11111111-2222-3333-4444-555555555555"
    )
}

/// The ARN of a REGIONAL-scope WAF web ACL in each spelling: a web ACL is one whichever
/// namespace its ARN carries, so the rows below name both.
fn regional_web_acl_slash(name: &str) -> String {
    format!(
        "arn:aws:wafv2:us-west-2:{ACCOUNT}:regional/webacl/{name}/\
         99999999-8888-7777-6666-555555555555"
    )
}

fn regional_web_acl_colon(name: &str) -> String {
    format!(
        "arn:aws:wafv2:us-west-2:{ACCOUNT}:regional:webacl/{name}/\
         99999999-8888-7777-6666-555555555555"
    )
}

/// The business-rule sentence `CreateSubscription` refuses a resource another subscription
/// already covers with, as AWS words it — written out here rather than taken from the
/// handler's own formatter, so a drift in that formatter is a failure.
fn already_subscribed(resource: &str) -> String {
    format!(
        "Cannot create subscription with {resource}: resource must belong to your account \
         and not be used in another subscription."
    )
}

/// How an entry that is not written as a resource ARN at all is refused.
fn invalid_resource_arn(resource: &str) -> String {
    format!("Invalid resource ARN: {resource}")
}

/// `CreateSubscription` over `resources`, without asserting the answer.
async fn try_create(router: &MultiServiceRouter, tier: &str, resources: &[String]) -> Answer {
    call(
        router,
        "CreateSubscription",
        create_body_naming(FAMILY, tier, resources, Some("IMMEDIATE")),
        None,
    )
    .await
}

/// `AssociateResourcesToSubscription(arn, resources)` under `if_match`.
async fn associate(
    router: &MultiServiceRouter,
    arn: &str,
    resources: &[String],
    if_match: &str,
) -> Answer {
    call(
        router,
        "AssociateResourcesToSubscription",
        json!({"arn": arn, "resourceArns": resources}),
        Some(if_match),
    )
    .await
}

/// How many subscriptions the store holds.
async fn subscription_count(router: &MultiServiceRouter, case: &str) -> usize {
    let listed = call(router, "ListSubscriptions", json!({}), None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListSubscriptions must answer, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["subscriptionSummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: subscriptionSummaries missing from {:?}",
                listed.body
            )
        })
}

/// A set naming one distribution and one web ACL written with the colon separator IS the pair
/// the CloudFront family requires, so the subscription is minted over the ARNs as named.
#[tokio::test]
async fn a_colon_spelled_web_acl_counts_as_the_one_web_acl_the_family_requires() {
    // (case, plan tier, the resources the request names)
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "the pair with the web ACL in the colon spelling",
            "PRO",
            vec![distribution("E1COLONPAIR"), web_acl_colon("acl-colon-1")],
        ),
        (
            "the colon-spelled web ACL ahead of the distribution",
            "FREE",
            vec![web_acl_colon("acl-colon-2"), distribution("E2COLONPAIR")],
        ),
        (
            "a regional web ACL in the colon spelling",
            "BUSINESS",
            vec![
                distribution("E3COLONPAIR"),
                regional_web_acl_colon("acl-colon-3"),
            ],
        ),
        (
            "the colon-spelled pair among resources of no required kind",
            "PREMIUM",
            vec![
                hosted_zone("Z1COLONPAIR"),
                web_acl_colon("acl-colon-4"),
                hosted_zone("Z2COLONPAIR"),
                distribution("E4COLONPAIR"),
            ],
        ),
        (
            "the pair with the web ACL in the slash spelling",
            "PRO",
            vec![distribution("E5COLONPAIR"), web_acl("acl-colon-5")],
        ),
    ];

    for (case, tier, named) in &rows {
        // A router of its own per row: a resource is covered by at most one subscription, so
        // rows naming resources of their own are independent accounts rather than one.
        let router = router();
        let created = try_create(&router, tier, named).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the composition admits this set, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["resourceArns"],
            json!(named),
            "case {case:?}: expected the subscription to cover {named:?}, got {:?}",
            created.body["resourceArns"]
        );

        // The ROUND TRIP: what the create stored is what a read reports, in the spelling the
        // request wrote.
        let arn = created.string("arn");
        let (read, _etag) = read_back(&router, &arn, case).await;
        assert_eq!(
            read["resourceArns"],
            json!(named),
            "case {case:?}: expected the stored subscription to cover {named:?}, got {:?}",
            read["resourceArns"]
        );
    }
}

/// A set naming a SECOND web ACL names two of a kind the family requires exactly one of,
/// whichever separator either of them is written with, so it is refused with the plan-tier
/// sentence and nothing is stored.
#[tokio::test]
async fn a_second_web_acl_in_either_separator_is_two_web_acls() {
    // (case, plan tier, the resources the request names)
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "one web ACL in each spelling, the colon one second",
            "PRO",
            vec![
                distribution("E1TWOACLS"),
                web_acl("acl-two-1"),
                web_acl_colon("acl-two-2"),
            ],
        ),
        (
            "one web ACL in each spelling, the colon one first",
            "FREE",
            vec![
                web_acl_colon("acl-two-3"),
                distribution("E2TWOACLS"),
                web_acl("acl-two-4"),
            ],
        ),
        (
            "both web ACLs in the colon spelling",
            "BUSINESS",
            vec![
                distribution("E3TWOACLS"),
                web_acl_colon("acl-two-5"),
                web_acl_colon("acl-two-6"),
            ],
        ),
        (
            "a colon-spelled global web ACL and a slash-spelled regional one",
            "PREMIUM",
            vec![
                distribution("E4TWOACLS"),
                web_acl_colon("acl-two-7"),
                regional_web_acl_slash("acl-two-8"),
                hosted_zone("Z1TWOACLS"),
            ],
        ),
        (
            "a colon-spelled web ACL and no distribution at all",
            "PRO",
            vec![web_acl_colon("acl-two-9"), hosted_zone("Z2TWOACLS")],
        ),
    ];

    for (case, tier, named) in &rows {
        let router = router();
        let refused = try_create(&router, tier, named).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the composition does not admit this set, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = incompatible_with_tier(tier);
        let message = refused.message(case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            None,
            "case {case:?}: a refusal about the set identifies no resource, got {:?}",
            refused.body
        );
        assert_eq!(
            subscription_count(&router, case).await,
            0,
            "case {case:?}: a refused create must store no subscription"
        );
    }
}

/// An association that would leave a subscription covering a second web ACL is refused
/// whichever separator the held one and the named one are written with, and the subscription
/// is left exactly as it was.
#[tokio::test]
async fn an_addition_of_a_second_web_acl_in_either_separator_is_refused() {
    // (case, plan tier, the resources held, the resources the association names)
    let rows: Vec<(&str, &str, Vec<String>, Vec<String>)> = vec![
        (
            "a slash-spelled web ACL joining a colon-spelled one",
            "PRO",
            vec![distribution("E1ADDACL"), web_acl_colon("acl-add-1")],
            vec![web_acl("acl-add-2")],
        ),
        (
            "a colon-spelled web ACL joining a slash-spelled one",
            "BUSINESS",
            vec![distribution("E2ADDACL"), web_acl("acl-add-3")],
            vec![web_acl_colon("acl-add-4")],
        ),
        (
            "a colon-spelled regional web ACL behind a resource of no required kind",
            "PREMIUM",
            vec![distribution("E3ADDACL"), web_acl_colon("acl-add-5")],
            vec![hosted_zone("Z1ADDACL"), regional_web_acl_colon("acl-add-6")],
        ),
        (
            "a second distribution joining a colon-spelled pair",
            "FREE",
            vec![distribution("E4ADDACL"), web_acl_colon("acl-add-7")],
            vec![distribution("E5ADDACL")],
        ),
    ];

    for (case, tier, held, named) in &rows {
        let router = router();
        let created = create(
            &router,
            create_body_naming(FAMILY, tier, held, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");
        let etag = created.require_etag(case);

        let refused = associate(&router, &arn, named, &etag).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an addition the composition does not admit must be refused 400, \
             got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = incompatible_with_tier(tier);
        let message = refused.message(case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );

        // The refusal is INERT: the stored set and the entity tag are as they were.
        let (read, read_etag) = read_back(&router, &arn, case).await;
        assert_eq!(
            read["resourceArns"],
            json!(held),
            "case {case:?}: a refused addition must leave the set {held:?}, got {:?}",
            read["resourceArns"]
        );
        assert_eq!(
            read_etag, etag,
            "case {case:?}: a refused addition must not mint a new ETag"
        );
    }
}

/// The web ACL a subscription covers is covered whichever separator a later request spells it
/// with: the second subscription names the pair its family requires and is refused for the
/// RESOURCE it contests, naming the entry it wrote — while the same kind under another id is
/// still free.
#[tokio::test]
async fn a_covered_web_acl_is_covered_in_either_separator() {
    /// One contest: a subscription over `first`, then a second request naming `second`,
    /// which contests `contested` — and `free`, a set of the same shape over resources no
    /// subscription covers.
    struct Case {
        case: &'static str,
        tier: &'static str,
        first: Vec<String>,
        second: Vec<String>,
        contested: String,
        free: Vec<String>,
    }

    let rows = vec![
        Case {
            case: "a web ACL stored with the slash, named with the colon",
            tier: "PRO",
            first: vec![distribution("E1COVERED"), web_acl("acl-covered-1")],
            second: vec![distribution("E2COVERED"), web_acl_colon("acl-covered-1")],
            contested: web_acl_colon("acl-covered-1"),
            free: vec![distribution("E3COVERED"), web_acl_colon("acl-covered-free")],
        },
        Case {
            case: "a web ACL stored with the colon, named with the slash",
            tier: "PREMIUM",
            first: vec![distribution("E4COVERED"), web_acl_colon("acl-covered-2")],
            second: vec![distribution("E5COVERED"), web_acl("acl-covered-2")],
            contested: web_acl("acl-covered-2"),
            free: vec![distribution("E6COVERED"), web_acl("acl-covered-free-2")],
        },
        Case {
            case: "a regional web ACL stored with the colon, named with the slash behind \
                   the pair",
            tier: "BUSINESS",
            first: vec![
                distribution("E7COVERED"),
                regional_web_acl_colon("acl-covered-3"),
            ],
            second: vec![
                hosted_zone("Z1COVERED"),
                distribution("E8COVERED"),
                regional_web_acl_slash("acl-covered-3"),
            ],
            contested: regional_web_acl_slash("acl-covered-3"),
            free: vec![
                distribution("E9COVERED"),
                regional_web_acl_slash("acl-covered-free-3"),
            ],
        },
    ];

    for Case {
        case,
        tier,
        first,
        second,
        contested,
        free,
    } in &rows
    {
        let router = router();
        let created = create(
            &router,
            create_body_naming(FAMILY, tier, first, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");

        let refused = try_create(&router, tier, second).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the second subscription must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = already_subscribed(contested);
        let message = refused.message(case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            Some(contested.clone()),
            "case {case:?}: the refusal identifies the entry the request named, got {:?}",
            refused.body
        );

        // Nothing was minted, and the first subscription still covers what it was sold over.
        assert_eq!(
            subscription_count(&router, case).await,
            1,
            "case {case:?}: the refused create must leave one subscription behind"
        );
        let (read, _etag) = read_back(&router, &arn, case).await;
        assert_eq!(
            read["resourceArns"],
            json!(first),
            "case {case:?}: the stored set must be the one the first call named, got {:?}",
            read["resourceArns"]
        );

        // ...and the refusal is about the RESOURCE rather than about the spelling: a web ACL
        // under another id, in the spelling the refused call used, is free.
        let sold = try_create(&router, tier, free).await;
        assert_eq!(
            sold.status, 200,
            "case {case:?}: an uncovered pair must be sold, got {} {:?}",
            sold.status, sold.body
        );
        assert_eq!(
            sold.body["resourceArns"],
            json!(free),
            "case {case:?}: expected the second subscription to cover {free:?}, got {:?}",
            sold.body["resourceArns"]
        );
    }
}

/// A colon-spelled entry is still held to WAF's own form for a web ACL: one outside it names
/// no resource a plan could cover and is refused as a malformed entry, exactly as the
/// slash-spelled spelling of the same shape is.
#[tokio::test]
async fn a_colon_spelled_web_acl_outside_wafs_form_is_malformed() {
    // (case, the offending entry) — the form is
    // `arn:aws:wafv2:<region>:<account>:<global|regional>/webacl/<name>/<id>`, so a namespace
    // WAF does not write, a missing id and a missing name are each outside it.
    let rows: Vec<(&str, String)> = vec![
        (
            "a colon-spelled web ACL carrying no id after its name",
            format!("arn:aws:wafv2:{REGION}:{ACCOUNT}:global:webacl/acl-malformed-1"),
        ),
        (
            "a colon-spelled web ACL in a namespace WAF does not write",
            format!(
                "arn:aws:wafv2:{REGION}:{ACCOUNT}:worldwide:webacl/acl-malformed-2/\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "a colon-spelled web ACL carrying no name",
            format!(
                "arn:aws:wafv2:{REGION}:{ACCOUNT}:global:webacl//\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "a slash-spelled web ACL carrying no id after its name",
            format!("arn:aws:wafv2:{REGION}:{ACCOUNT}:global/webacl/acl-malformed-3"),
        ),
    ];

    for (case, entry) in &rows {
        let router = router();
        let named = vec![distribution("E1MALFORMED"), entry.clone()];
        let refused = try_create(&router, "PRO", &named).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an entry outside WAF's form must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = invalid_resource_arn(entry);
        let message = refused.message(case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            subscription_count(&router, case).await,
            0,
            "case {case:?}: a refused create must store no subscription"
        );
    }
}
