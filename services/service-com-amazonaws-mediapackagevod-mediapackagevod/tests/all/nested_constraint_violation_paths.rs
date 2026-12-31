// SPDX-License-Identifier: CC0-1.0

//! WHERE a refusal says a value broke a rule the model declares, and WHAT it says the rule
//! is — for a member nested inside a packaging block of `CreatePackagingConfiguration`.
//!
//! The rule under test, stated once: a request that breaks a constraint this service's MODEL
//! declares is refused with HTTP **422** `UnprocessableEntityException` whose `errors` map
//! attributes the violation to the path the REQUEST names that member by — the top-level
//! member under the name it travels on the wire, each member below it under the name the
//! model declares, and a list element as its 0-BASED position in brackets on the list member
//! (and no position at all when the ELEMENT itself is what failed, which is reported at the
//! list member's own path) — never the deserializer's internal 1-based `.<n>.member` step;
//! whose `message` states that same path in snake case followed by the violated rule; whose
//! value-set rule reads `must be in ['V1', 'V2', …]` over the values the model declares, each
//! quoted, in the order this API states them; and which, for a member the model REQUIRES
//! whose value is outside that set, states the presence violation first and the value-set
//! violation after it, comma-joined — a value outside the set is no value of the member, so
//! the member carries none.
//!
//! Each test is a TABLE, and the rows span what the rule generalises over rather than one
//! call: every enumerated member reachable inside the four packaging blocks (each of this
//! model's enumerated shapes at least once —
//! `smithy_query(query="shape",shape="AdMarkers,EncryptionMethod,ManifestLayout,PresetSpeke20Audio,PresetSpeke20Video,Profile,ScteMarkersSource,SegmentTemplateFormat,StreamOrder,__PeriodTriggersElement")`),
//! at several depths (a member of a block, of a structure three levels down, of a structure
//! inside a list element), at several list POSITIONS (the first element, the second, the
//! third), on a scalar list's element itself, and on both a required and an optional member.
//! Each refused row is paired with the same request carrying a value the model declares,
//! which must be SERVED — so the rule is about the value, not about the member.
//!
//! Every case drives real HTTP through the router the production binary builds. The harness
//! (`router`, `call`, the Region and the parent group) is the one
//! `tests/all/resource_tag_listing.rs` defines and `errors_of` the one
//! `tests/all/tag_restrictions.rs` defines, so this suite adds no second copy of either.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::resource_tag_listing::{call, create_parent_group, router, Answer, PARENT_GROUP, REGION};
use crate::tag_restrictions::errors_of;

/// The modelled refusal of an invalid request parameter
/// (`smithy_query(query="shape",shape="UnprocessableEntityException")` — `errorKind client`,
/// `httpError 422`).
const UNPROCESSABLE: (u16, &str) = (422, "UnprocessableEntityException");

/// The status a `CreatePackagingConfiguration` this service accepts is answered with.
const CREATED: u16 = 202;

/// A SPEKE key provider block carrying every member the model requires of one
/// (`smithy_query(query="shape",shape="SpekeKeyProvider")`: `RoleArn`, `SystemIds` and `Url`
/// are `@required`), so a row about an enumerated member inside it is refused for that member
/// and nothing else.
fn speke(contract: Option<Value>) -> Value {
    let mut provider = json!({
        "roleArn": format!(
            "arn:aws:iam::{}:role/MediaPackageVodSpeke",
            engine::emulator_account_id()
        ),
        "systemIds": ["81376844-f976-481e-a84e-cc25d39b0b33"],
        "url": "https://speke.example.com/v2/copyProtection",
    });
    if let Some(contract) = contract {
        provider["encryptionContractConfiguration"] = contract;
    }
    provider
}

/// One row: the package block a request carries, and what the refusal of it says.
struct Row {
    case: &'static str,
    /// The package block carrying a value outside the member's declared set.
    refused: Value,
    /// The same block carrying a value the model declares for that member.
    accepted: Value,
    /// The `errors` key the violation is attributed to.
    attribute: &'static str,
    /// The member path the `message` states, which is `attribute` in snake case.
    stated: &'static str,
    /// The clauses the refusal states for that member, in the order it states them.
    clauses: &'static [&'static str],
}

/// The value-set clause over the values `StreamOrder` declares, which three of the four
/// packaging blocks reach through `StreamSelection`
/// (`smithy_query(query="shape",shape="StreamOrder")`).
const STREAM_ORDER: &str =
    "must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', 'VIDEO_BITRATE_DESCENDING']";

/// The phrase this service states for a member carrying no value at all.
const MISSING: &str = "is missing";

