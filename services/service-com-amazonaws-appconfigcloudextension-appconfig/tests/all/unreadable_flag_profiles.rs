// SPDX-License-Identifier: CC0-1.0

//! A flag read of a configuration that holds no FLAG DOCUMENT at all.
//!
//! The rule under test: `GetFlag` answers a flag of a feature flag configuration profile, so
//! a read of a configuration whose content is not a flag document cannot be answered at all —
//! whatever that content happens to hold. It is the modelled `ValidationException` (HTTP 400,
//! `reason` `FIELD_VALIDATION_FAILED`) whose `semanticError` carries the problem
//! `FLAG_UNREADABLE`, the `flag` item and the flag key sent, and whose message names the
//! remediation: a configuration type that supports flags. That is a DIFFERENT failure from a
//! flag document that configures no flag under the key asked for (`FLAG_NOT_FOUND`), because
//! the two call for opposite actions — deploy a flag profile, or fix the key — and a client
//! branches on `problem`.
//!
//! The rows walk what the rule generalises over: what the unreadable content IS (a JSON
//! object of flag-shaped data, a JSON string, plain text, no content at all), whether that
//! content happens to carry a key of the flag's name, and whether a request context was sent
//! — beside a real flag profile that configures the flag, one that does not, and one that
//! configures none, which are the `FLAG_NOT_FOUND` side of the same split.
//!
//! Every case drives the real awsJson1_1 request path through the harness the cache suite
//! uses ([`super::extension_cache::Emulator`]).

use serde_json::json;

use service_com_amazonaws_appconfigcloudextension_appconfig::ops::types::{
    FlagAttributeValue, VALIDATION_EXCEPTION_REASON_VALUES,
};
use service_com_amazonaws_appconfigcloudextension_appconfig::state::{
    CacheKey, CachedConfiguration, CachedFlag,
};

use super::extension_cache::{triple, Emulator};

/// The flag every row asks for.
const FLAG: &str = "rollout";

/// What one cached profile answers a flag read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The flag is served.
    Served,
    /// The profile holds a flag document and configures no flag under the key.
    NotFound,
    /// The profile holds no flag document at all.
    Unreadable,
}

/// One cached profile, and what a flag read of it owes.
struct Row {
    case: &'static str,
    configuration: CachedConfiguration,
    answer: Answer,
}

/// The flags document a feature flag profile holds, which one freeform row holds the bytes
/// of: the same content, read two ways.
fn flags_json() -> Vec<u8> {
    json!({"rollout": {"enabled": true, "share": 10.0}})
        .to_string()
        .into_bytes()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a freeform profile holding the same flags document a flag profile would",
            configuration: CachedConfiguration::freeform("application/json", flags_json()),
            answer: Answer::Unreadable,
        },
        Row {
            case: "a freeform profile holding a JSON object with the flag's own key",
            configuration: CachedConfiguration::freeform(
                "application/json",
                json!({ FLAG: "yes" }).to_string().into_bytes(),
            ),
            answer: Answer::Unreadable,
        },
        Row {
            case: "a freeform profile holding a JSON string",
            configuration: CachedConfiguration::freeform("application/json", br#""rollout""#.to_vec()),
            answer: Answer::Unreadable,
        },
        Row {
            case: "a freeform profile holding plain text",
            configuration: CachedConfiguration::freeform("text/plain", b"rollout=on".to_vec()),
            answer: Answer::Unreadable,
        },
        Row {
            case: "a freeform profile holding no content at all",
            configuration: CachedConfiguration::freeform("text/plain", Vec::new()),
            answer: Answer::Unreadable,
        },
        Row {
            case: "a flag profile that configures the flag",
            configuration: CachedConfiguration::feature_flags([CachedFlag::new(FLAG)
                .enabled(true)
                .with_attribute("share", FlagAttributeValue::Number(10.0))]),
            answer: Answer::Served,
        },
        Row {
            case: "a flag profile that configures another flag",
            configuration: CachedConfiguration::feature_flags([
                CachedFlag::new("banner").enabled(true)
            ]),
            answer: Answer::NotFound,
        },
        Row {
            case: "a flag profile that configures no flag",
            configuration: CachedConfiguration::feature_flags([]),
            answer: Answer::NotFound,
        },
    ]
}

/// The one refusal a flag read of a configuration holding no flag document answers, as AWS
/// words it: fixed text with the flag key and the configuration profile taken from the
/// request.
fn unreadable_message(configuration: &str) -> String {
    format!(
        "unable to read flag '{FLAG}' from configuration '{configuration}'; use a \
         configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)"
    )
}

