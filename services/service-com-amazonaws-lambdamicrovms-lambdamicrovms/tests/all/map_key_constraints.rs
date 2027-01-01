// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints a MAP member's KEY shape declares, over the wire.
//!
//! RULE: a key of a map an input carries has to satisfy every constraint that map's KEY shape
//! declares, and the service applies those constraints BEFORE it resolves anything the request
//! names and before anything is persisted — so a map carrying a key the model does not admit
//! is answered 400 whether or not the resource the call addresses exists, with ONE counted
//! clause stated at the MAP member, nesting every requirement the key shape declares and
//! quoting the map the request carried (and quoting nothing where that map's values are
//! `@sensitive`).
//!
//! The framework's own validating walk never reaches those constraints — it treats a map key
//! as the path segment an entry's value is reported under — so this is the class a handler
//! applies itself.
//!
//! Each test states the rule and exercises it over a SET of inputs; the values any one row
//! carries are examples, not the specification. The wire harness (`emulator`, `call`,
//! `image_body`, …) is the one `microvm_lifecycle` owns, and the string maps are built with
//! the one `resource_tagging` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{poll_until_updatable, update_image};
use crate::microvm_image_and_instance_paths::get_image;
use crate::microvm_lifecycle::{
    as_uri_value, call_for_error_type, emulator, expected_image_arn, image_body, ACCOUNT, REGION,
};
use crate::resource_tagging::{image_with_tags, stored_tags, tag_map};

/// The requirement set `Tags`'s key shape declares, as a map-key clause nests it: `TagKey` is
/// `@length(1..128)` with pattern `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`
/// (`smithy_query(query="shape", shape="Tags,TagKey")`), the expression stated without the
/// whole-value anchors this service publishes it without.
const TAG_KEY_SET: &str = "Map keys must satisfy constraint: [Member must have length less than \
                           or equal to 128, Member must have length greater than or equal to 1, \
                           Member must satisfy regular expression pattern: \
                           ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)]";

/// The same set for `EnvironmentVariableMap`'s key shape: `EnvironmentVariableKey` is
/// `@length(1..256)` with pattern `^[^\s]+$` (`smithy_query(query="shape",
/// shape="EnvironmentVariableMap")`).
const ENVIRONMENT_VARIABLE_KEY_SET: &str =
    "Map keys must satisfy constraint: [Member must have length less than or equal to 256, \
     Member must have length greater than or equal to 1, Member must satisfy regular expression \
     pattern: [^\\s]+]";

/// The `@sensitive` value every environment-variable row carries, so each can assert the
/// refusal echoes none of it (`EnvironmentVariableValue` is `@sensitive`).
const SENSITIVE_VALUE: &str = "a-secret-value";

/// The whole message a map at `member` is refused with: the counted envelope over the clause
/// quoting `map`, or — for `None` — over the clause that states no value at all.
fn refusal_message(member: &str, map: Option<&str>, requirements: &str) -> String {
    let value = match map {
        Some(map) => format!("Value '{map}' at"),
        None => "Value at".to_string(),
    };
    format!(
        "1 validation error detected: {value} '{member}' failed to satisfy constraint: \
         {requirements}"
    )
}

/// `POST /2017-03-31/tags/{Resource}`, with the answer's `x-amzn-errortype` beside its status
/// and body.
async fn tagging(router: &MultiServiceRouter, resource: &str, tags: Value) -> (u16, String, Value) {
    call_for_error_type(
        router,
        REGION,
        "POST",
        &format!("/2017-03-31/tags/{}", as_uri_value(resource)),
        Some(json!({ "Tags": tags })),
    )
    .await
}

/// `POST /2025-09-09/microvm-images`, with the answer's `x-amzn-errortype` as well.
async fn create_image(
    router: &MultiServiceRouter,
    name: &str,
    extra: Value,
) -> (u16, String, Value) {
    call_for_error_type(
        router,
        REGION,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await
}

/// A MicroVM image ARN of this account the `TaggableResource` pattern admits and which nothing
/// holds, so a tagging call addressed at it would reach the lookup and be answered not-found.
fn absent_image_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:absent-from-this-account")
}