/// Every enumerated member of a packaging block, each with the value set the model declares
/// for it and the path a refusal names it at.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a DASH manifest's profile, on the first element",
            refused: json!({ "dashPackage": { "dashManifests": [{ "profile": "HBBTV_2_0" }] } }),
            accepted: json!({ "dashPackage": { "dashManifests": [{ "profile": "HBBTV_1_5" }] } }),
            attribute: "dashPackage.DashManifests[0].Profile",
            stated: "dash_package.dash_manifests[0].profile",
            clauses: &["must be in ['NONE', 'HBBTV_1_5']"],
        },
        Row {
            case: "a DASH manifest's layout, on the SECOND element",
            refused: json!({ "dashPackage": { "dashManifests": [
                { "manifestName": "first" },
                { "manifestLayout": "WIDE" },
            ] } }),
            accepted: json!({ "dashPackage": { "dashManifests": [
                { "manifestName": "first" },
                { "manifestLayout": "COMPACT" },
            ] } }),
            attribute: "dashPackage.DashManifests[1].ManifestLayout",
            stated: "dash_package.dash_manifests[1].manifest_layout",
            clauses: &["must be in ['FULL', 'COMPACT']"],
        },
        Row {
            case: "a DASH manifest's SCTE marker source",
            refused: json!({ "dashPackage": { "dashManifests": [
                { "scteMarkersSource": "PLAYLIST" },
            ] } }),
            accepted: json!({ "dashPackage": { "dashManifests": [
                { "scteMarkersSource": "MANIFEST" },
            ] } }),
            attribute: "dashPackage.DashManifests[0].ScteMarkersSource",
            stated: "dash_package.dash_manifests[0].scte_markers_source",
            clauses: &["must be in ['SEGMENTS', 'MANIFEST']"],
        },
        Row {
            case: "a DASH manifest's stream order, three structures down",
            refused: json!({ "dashPackage": { "dashManifests": [
                { "streamSelection": { "streamOrder": "AUDIO_BITRATE_ASCENDING" } },
            ] } }),
            accepted: json!({ "dashPackage": { "dashManifests": [
                { "streamSelection": { "streamOrder": "VIDEO_BITRATE_DESCENDING" } },
            ] } }),
            attribute: "dashPackage.DashManifests[0].StreamSelection.StreamOrder",
            stated: "dash_package.dash_manifests[0].stream_selection.stream_order",
            clauses: &[STREAM_ORDER],
        },
        Row {
            case: "the DASH segment template format, a member of the block itself",
            refused: json!({ "dashPackage": {
                "dashManifests": [{}],
                "segmentTemplateFormat": "NUMBER_WITH_NOTHING",
            } }),
            accepted: json!({ "dashPackage": {
                "dashManifests": [{}],
                "segmentTemplateFormat": "TIME_WITH_TIMELINE",
            } }),
            attribute: "dashPackage.SegmentTemplateFormat",
            stated: "dash_package.segment_template_format",
            clauses: &[
                "must be in ['NUMBER_WITH_TIMELINE', 'TIME_WITH_TIMELINE', \
                 'NUMBER_WITH_DURATION']",
            ],
        },
        Row {
            case: "a DASH period trigger, where the list ELEMENT itself is what failed",
            refused: json!({ "dashPackage": {
                "dashManifests": [{}],
                "periodTriggers": ["BREAKS"],
            } }),
            accepted: json!({ "dashPackage": {
                "dashManifests": [{}],
                "periodTriggers": ["ADS"],
            } }),
            attribute: "dashPackage.PeriodTriggers",
            stated: "dash_package.period_triggers",
            clauses: &["must be in ['ADS']"],
        },
        Row {
            case: "an HLS manifest's ad markers",
            refused: json!({ "hlsPackage": { "hlsManifests": [{ "adMarkers": "ALL" }] } }),
            accepted: json!({ "hlsPackage": { "hlsManifests": [{ "adMarkers": "PASSTHROUGH" }] } }),
            attribute: "hlsPackage.HlsManifests[0].AdMarkers",
            stated: "hls_package.hls_manifests[0].ad_markers",
            clauses: &["must be in ['NONE', 'SCTE35_ENHANCED', 'PASSTHROUGH']"],
        },
        Row {
            case: "an HLS manifest's stream order",
            refused: json!({ "hlsPackage": { "hlsManifests": [
                { "streamSelection": { "streamOrder": "ORIGINAL_ORDER" } },
            ] } }),
            accepted: json!({ "hlsPackage": { "hlsManifests": [
                { "streamSelection": { "streamOrder": "ORIGINAL" } },
            ] } }),
            attribute: "hlsPackage.HlsManifests[0].StreamSelection.StreamOrder",
            stated: "hls_package.hls_manifests[0].stream_selection.stream_order",
            clauses: &[STREAM_ORDER],
        },
        Row {
            case: "the HLS encryption method, inside the block's encryption",
            refused: json!({ "hlsPackage": {
                "hlsManifests": [{}],
                "encryption": { "encryptionMethod": "AES_256", "spekeKeyProvider": speke(None) },
            } }),
            accepted: json!({ "hlsPackage": {
                "hlsManifests": [{}],
                "encryption": { "encryptionMethod": "SAMPLE_AES", "spekeKeyProvider": speke(None) },
            } }),
            attribute: "hlsPackage.Encryption.EncryptionMethod",
            stated: "hls_package.encryption.encryption_method",
            clauses: &["must be in ['AES_128', 'SAMPLE_AES']"],
        },
        Row {
            case: "a CMAF manifest's stream order, on the THIRD element",
            refused: json!({ "cmafPackage": { "hlsManifests": [
                { "manifestName": "first" },
                { "manifestName": "second" },
                { "streamSelection": { "streamOrder": "BITRATE" } },
            ] } }),
            accepted: json!({ "cmafPackage": { "hlsManifests": [
                { "manifestName": "first" },
                { "manifestName": "second" },
                { "streamSelection": { "streamOrder": "VIDEO_BITRATE_ASCENDING" } },
            ] } }),
            attribute: "cmafPackage.HlsManifests[2].StreamSelection.StreamOrder",
            stated: "cmaf_package.hls_manifests[2].stream_selection.stream_order",
            clauses: &[STREAM_ORDER],
        },
        Row {
            case: "the SPEKE 2.0 audio preset, a REQUIRED member four structures down",
            refused: json!({ "cmafPackage": {
                "hlsManifests": [{}],
                "encryption": { "spekeKeyProvider": speke(Some(json!({
                    "presetSpeke20Audio": "PRESET-AUDIO-4",
                    "presetSpeke20Video": "PRESET-VIDEO-1",
                }))) },
            } }),
            accepted: json!({ "cmafPackage": {
                "hlsManifests": [{}],
                "encryption": { "spekeKeyProvider": speke(Some(json!({
                    "presetSpeke20Audio": "PRESET-AUDIO-3",
                    "presetSpeke20Video": "PRESET-VIDEO-1",
                }))) },
            } }),
            attribute: "cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.\
                        PresetSpeke20Audio",
            stated: "cmaf_package.encryption.speke_key_provider.\
                     encryption_contract_configuration.preset_speke20_audio",
            clauses: &[
                MISSING,
                "must be in ['SHARED', 'UNENCRYPTED', 'PRESET-AUDIO-1', 'PRESET-AUDIO-2', \
                 'PRESET-AUDIO-3']",
            ],
        },
        Row {
            case: "the SPEKE 2.0 video preset, the other REQUIRED member of that contract",
            refused: json!({ "dashPackage": {
                "dashManifests": [{}],
                "encryption": { "spekeKeyProvider": speke(Some(json!({
                    "presetSpeke20Audio": "SHARED",
                    "presetSpeke20Video": "PRESET-VIDEO-9",
                }))) },
            } }),
            accepted: json!({ "dashPackage": {
                "dashManifests": [{}],
                "encryption": { "spekeKeyProvider": speke(Some(json!({
                    "presetSpeke20Audio": "SHARED",
                    "presetSpeke20Video": "UNENCRYPTED",
                }))) },
            } }),
            attribute: "dashPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.\
                        PresetSpeke20Video",
            stated: "dash_package.encryption.speke_key_provider.\
                     encryption_contract_configuration.preset_speke20_video",
            clauses: &[
                MISSING,
                "must be in ['SHARED', 'UNENCRYPTED', 'PRESET-VIDEO-1', 'PRESET-VIDEO-2', \
                 'PRESET-VIDEO-3', 'PRESET-VIDEO-4', 'PRESET-VIDEO-5', 'PRESET-VIDEO-6', \
                 'PRESET-VIDEO-7', 'PRESET-VIDEO-8']",
            ],
        },
        Row {
            case: "an MSS manifest's stream order",
            refused: json!({ "mssPackage": { "mssManifests": [
                { "streamSelection": { "streamOrder": "SMOOTH" } },
            ] } }),
            accepted: json!({ "mssPackage": { "mssManifests": [
                { "streamSelection": { "streamOrder": "ORIGINAL" } },
            ] } }),
            attribute: "mssPackage.MssManifests[0].StreamSelection.StreamOrder",
            stated: "mss_package.mss_manifests[0].stream_selection.stream_order",
            clauses: &[STREAM_ORDER],
        },
    ]
}

