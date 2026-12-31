// SPDX-License-Identifier: CC0-1.0

//! The VARIANT a flag's served value came from, in the document `GetConfiguration` renders.
//!
//! The rule under test: a flag whose served value is selected from a NAMED variant carries
//! that variant's name in the rendered document, under the `_variant` key, beside the flag's
//! own `enabled` switch and the attribute values in force; a flag no variant was selected
//! for carries no such key, which is what a flag with no variants at all always renders as.
//! So the bulk read reports the variant dimension the per-flag read reports in `variant`,
//! and a client reading the whole profile in one call can attribute every value it is given.
//!
//! The rows walk what the rule generalises over: a flag with no variants, one whose default
//! (rule-less) variant is selected because no context was sent, a selected variant that is
//! ON and one that is OFF, and a flag of several variants where an earlier one wins — with
//! the per-flag read checked for the same flag, since the two reads are computed from one
//! stored profile.
//!
//! Every case drives the real awsJson1_1 request path through the harness the cache suite
//! uses ([`super::extension_cache::Emulator`]).

use serde_json::{json, Value};

use service_com_amazonaws_appconfigcloudextension_appconfig::ops::types::FlagAttributeValue;
use service_com_amazonaws_appconfigcloudextension_appconfig::state::{
    CacheKey, CachedConfiguration, CachedFlag, CachedVariant, VariantRule,
};

use super::extension_cache::{triple, Emulator};

/// One flag of the profile, and the entry the rendered document owes for it with no request
/// context.
struct FlagCase {
    case: &'static str,
    flag: CachedFlag,
    entry: Value,
}

/// The rows, each a flag of one profile: the document is keyed by flag key, so one read
/// renders every row at once.
fn flag_cases() -> Vec<FlagCase> {
    vec![
        FlagCase {
            case: "a flag with no variants at all",
            flag: CachedFlag::new("banner")
                .enabled(true)
                .with_attribute("color", FlagAttributeValue::String("teal".to_string())),
            // No variant was selected, so the entry is the flag's own values alone.
            entry: json!({"enabled": true, "color": "teal"}),
        },
        FlagCase {
            case: "a default variant that serves the flag as off",
            flag: CachedFlag::new("pricing").enabled(true).with_variant(
                CachedVariant::new("basic", VariantRule::Always)
                    .enabled(false)
                    .with_attribute("tier", FlagAttributeValue::Number(1.0)),
            ),
            // A disabled variant carries no attribute values, and is still attributed.
            entry: json!({"enabled": false, "_variant": "basic"}),
        },
        FlagCase {
            case: "a default variant that serves the flag as on",
            flag: CachedFlag::new("search")
                .enabled(false)
                .with_variant(CachedVariant::new("wide", VariantRule::Always).enabled(true).
                    with_attribute("depth", FlagAttributeValue::Number(3.0))),
            entry: json!({"enabled": true, "_variant": "wide", "depth": 3.0}),
        },
        FlagCase {
            case: "several variants, the first whose rule matches every context",
            flag: CachedFlag::new("checkout")
                .enabled(false)
                .with_variant(
                    CachedVariant::new("premium", VariantRule::equals("plan", "pro")).enabled(true),
                )
                .with_variant(CachedVariant::new("standard", VariantRule::Always).enabled(true))
                .with_variant(CachedVariant::new("never", VariantRule::Always).enabled(false)),
            entry: json!({"enabled": true, "_variant": "standard"}),
        },
        FlagCase {
            case: "a flag whose only variant matches nothing with no context",
            flag: CachedFlag::new("rollout")
                .enabled(true)
                .with_attribute("share", FlagAttributeValue::Number(10.0))
                .with_variant(
                    CachedVariant::new("wide", VariantRule::equals("plan", "pro")).enabled(false),
                ),
            // No variant matched, so the flag answers its own values and names none.
            entry: json!({"enabled": true, "share": 10.0}),
        },
    ]
}

/// RULE: the rendered document names the variant a flag's served value came from, under
/// `_variant`, and names none for a flag no variant was selected for.
#[tokio::test]
async fn the_rendered_document_names_the_variant_a_value_came_from() {
    let emulator = Emulator::new();
    let key = CacheKey::new("my-app", "prod", "variant-flags");
    let cases = flag_cases();
    emulator.cache(
        key.clone(),
        CachedConfiguration::feature_flags(cases.iter().map(|case| case.flag.clone())),
    );

    let document = emulator.get_configuration(&key).await.document();
    for case in &cases {
        let flag = case.flag.key();
        assert_eq!(
            document[flag], case.entry,
            "case {}: expected the entry {} for {flag}, got {}",
            case.case, case.entry, document[flag]
        );
    }
}

/// RULE: the two reads agree about the variant — the name the document carries under
/// `_variant` is the one `GetFlag` reports in `variant` for the same (empty) context, and
/// both are absent together.
#[tokio::test]
async fn the_document_and_the_per_flag_read_name_one_variant() {
    let emulator = Emulator::new();
    let key = CacheKey::new("my-app", "prod", "variant-flags");
    let cases = flag_cases();
    emulator.cache(
        key.clone(),
        CachedConfiguration::feature_flags(cases.iter().map(|case| case.flag.clone())),
    );

    let document = emulator.get_configuration(&key).await.document();
    for case in &cases {
        let flag = case.flag.key();
        let mut body = triple(&key);
        body["flag"] = json!(flag);
        let reply = emulator.call("GetFlag", &body).await;
        assert_eq!(
            reply.status, 200,
            "case {}: GetFlag {flag} expected 200, got {} body {}",
            case.case, reply.status, reply.body
        );
        assert_eq!(
            document[flag]["_variant"],
            reply.body["variant"],
            "case {}: the document's variant for {flag} must be the one GetFlag names, got \
             {} against {}",
            case.case,
            document[flag],
            reply.body
        );
        assert_eq!(
            document[flag]["enabled"],
            reply.body["enabled"],
            "case {}: the document's switch for {flag} must be the one GetFlag names, got \
             {} against {}",
            case.case,
            document[flag],
            reply.body
        );
    }
}

/// RULE: the variant a context selects is the one the per-flag read reports, while the
/// document — which is rendered with NO request context — keeps naming the variant an empty
/// context selects.
#[tokio::test]
async fn a_request_context_moves_the_per_flag_variant_and_not_the_document() {
    let emulator = Emulator::new();
    let key = CacheKey::new("my-app", "prod", "variant-flags");
    let cases = flag_cases();
    emulator.cache(
        key.clone(),
        CachedConfiguration::feature_flags(cases.iter().map(|case| case.flag.clone())),
    );

    let mut body = triple(&key);
    body["flag"] = json!("checkout");
    body["context"] = json!({"plan": "pro"});
    let reply = emulator.call("GetFlag", &body).await;
    assert_eq!(
        reply.body["variant"],
        json!("premium"),
        "the context must select the variant its rule names, got {}",
        reply.body
    );

    let document = emulator.get_configuration(&key).await.document();
    assert_eq!(
        document["checkout"],
        json!({"enabled": true, "_variant": "standard"}),
        "the document is rendered without request context, got {document}"
    );
}