/// RULE: `TagResource` applies the constraints `Tags`'s KEY shape declares before it resolves
/// the `Resource` ARN, so a request carrying an inadmissible key is refused 400 with the
/// map-key clause whether the resource exists or not, and nothing is written.
///
/// The rows differ along what the rule generalises over: which constraint the key breaks (the
/// character class, each `@length` bound) and how many keys of one map offend.
#[tokio::test]
async fn a_tag_key_outside_the_model_is_refused_before_the_resource_is_resolved() {
    let router = emulator();
    let held = image_with_tags(&router, "tag-key-constraints", tag_map(&[("env", "prod")])).await;
    let absent = absent_image_arn();
    let over_length = "k".repeat(129);

    // (case, the tags the request carries, the map the clause quotes)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a key outside the character class",
            tag_map(&[("team#core", "v1")]),
            "{team#core=v1}".to_string(),
        ),
        (
            "a key one past the maximum",
            tag_map(&[(over_length.as_str(), "v1")]),
            format!("{{{over_length}=v1}}"),
        ),
        (
            "a key under the minimum",
            tag_map(&[("", "v1")]),
            "{=v1}".to_string(),
        ),
        (
            "one offending key beside an admitted one, quoted in key order",
            tag_map(&[("ok", "v0"), ("a#", "v1")]),
            "{a#=v1, ok=v0}".to_string(),
        ),
        (
            "two offending keys of one map, still one clause",
            tag_map(&[("a#", "v1"), ("b#", "v2")]),
            "{a#=v1, b#=v2}".to_string(),
        ),
    ];

    let expected_stored = tag_map(&[("env", "prod")]);
    for (row, tags, quoted) in rows {
        for (addressed, resource) in [
            ("a resource this account holds", &held),
            ("a resource it does not hold", &absent),
        ] {
            let case = format!("{row} against {addressed}");
            let (status, error_type, body) = tagging(&router, resource, tags.clone()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: an inadmissible key is refused before the lookup, got {status} \
                 {body}"
            );
            assert_eq!(
                error_type, "InvalidParameterValueException",
                "case {case:?}: the tagging path space names its own refused-parameter shape, \
                 got {error_type:?} ({body})"
            );
            let expected = refusal_message("tags", Some(&quoted), TAG_KEY_SET);
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                body["message"]
            );
        }

        // Nothing was written: the resource still carries exactly the tags it was created
        // with.
        let stored = stored_tags(&router, &held).await;
        assert_eq!(
            stored, expected_stored,
            "case {row:?}: a refused tag map must write nothing, got {stored}"
        );
    }

    // The other end of the rule: keys the shape ADMITS — one at its published maximum, one
    // spanning the character class — are accepted and stored.
    let at_the_maximum = "k".repeat(128);
    let admitted = tag_map(&[
        (at_the_maximum.as_str(), "v"),
        ("Ünïcode Key_.:/=+-@", "välue 42"),
    ]);
    let (status, _error_type, body) = tagging(&router, &held, admitted).await;
    assert_eq!(
        status, 204,
        "a key inside every constraint its shape declares is accepted, got {status} {body}"
    );
    let stored = stored_tags(&router, &held).await;
    assert_eq!(
        stored["Ünïcode Key_.:/=+-@"].as_str(),
        Some("välue 42"),
        "the accepted pair must be stored, got {stored}"
    );
    assert_eq!(
        stored[at_the_maximum.as_str()].as_str(),
        Some("v"),
        "the key at the published maximum must be stored, got {stored}"
    );
}