/// RULE: a flag read of a configuration that holds no flag document is `FLAG_UNREADABLE`
/// with AWS's remediation message, while a flag document that configures no such flag is
/// `FLAG_NOT_FOUND` — and the content the unreadable profile holds never changes which.
#[tokio::test]
async fn a_flag_read_of_a_configuration_without_flags_is_unreadable() {
    for row in rows() {
        // Each row gets its own triple, so the profile identifier the message carries is the
        // one the request sent.
        let emulator = Emulator::new();
        let key = CacheKey::new("my-app", "prod", row.case.replace(' ', "-"));
        emulator.cache(key.clone(), row.configuration.clone());

        for context in [None, Some(json!({"tier": "gold"}))] {
            let mut body = triple(&key);
            body["flag"] = json!(FLAG);
            if let Some(context) = context.clone() {
                body["context"] = context;
            }
            let reply = emulator.call("GetFlag", &body).await;
            let case = row.case;
            if row.answer == Answer::Served {
                assert_eq!(
                    reply.status, 200,
                    "case {case}: expected the flag to be served, got {} body {}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.body["enabled"],
                    json!(true),
                    "case {case}: expected the configured switch, got {}",
                    reply.body
                );
                continue;
            }
            assert_eq!(
                reply.status, 400,
                "case {case}: expected 400, got {} body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code(),
                "ValidationException",
                "case {case}: expected ValidationException, got {}",
                reply.body
            );
            assert_eq!(
                reply.text("reason"),
                "FIELD_VALIDATION_FAILED",
                "case {case}: expected the field-validation reason, got {}",
                reply.body
            );
            assert!(
                VALIDATION_EXCEPTION_REASON_VALUES.contains(&reply.text("reason").as_str()),
                "case {case}: the reason must be one the model declares \
                 ({VALIDATION_EXCEPTION_REASON_VALUES:?}), got {}",
                reply.body
            );
            let semantic = &reply.body["errors"][0]["semanticError"];
            let (problem, message) = if row.answer == Answer::Unreadable {
                (
                    "FLAG_UNREADABLE",
                    unreadable_message(key.configuration.as_str()),
                )
            } else {
                (
                    "FLAG_NOT_FOUND",
                    format!(
                        "flag '{FLAG}' not found in configuration '{}'",
                        key.configuration
                    ),
                )
            };
            assert_eq!(
                semantic["problem"],
                json!(problem),
                "case {case}: expected the {problem} semantic error, got {}",
                reply.body
            );
            assert_eq!(
                semantic["item"],
                json!("flag"),
                "case {case}: the problem is about the flag member, got {}",
                reply.body
            );
            assert_eq!(
                semantic["value"],
                json!(FLAG),
                "case {case}: expected the flag key sent, got {}",
                reply.body
            );
            assert_eq!(
                reply.text("message"),
                message,
                "case {case}: expected {message:?}, got {}",
                reply.body
            );
            assert!(
                reply.body.get("enabled").is_none(),
                "case {case}: a refusal reports no switch, got {}",
                reply.body
            );
        }
    }
}

/// RULE: the flag read's refusal says nothing about the OTHER read — `GetConfiguration` of
/// the same profile serves its bytes and its media type, before and after.
#[tokio::test]
async fn the_configuration_read_of_an_unreadable_profile_is_served() {
    for row in rows() {
        if row.answer != Answer::Unreadable {
            continue;
        }
        let emulator = Emulator::new();
        let key = CacheKey::new("my-app", "prod", row.case.replace(' ', "-"));
        emulator.cache(key.clone(), row.configuration.clone());
        let case = row.case;

        let before = emulator.get_configuration(&key).await;
        let mut body = triple(&key);
        body["flag"] = json!(FLAG);
        let refused = emulator.call("GetFlag", &body).await;
        let after = emulator.get_configuration(&key).await;

        assert_eq!(
            refused.status, 400,
            "case {case}: the flag read is refused, got {}",
            refused.body
        );
        for (when, reply) in [("before", &before), ("after", &after)] {
            assert_eq!(
                reply.status, 200,
                "case {case} ({when}): GetConfiguration must be served, got {} body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.content(),
                row.configuration.content(),
                "case {case} ({when}): expected the cached bytes, got {:?}",
                String::from_utf8_lossy(&reply.content())
            );
            assert_eq!(
                reply.text("contentType"),
                row.configuration.content_type(),
                "case {case} ({when}): expected the cached media type, got {}",
                reply.body
            );
        }
    }
}