/// The create body carrying `block`, under `id`.
fn create_body(id: &str, block: &Value) -> Value {
    let mut body = json!({ "id": id, "packagingGroupId": PARENT_GROUP });
    if let Value::Object(members) = block {
        for (name, value) in members {
            body[name] = value.clone();
        }
    }
    body
}

/// The `message` member of a refusal body, or `"<unset>"` when the body carries none.
fn message_of(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// A value outside a member's declared set is refused at the member's own request path, with
/// the value-set rule the model declares — and the same request carrying a declared value is
/// served.
#[tokio::test]
async fn a_value_outside_a_declared_set_is_refused_at_the_members_request_path() {
    let router = router();
    create_parent_group(&router, REGION).await;
    let (status, code) = UNPROCESSABLE;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let answer: Answer = call(
            &router,
            REGION,
            "POST",
            "/packaging_configurations",
            Some(create_body(&format!("refused-{index}"), &row.refused)),
        )
        .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.errortype, code,
            "case {case:?}: expected x-amzn-errortype {code}, got {:?}",
            answer.errortype
        );

        let expected: BTreeMap<String, Vec<String>> = [(
            row.attribute.to_string(),
            row.clauses
                .iter()
                .map(|clause| (*clause).to_string())
                .collect(),
        )]
        .into_iter()
        .collect();
        let errors = errors_of(&answer.body);
        assert_eq!(
            errors, expected,
            "case {case:?}: expected the violation attributed to {expected:?}, got {errors:?}"
        );

        let stated: Vec<String> = row
            .clauses
            .iter()
            .map(|clause| format!("{} {clause}", row.stated))
            .collect();
        assert_eq!(
            message_of(&answer.body),
            stated.join(", "),
            "case {case:?}: expected the member-and-constraint message, got {:?}",
            message_of(&answer.body)
        );

        // Not a blanket refusal: the same request carrying a value the model declares for
        // that member is served.
        let answer = call(
            &router,
            REGION,
            "POST",
            "/packaging_configurations",
            Some(create_body(&format!("accepted-{index}"), &row.accepted)),
        )
        .await;
        assert_eq!(
            answer.status, CREATED,
            "case {case:?}: a declared value must be served with {CREATED}, got {} body {}",
            answer.status, answer.body
        );
    }
}

