// SPDX-License-Identifier: CC0-1.0

//! A cache behaviour caches under ONE cache key, end to end over HTTP.
//!
//! RULE: "a `DefaultCacheBehavior` must include either a `CachePolicyId` or `ForwardedValues`"
//! (`smithy_query(query="shape",shape="DefaultCacheBehavior")`), and the deprecated group is the
//! other of the two: `ForwardedValues` with the three TTLs that travel with it, each documented
//! as "deprecated. We recommend that you use the `MinTTL` field in a cache policy instead of
//! this field". So a behaviour that ATTACHES a cache policy describes its cache key there and
//! may state no member of the deprecated group beside it: such a configuration is refused with
//! `InvalidArgument` (HTTP 400) naming the member that cannot be there, and nothing is created.
//! A behaviour that attaches no policy states the group itself, which is the configuration that
//! lands.
//!
//! The rule is read on the way IN, on every path that stores a `DistributionConfig`, so the
//! update path refuses the same configuration the create path refuses.
//!
//! ORDER: for a MULTI-TENANT distribution those members are no members of the configuration at
//! all — "this field only supports standard distributions" — so such a configuration is refused
//! for its TENANCY first, under that rule's own sentence, whether or not it attaches a policy.
//! And a behaviour stating SEVERAL of the deprecated members beside a policy is refused for the
//! first one the service rejects: the TTL triple before the `ForwardedValues` cache key, the
//! minimum first — the same order in which a behaviour that states NEITHER cache key is
//! demanded `MinTTL`.
//!
//! What the rows span: each member of the deprecated group, in the default cache behaviour and
//! in an ordered one, against a behaviour that attaches a policy and one that does not; which
//! SUBSET of the group a behaviour states together; both write paths; and both connection
//! modes.
//!
//! The harness (the router, the request helpers and the element scanner) is the
//! [`crate::distribution_lifecycle`] suite's, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::multi_tenant_direct_only_message;

use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, update_distribution, Answer, API_VERSION,
};

/// The AWS-managed cache policy `Managed-CachingOptimized`, named by the id CloudFront
/// publishes for it: the cache key a behaviour attaches instead of the deprecated group.
const MANAGED_CACHE_POLICY: &str =
    "<CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>";

/// The `TenantConfig` a multi-tenant configuration carries, so its tenancy is stated by the
/// member that "only supports multi-tenant distributions" as well as by its connection mode.
const TENANT_CONFIG: &str = "<TenantConfig><ParameterDefinitions>\
     <member><Name>tenantName</Name><Definition><StringSchema>\
     <Required>false</Required></StringSchema></Definition></member>\
     </ParameterDefinitions></TenantConfig>";

/// Every member of the deprecated cache-key group, as the MODEL names it and as a behaviour
/// states it — in the order `DefaultCacheBehavior` declares them.
const LEGACY_MEMBERS: [(&str, &str); 4] = [
    (
        "ForwardedValues",
        "<ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>",
    ),
    ("MinTTL", "<MinTTL>0</MinTTL>"),
    ("DefaultTTL", "<DefaultTTL>86400</DefaultTTL>"),
    ("MaxTTL", "<MaxTTL>31536000</MaxTTL>"),
];

/// The whole deprecated group, which is the cache key a behaviour attaching no policy states.
fn legacy_group() -> String {
    LEGACY_MEMBERS
        .iter()
        .map(|(_, xml)| *xml)
        .collect::<Vec<&str>>()
        .join("")
}

/// Where a row states the member under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    /// Inside the `DefaultCacheBehavior`.
    Default,
    /// Inside an ordered `CacheBehavior`.
    Ordered,
}

/// One `DistributionConfig`: `default_extra` and `ordered_extra` are what the row states inside
/// each behaviour, `cache_key` the cache key both behaviours attach (empty for a behaviour that
/// attaches none), `price_class` the member an UPDATE has to state (an update submits the
/// configuration whole) and `tenancy` the connection mode members.
fn config_xml(
    reference: &str,
    default_extra: &str,
    ordered_extra: Option<&str>,
    cache_key: &str,
    price_class: &str,
    tenancy: &str,
) -> String {
    let ordered = ordered_extra
        .map(|extra| {
            format!(
                "<CacheBehaviors><Quantity>1</Quantity><Items><CacheBehavior>\
                 <PathPattern>/assets/*</PathPattern><TargetOriginId>primary</TargetOriginId>\
                 <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{extra}{cache_key}\
                 </CacheBehavior></Items></CacheBehaviors>"
            )
        })
        .unwrap_or_default();
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>origin.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{default_extra}{cache_key}\
         </DefaultCacheBehavior>{ordered}\
         <Comment>{reference}</Comment>{price_class}\
         <Enabled>true</Enabled>{tenancy}\
         </DistributionConfig>"
    )
}