/// RULE, the same one on the image-building path: `CreateMicrovmImage` applies the key
/// constraints of every MAP its input declares before anything is resolved or persisted,
/// refusing with the `ValidationException` its own path space names and minting nothing — and
/// the clause about a map whose VALUES the model marks `@sensitive` states no value at all.
///
/// The rows differ along what the rule generalises over: which map member carries the
/// offending key, and which constraint it breaks.
#[tokio::test]
async fn a_creates_map_keys_are_refused_at_their_own_map_member() {
    let router = emulator();
    let over_length_name = "E".repeat(257);

    // (case, the members added to the image body, the member the clause names, the map it
    //  quotes, the requirements it nests)
    let rows: Vec<(&str, Value, &str, Option<String>, &str)> = vec![
        (
            "a tag key outside the character class",
            json!({ "tags": tag_map(&[("team#core", "v1")]) }),
            "tags",
            Some("{team#core=v1}".to_string()),
            TAG_KEY_SET,
        ),
        (
            "a tag key under the minimum",
            json!({ "tags": tag_map(&[("", "v1")]) }),
            "tags",
            Some("{=v1}".to_string()),
            TAG_KEY_SET,
        ),
        (
            "an environment variable name carrying whitespace",
            json!({ "environmentVariables": tag_map(&[("TWO WORDS", SENSITIVE_VALUE)]) }),
            "environmentVariables",
            None,
            ENVIRONMENT_VARIABLE_KEY_SET,
        ),
        (
            "an environment variable name one past its own maximum",
            json!({
                "environmentVariables":
                    tag_map(&[(over_length_name.as_str(), SENSITIVE_VALUE)])
            }),
            "environmentVariables",
            None,
            ENVIRONMENT_VARIABLE_KEY_SET,
        ),
    ];

    for (index, (case, extra, member, quoted, requirements)) in rows.into_iter().enumerate() {
        let name = format!("map-key-refused-{index}");
        let expected = refusal_message(member, quoted.as_deref(), requirements);

        let (status, error_type, body) = create_image(&router, &name, extra).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create is refused, got {status} {body}"
        );
        assert_eq!(
            error_type.split(':').next(),
            Some("ValidationException"),
            "case {case:?}: this service's own path space names the generic validation shape, \
             got {error_type:?} ({body})"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            body["message"]
        );
        assert!(
            !body.to_string().contains(SENSITIVE_VALUE),
            "case {case:?}: a `@sensitive` value is never echoed, got {body}"
        );

        // Nothing was created: the ARN this create would have minted names no image.
        let (status, read) = get_image(&router, &expected_image_arn(&name)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must mint nothing, got {status} {read}"
        );
    }

    // The other end of the rule: the same members carrying keys every constraint admits are
    // accepted, each at the published maximum of its own key shape.
    let admitted = json!({
        "tags": tag_map(&[("k".repeat(128).as_str(), "v")]),
        "environmentVariables": tag_map(&[("E".repeat(256).as_str(), SENSITIVE_VALUE)]),
    });
    let (status, _error_type, body) = create_image(&router, "map-keys-admitted", admitted).await;
    assert_eq!(
        status, 201,
        "keys inside every constraint their shapes declare are accepted, got {status} {body}"
    );
}

/// RULE, on the UPDATE path: `UpdateMicrovmImage` applies the key constraints of the one map
/// its input declares (`environmentVariables`) on the same rule, so an inadmissible name is
/// refused 400 with that member's clause and the image keeps the configuration it had.
#[tokio::test]
async fn an_updates_environment_variable_names_are_refused_on_the_same_rule() {
    let router = emulator();
    let name = "map-key-update";
    let (status, _error_type, created) = create_image(&router, name, json!({})).await;
    assert_eq!(status, 201, "the image under test is created, got {created}");
    poll_until_updatable(&router, name, "the update path's map keys").await;

    let expected = refusal_message("environmentVariables", None, ENVIRONMENT_VARIABLE_KEY_SET);
    let (status, refused) = update_image(
        &router,
        name,
        name,
        json!({ "environmentVariables": tag_map(&[("TWO WORDS", SENSITIVE_VALUE)]) }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an inadmissible environment variable name is refused, got {status} {refused}"
    );
    assert_eq!(
        refused["message"].as_str(),
        Some(expected.as_str()),
        "expected {expected:?}, got {:?}",
        refused["message"]
    );
    assert!(
        !refused.to_string().contains(SENSITIVE_VALUE),
        "a `@sensitive` value is never echoed, got {refused}"
    );

    // Nothing was written: the image still reports the configuration the create accepted.
    let (status, read) = get_image(&router, name).await;
    assert_eq!(status, 200, "the image is still readable, got {status} {read}");
    assert_eq!(
        read["environmentVariables"],
        Value::Null,
        "a refused update must change nothing, got {read}"
    );

    // And a name the shape admits is accepted on the same path.
    let (status, updated) = update_image(
        &router,
        name,
        name,
        json!({ "environmentVariables": tag_map(&[("STAGE", "prod")]) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an admitted environment variable name is accepted, got {status} {updated}"
    );
}