/// A member the model requires that the request leaves out carries no value either, so it is
/// refused at the same path with the presence clause alone — whatever depth it sits at.
#[tokio::test]
async fn a_required_member_the_request_leaves_out_is_refused_at_its_own_path() {
    let router = router();
    create_parent_group(&router, REGION).await;
    let (status, _) = UNPROCESSABLE;

    // (case, the package block, the `errors` key, the member path the message states)
    let rows: [(&str, Value, &str, &str); 3] = [
        (
            "the SPEKE 2.0 audio preset, left out of the encryption contract",
            json!({ "cmafPackage": {
                "hlsManifests": [{}],
                "encryption": { "spekeKeyProvider": speke(Some(json!({
                    "presetSpeke20Video": "SHARED",
                }))) },
            } }),
            "cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.\
             PresetSpeke20Audio",
            "cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.\
             preset_speke20_audio",
        ),
        (
            "the SPEKE key provider's URL, left out of the provider",
            json!({ "mssPackage": {
                "mssManifests": [{}],
                "encryption": { "spekeKeyProvider": json!({
                    "roleArn": format!(
                        "arn:aws:iam::{}:role/MediaPackageVodSpeke",
                        engine::emulator_account_id()
                    ),
                    "systemIds": ["81376844-f976-481e-a84e-cc25d39b0b33"],
                }) },
            } }),
            "mssPackage.Encryption.SpekeKeyProvider.Url",
            "mss_package.encryption.speke_key_provider.url",
        ),
        (
            "the encryption block's whole key provider",
            json!({ "dashPackage": {
                "dashManifests": [{}],
                "encryption": {},
            } }),
            "dashPackage.Encryption.SpekeKeyProvider",
            "dash_package.encryption.speke_key_provider",
        ),
    ];

    for (index, (case, block, attribute, stated)) in rows.into_iter().enumerate() {
        let answer = call(
            &router,
            REGION,
            "POST",
            "/packaging_configurations",
            Some(create_body(&format!("absent-{index}"), &block)),
        )
        .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} body {}",
            answer.status, answer.body
        );
        let errors = errors_of(&answer.body);
        let expected: BTreeMap<String, Vec<String>> =
            [(attribute.to_string(), vec![MISSING.to_string()])]
                .into_iter()
                .collect();
        assert_eq!(
            errors, expected,
            "case {case:?}: expected the violation attributed to {expected:?}, got {errors:?}"
        );
        assert_eq!(
            message_of(&answer.body),
            format!("{stated} {MISSING}"),
            "case {case:?}: expected the member-and-constraint message, got {:?}",
            message_of(&answer.body)
        );
    }
}