/// The `PriceClass` an UPDATE states: a configuration that leaves it out is incomplete for an
/// update, which submits the configuration whole. A multi-tenant configuration states none of
/// it — the member "only supports standard distributions".
const UPDATE_PRICE_CLASS: &str = "<PriceClass>PriceClass_All</PriceClass>";

/// The document for one row: `member_xml` stated in `behaviour`, beside `cache_key`, under the
/// tenancy `tenancy`. An ordered behaviour needs a default behaviour beside it, which attaches
/// the same cache key the row is about and states nothing else.
fn document(
    reference: &str,
    member_xml: &str,
    behaviour: Behaviour,
    cache_key: &str,
    tenancy: &str,
) -> String {
    match behaviour {
        Behaviour::Default => config_xml(reference, member_xml, None, cache_key, "", tenancy),
        Behaviour::Ordered => {
            config_xml(reference, "", Some(member_xml), cache_key, "", tenancy)
        }
    }
}

/// Assert `answer` is the refusal naming `member`, and that it created nothing.
fn assert_refused(case: &str, expected: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidArgument",
        "case {case:?}: expected InvalidArgument, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    assert!(
        answer.root().find_text("Id").is_none(),
        "case {case:?}: a refused create mints no distribution, got {}",
        answer.raw
    );
}

/// RULE: a behaviour that attaches a cache policy may state no member of the deprecated
/// cache-key group beside it, in either behaviour, on both create paths.
#[tokio::test]
async fn a_cache_policy_excludes_the_deprecated_cache_key_members() {
    let router = emulator();

    for (member, member_xml) in LEGACY_MEMBERS {
        for behaviour in [Behaviour::Default, Behaviour::Ordered] {
            let case = format!("{member} in the {behaviour:?} behaviour beside a cache policy");
            let reference = format!("cache-key-{member}-{behaviour:?}").to_lowercase();
            let answer = create_distribution(
                &router,
                &document(&reference, member_xml, behaviour, MANAGED_CACHE_POLICY, ""),
            )
            .await;
            let expected = format!(
                "The parameter {member} cannot be used when a cache policy is associated to the \
                 cache behavior."
            );
            assert_refused(&case, &expected, &answer);
        }
    }
}

/// RULE: when a behaviour states SEVERAL members of the deprecated group beside a cache policy,
/// the refusal names the FIRST one the service rejects, which is the TTL triple's own order
/// before the `ForwardedValues` cache key — `MinTTL`, then `DefaultTTL`, then `MaxTTL`, then
/// `ForwardedValues`. That is the one order this rule is read in: a behaviour stating NEITHER
/// cache key is demanded `MinTTL` first too.
///
/// The rows span which SUBSET of the group the behaviour states, in both behaviours; one row
/// states the whole group in reverse document order, because what decides the member named is
/// which member was stated and never where in the document it appeared.
#[tokio::test]
async fn the_first_member_the_service_rejects_is_the_one_named() {
    let router = emulator();

    // (case, the members the behaviour states, the member the refusal has to name)
    let rows: [(&str, &[&str], &str); 7] = [
        ("the whole deprecated group", &["ForwardedValues", "MinTTL", "DefaultTTL", "MaxTTL"], "MinTTL"),
        ("the whole group in reverse order", &["MaxTTL", "DefaultTTL", "MinTTL", "ForwardedValues"], "MinTTL"),
        ("the TTL triple alone", &["MinTTL", "DefaultTTL", "MaxTTL"], "MinTTL"),
        ("the minimum beside the cache key", &["ForwardedValues", "MinTTL"], "MinTTL"),
        ("every member but the minimum", &["ForwardedValues", "DefaultTTL", "MaxTTL"], "DefaultTTL"),
        ("the maximum beside the cache key", &["ForwardedValues", "MaxTTL"], "MaxTTL"),
        ("the cache key alone", &["ForwardedValues"], "ForwardedValues"),
    ];

    for (row, (case, stated, expected_member)) in rows.into_iter().enumerate() {
        let member_xml: String = stated
            .iter()
            .map(|member| {
                LEGACY_MEMBERS
                    .iter()
                    .find(|(name, _)| name == member)
                    .map(|(_, xml)| *xml)
                    .unwrap_or_else(|| panic!("case {case:?}: {member} is no member of the group"))
            })
            .collect::<Vec<&str>>()
            .join("");
        for behaviour in [Behaviour::Default, Behaviour::Ordered] {
            let case = format!("{case} in the {behaviour:?} behaviour");
            let reference = format!("cache-key-order-{row}-{behaviour:?}").to_lowercase();
            let answer = create_distribution(
                &router,
                &document(&reference, &member_xml, behaviour, MANAGED_CACHE_POLICY, ""),
            )
            .await;
            let expected = format!(
                "The parameter {expected_member} cannot be used when a cache policy is associated \
                 to the cache behavior."
            );
            assert_refused(&case, &expected, &answer);
        }
    }
}

