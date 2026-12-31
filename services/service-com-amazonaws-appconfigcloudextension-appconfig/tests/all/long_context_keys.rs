// SPDX-License-Identifier: CC0-1.0

//! A request context KEY longer than the model's declared bound.
//!
//! The rule under test: of the bounds `RequestContext` declares, the service holds a request
//! to the ENTRY COUNT and to each entry's VALUE length; a context key is not held to its
//! declared length at all. A key past that bound is carried into the evaluation like any
//! other — a variant rule written against such a key selects its variant, and a rule on
//! another key selects its own — so a client whose context keys are composed (namespaced,
//! hashed, a concatenated path) is served rather than refused.
//!
//! The rows walk what the rule generalises over: the key's length (at the declared bound,
//! one character past it, and far past it), whether the over-long key is the one a rule
//! reads, what its value is, and how many such keys one context carries — beside the two
//! bounds that ARE enforced, so the rows that must be refused still are.
//!
//! Every case drives the real awsJson1_1 request path through the harness the cache suite
//! uses ([`super::extension_cache::Emulator`]).

use serde_json::{json, Map, Value};

use service_com_amazonaws_appconfigcloudextension_appconfig::state::{
    CacheKey, CachedConfiguration, CachedFlag, CachedVariant, VariantRule,
};

use super::extension_cache::{triple, Emulator};

/// The declared bound a context key and a context value each carry
/// (`smithy_query(query="shape",shape="RequestContextKey,RequestContextValue")`: `@length`
/// max 1024), and the entry count `RequestContext` itself declares (max 100).
const MAX_ENTRY_LENGTH: usize = 1024;
/// See [`MAX_ENTRY_LENGTH`].
const MAX_ENTRIES: usize = 100;

/// The flag every row asks for.
const FLAG: &str = "tiered";

/// A key of `length` characters, which is what the rows vary.
fn long_key(length: usize) -> String {
    "k".repeat(length)
}

/// The cached profile: one variant keyed on a short context key, and one keyed on a key far
/// past the declared bound — so an over-long key is not merely tolerated but EVALUATED.
fn profile(wide_key: &str) -> CachedConfiguration {
    CachedConfiguration::feature_flags([CachedFlag::new(FLAG)
        .enabled(false)
        .with_variant(
            CachedVariant::new("wide", VariantRule::equals(wide_key, "on")).enabled(true),
        )
        .with_variant(
            CachedVariant::new("premium", VariantRule::equals("tier", "gold")).enabled(true),
        )])
}

/// One request context, and what the flag read owes for it.
struct Row {
    case: String,
    context: Value,
    expect: Expect,
}

/// What a row's read owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// Served, with the variant the rules select.
    Variant(&'static str),
    /// Served, with no variant selected at all.
    NoVariant,
    /// Refused, by one of the two bounds the service does enforce.
    Refused,
}

/// A context of `entries` short entries, for the count bound.
fn filled(entries: usize) -> Value {
    let mut context = Map::new();
    for entry in 0..entries {
        context.insert(format!("k{entry}"), json!("v"));
    }
    Value::Object(context)
}

fn rows(wide_key: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    // A key AT the bound, one past it and far past it: each beside a `tier` the other rule
    // reads, so the read must answer that rule's variant.
    for length in [MAX_ENTRY_LENGTH, MAX_ENTRY_LENGTH + 1, 2 * MAX_ENTRY_LENGTH] {
        rows.push(Row {
            case: format!("a {length}-character key beside the key a rule reads"),
            context: json!({ "tier": "gold", long_key(length): "x" }),
            expect: Expect::Variant("premium"),
        });
    }
    // The over-long key IS the key a rule reads: its value decides the variant, which is
    // what proves the entry reached the evaluation.
    rows.push(Row {
        case: format!("the {}-character key a rule reads, set to on", wide_key.len()),
        context: json!({ "tier": "gold", wide_key: "on" }),
        expect: Expect::Variant("wide"),
    });
    rows.push(Row {
        case: format!("the {}-character key a rule reads, set to off", wide_key.len()),
        context: json!({ "tier": "gold", wide_key: "off" }),
        expect: Expect::Variant("premium"),
    });
    rows.push(Row {
        case: "an over-long key a rule reads, with no other rule matching".to_string(),
        context: json!({ wide_key: "on" }),
        expect: Expect::Variant("wide"),
    });
    rows.push(Row {
        case: "an over-long key no rule reads at all".to_string(),
        context: json!({ long_key(3 * MAX_ENTRY_LENGTH): "on" }),
        expect: Expect::NoVariant,
    });
    // Several over-long keys at once.
    rows.push(Row {
        case: "three over-long keys in one context".to_string(),
        context: json!({
            "tier": "gold",
            long_key(MAX_ENTRY_LENGTH + 1): "x",
            long_key(MAX_ENTRY_LENGTH + 2): "y",
            long_key(4 * MAX_ENTRY_LENGTH): "z",
        }),
        expect: Expect::Variant("premium"),
    });
    // The VALUE bound, which IS enforced, on an entry whose key is over-long.
    rows.push(Row {
        case: "an over-long key carrying a value one character past its bound".to_string(),
        context: json!({ long_key(MAX_ENTRY_LENGTH + 1): "v".repeat(MAX_ENTRY_LENGTH + 1) }),
        expect: Expect::Refused,
    });
    // The entry count, which is enforced however long the keys are — the count the model
    // admits is served, and one entry past it is refused.
    rows.push(Row {
        case: format!("{MAX_ENTRIES} entries, the count the model admits"),
        context: filled(MAX_ENTRIES),
        expect: Expect::NoVariant,
    });
    rows.push(Row {
        case: format!("{} entries, one past the count", MAX_ENTRIES + 1),
        context: filled(MAX_ENTRIES + 1),
        expect: Expect::Refused,
    });
    rows
}

