// SPDX-License-Identifier: CC0-1.0

//! What a configuration profile that holds NO FLAG DOCUMENT still serves.
//!
//! RULE: the refusal a flag read of such a profile gets
//! ([`super::flag_read_without_a_flag_document`]) says nothing about the OTHER read —
//! `GetConfiguration` serves that profile's bytes and its media type, before the refused flag
//! read and after it, because both reads are computed from the one cache entry and neither
//! writes ("Nothing is written: this operation is `@readonly`", `GetFlag`).
//!
//! The rows walk what the rule generalises over: what the content IS (a JSON object of
//! flag-shaped data, a JSON string, plain text, no content at all) and which media type the
//! entry carries.
//!
//! Every case drives the real awsJson1_1 request path through the harness the cache suite
//! uses ([`super::extension_cache::Emulator`]).

use serde_json::json;

use service_com_amazonaws_appconfigcloudextension_appconfig::state::{
    CacheKey, CachedConfiguration,
};

use super::extension_cache::{triple, Emulator};

/// The flag every row asks for.
const FLAG: &str = "rollout";

/// One cached configuration that holds no flag document.
struct Row {
    case: &'static str,
    configuration: CachedConfiguration,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "freeform-holding-a-flags-document",
            configuration: CachedConfiguration::freeform(
                "application/json",
                json!({"rollout": {"enabled": true}}).to_string().into_bytes(),
            ),
        },
        Row {
            case: "freeform-holding-a-json-string",
            configuration: CachedConfiguration::freeform(
                "application/json",
                br#""rollout""#.to_vec(),
            ),
        },
        Row {
            case: "freeform-holding-plain-text",
            configuration: CachedConfiguration::freeform("text/plain", b"rollout=on".to_vec()),
        },
        Row {
            case: "freeform-holding-no-content",
            configuration: CachedConfiguration::freeform("text/plain", Vec::new()),
        },
    ]
}

/// RULE: a refused flag read leaves the configuration read exactly as it found it.
#[tokio::test]
async fn the_configuration_read_of_a_profile_without_flags_is_served() {
    for row in rows() {
        let emulator = Emulator::new();
        let key = CacheKey::new("my-app", "prod", row.case);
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