/// RULE, the other way round: the SAME members are the cache key of a behaviour that attaches
/// no policy, and a behaviour that attaches one and states none of them is stored — so the
/// refusal is about the two being stated together and nothing else.
#[tokio::test]
async fn either_cache_key_by_itself_is_stored() {
    let router = emulator();

    // (case, what the default behaviour states, the cache key it attaches)
    let rows: [(&str, String, &str); 2] = [
        (
            "the deprecated group by itself",
            legacy_group(),
            "",
        ),
        ("a cache policy by itself", String::new(), MANAGED_CACHE_POLICY),
    ];
    for (index, (case, default_extra, cache_key)) in rows.into_iter().enumerate() {
        let reference = format!("cache-key-alone-{index}");
        let answer = create_distribution(
            &router,
            &config_xml(&reference, &default_extra, None, cache_key, "", ""),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected HTTP 201, got {} with {}",
            answer.status, answer.raw
        );
        let id = answer.root().find_text("Id").unwrap_or_default().to_string();

        // ROUND TRIP: the stored configuration carries the cache key that was submitted.
        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the distribution to read back, got {} with {}",
            read.status, read.raw
        );
        let stored = read
            .root()
            .text_at("DistributionConfig/DefaultCacheBehavior/CachePolicyId");
        if cache_key.is_empty() {
            assert_eq!(
                stored, None,
                "case {case:?}: a behaviour on the deprecated group attaches no policy, got {}",
                read.raw
            );
            assert!(
                read.root()
                    .at("DistributionConfig/DefaultCacheBehavior/ForwardedValues")
                    .is_some(),
                "case {case:?}: expected the stored behaviour to carry the group it submitted, \
                 got {}",
                read.raw
            );
        } else {
            assert_eq!(
                stored,
                Some("658327ea-f89d-4fab-a63d-7e88639e58f6"),
                "case {case:?}: expected the stored behaviour to attach the policy it submitted, \
                 got {}",
                read.raw
            );
        }
    }
}

/// RULE: the same reading on the UPDATE path — a configuration the create refuses cannot be
/// stored by an update either, and the refused update leaves the distribution as it was.
#[tokio::test]
async fn an_update_cannot_state_both_cache_keys() {
    let router = emulator();
    let reference = "cache-key-update";
    let created = create_distribution(
        &router,
        &config_xml(reference, "", None, MANAGED_CACHE_POLICY, "", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().find_text("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    for (member, member_xml) in LEGACY_MEMBERS {
        let case = format!("an update stating {member} beside the cache policy");
        let refused = update_distribution(
            &router,
            &id,
            &config_xml(
                reference,
                member_xml,
                None,
                MANAGED_CACHE_POLICY,
                UPDATE_PRICE_CLASS,
                "",
            ),
            Some(&etag),
        )
        .await;
        let expected = format!(
            "The parameter {member} cannot be used when a cache policy is associated to the \
             cache behavior."
        );
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {}",
            refused.status, refused.raw
        );
        let message = refused.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.header("etag"),
            etag,
            "case {case:?}: a refused update mints no new version, got {:?}",
            read.header("etag")
        );
    }
}

/// RULE: on a MULTI-TENANT configuration those members are no members at all, so such a
/// configuration is refused for its TENANCY — ahead of the cache-key rule, and whether or not
/// the behaviour attaches a policy.
#[tokio::test]
async fn a_multi_tenant_configuration_is_refused_for_its_tenancy_first() {
    let router = emulator();
    let tenancy = format!("<ConnectionMode>tenant-only</ConnectionMode>{TENANT_CONFIG}");

    for (member, member_xml) in LEGACY_MEMBERS {
        for (position, cache_key) in [MANAGED_CACHE_POLICY, ""].into_iter().enumerate() {
            let case = format!(
                "{member} on a multi-tenant configuration {}",
                if cache_key.is_empty() {
                    "attaching no cache policy"
                } else {
                    "attaching a cache policy"
                }
            );
            let reference = format!("cache-key-tenant-{member}-{position}").to_lowercase();
            let answer = create_distribution(
                &router,
                &document(&reference, member_xml, Behaviour::Default, cache_key, &tenancy),
            )
            .await;
            assert_refused(&case, &multi_tenant_direct_only_message(member), &answer);
        }
    }
}