/// RULE: a context key past the length the model declares is served and evaluated; only the
/// entry count and the value length are refused.
#[tokio::test]
async fn a_context_key_past_the_declared_bound_is_served_and_evaluated() {
    let emulator = Emulator::new();
    let key = CacheKey::new("my-app", "prod", "tiered-flags");
    let wide_key = long_key(MAX_ENTRY_LENGTH + 1);
    emulator.cache(key.clone(), profile(&wide_key));

    for row in rows(&wide_key) {
        let mut body = triple(&key);
        body["flag"] = json!(FLAG);
        body["context"] = row.context.clone();
        let reply = emulator.call("GetFlag", &body).await;
        let case = &row.case;
        if row.expect == Expect::Refused {
            assert_eq!(
                reply.status, 400,
                "case {case}: expected the enforced bound to refuse it, got {} body {}",
                reply.status, reply.body
            );
            continue;
        }
        assert_eq!(
            reply.status, 200,
            "case {case}: expected the read to be served, got {} body {}",
            reply.status, reply.body
        );
        let (variant, enabled) = match row.expect {
            // A variant the context selected serves the flag as on; a context that selected
            // none is served the flag's own values, which are off.
            Expect::Variant(variant) => (json!(variant), json!(true)),
            _ => (Value::Null, json!(false)),
        };
        assert_eq!(
            reply.body["variant"], variant,
            "case {case}: expected the variant {variant}, got {}",
            reply.body
        );
        assert_eq!(
            reply.body["enabled"], enabled,
            "case {case}: expected enabled {enabled}, got {}",
            reply.body
        );
    }
}

/// RULE: the entry a 100-entry context that also carries an over-long key makes is still
/// within the count, so the two bounds are independent: the count is enforced on the number
/// of entries whatever their keys are.
#[tokio::test]
async fn the_entry_count_is_enforced_whatever_the_keys_are() {
    let emulator = Emulator::new();
    let key = CacheKey::new("my-app", "prod", "tiered-flags");
    let wide_key = long_key(MAX_ENTRY_LENGTH + 1);
    emulator.cache(key.clone(), profile(&wide_key));

    // (how many of the entries are over-long keys, how many entries in all, whether served)
    let cases: Vec<(usize, usize, bool)> = vec![
        (1, MAX_ENTRIES, true),
        (10, MAX_ENTRIES, true),
        (MAX_ENTRIES, MAX_ENTRIES, true),
        (1, MAX_ENTRIES + 1, false),
        (MAX_ENTRIES + 1, MAX_ENTRIES + 1, false),
    ];
    for (over_long, entries, served) in cases {
        let mut context = Map::new();
        for entry in 0..entries {
            let name = if entry < over_long {
                format!("{}{entry}", long_key(MAX_ENTRY_LENGTH + 1))
            } else {
                format!("k{entry}")
            };
            context.insert(name, json!("v"));
        }
        let mut body = triple(&key);
        body["flag"] = json!(FLAG);
        body["context"] = Value::Object(context);
        let reply = emulator.call("GetFlag", &body).await;
        assert_eq!(
            reply.status == 200,
            served,
            "case {entries} entries, {over_long} of them over-long: expected {}, got {} body \
             {}",
            if served { "a served read" } else { "a refusal" },
            reply.status,
            reply.body
        );
    }
}
