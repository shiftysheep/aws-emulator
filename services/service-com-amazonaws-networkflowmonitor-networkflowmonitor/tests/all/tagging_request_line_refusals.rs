// SPDX-License-Identifier: CC0-1.0

//! What this service answers from the REQUEST LINE, before the operation a route names is
//! asked for anything.
//!
//! RULE 1 (the request target's ceiling): **a request whose target — its path plus any query
//! string — is longer than the front door's ceiling is answered HTTP 414 `Request URI too
//! long`, under the HTTP layer's own error class and not a shape this service's model
//! declares**, whatever route it addresses. It is decided before the request is deserialized,
//! so a member whose value travels in the path reaches that ceiling before its own `@length`
//! does: an over-long `resourceArn` is answered 414 rather than as a member-length violation,
//! and the ARN the ceiling refuses need not be past `Arn`'s own maximum to be refused. The
//! rule is about the target and not about one operation, so the table spans all three methods
//! of the ARN-addressed tagging surface, a route of another plane entirely, a target pushed
//! over the ceiling by its QUERY string alone, and — as the contrast row every length rule
//! needs — a target exactly AT the ceiling, which is served by the operation it names.
//!
//! RULE 2 (what the tagging surface reads off the value): **a tagging `resourceArn` the layer
//! will not look anything up for is refused HTTP 400 under that surface's own bad-request
//! class, with the sentence the condition earns — `Invalid input resource arn: expected vendor
//! networkflowmonitor` for an ARN whose VENDOR field names another service, and `Invalid input
//! resource arn: bad syntax` for a value it cannot read as an ARN at all** — decided before
//! the member's own modelled constraints and before the store is asked to resolve anything. So
//! a client learns it passed the wrong ARN (400, its own bug, never retryable) rather than
//! that the resource is gone (404, which tells a reconciling client to retry or recreate), and
//! neither refusal names anything of the value it was handed. The rule generalises over the
//! operation and over the FORM of the value, so the tables span all three tagging operations,
//! ARNs of other vendors differing in their vendor token, their partition and which fields
//! they leave empty, lengths of 19 (one inside `Arn`'s own minimum), 20, 40 and 512, and
//! values that are not ARNs at all. It is the SURFACE's rule, so a method the model binds to
//! no operation of that URI is not refused here either.
//!
//! RULE 3 (what is NOT refused here): an ARN of THIS vendor passes the front door whatever it
//! resolves to — served when the store holds it, and the tagging surface's own fixed 404
//! sentence, under that surface's not-found class, when it does not — so neither rule above
//! can swallow a resource that is merely absent.
//!
//! None of the three classes is a shape this model declares: each names the layer that decided
//! the refusal, which is what an SDK resolving the error shape from `x-amzn-errortype` reads,
//! so a caller's `catch ResourceNotFoundException` fires on a resource read and not on a tag
//! call.
//!
//! The harness (`Emulator`, `Answer`) is `tests/all/harness.rs`'s, and the tagging paths are
//! `tests/all/resource_tags.rs`'s, so no suite builds a second encoder for them.

use serde_json::json;

use crate::harness::{Emulator, ACCOUNT_ID, REGION, SIGNING_NAME};
use crate::resource_tags::{create, tags_path, Kind};

/// The longest request target this service's front door serves, in bytes
/// (`service::front_door::MAX_REQUEST_URI_BYTES`).
const MAX_REQUEST_URI_BYTES: usize = 2048;

/// The status a longer one is answered with, the whole sentence that answer carries, and the
/// error class it names (`service::front_door::URI_TOO_LONG_SHAPE`).
const URI_TOO_LONG: u16 = 414;
const URI_TOO_LONG_MESSAGE: &str = "Request URI too long";
const URI_TOO_LONG_SHAPE: &str = "RequestURITooLongException";

/// The two sentences the tagging surface refuses a `resourceArn` it will not look anything up
/// for with: the vendor it expected (this service's own ARN namespace) for an ARN of another
/// vendor, and its fixed syntax sentence for a value it could not read as an ARN at all. Both
/// carry that surface's own bad-request class, not a shape this model declares.
const WRONG_VENDOR_MESSAGE: &str = "Invalid input resource arn: expected vendor networkflowmonitor";
const BAD_SYNTAX_MESSAGE: &str = "Invalid input resource arn: bad syntax";
const BAD_REQUEST_SHAPE: &str = "BadRequestException";

/// The whole sentence it refuses an ARN of this vendor that resolves to nothing with, and
/// that surface's not-found identity.
const ABSENT_MESSAGE: &str = "Resource was not found";
const ABSENT_SHAPE: &str = "NotFoundException";

/// `Arn`'s own `@length` bounds, from the model
/// (`smithy_query(query="operation",operation="ListTagsForResource")`: `resourceArn` targets
/// `Arn`, len 20..2048) — the bounds the two rules above are pinned RELATIVE to.
const ARN_MIN_LEN: usize = 20;
const ARN_MAX_LEN: usize = 2048;

/// An ARN of this service whose percent-encoded tagging target is exactly `bytes` long.
///
/// The padding goes in the resource segment, which is caller-chosen free text and carries no
/// percent escape, so one padding character is one target byte.
fn arn_for_target_length(bytes: usize) -> String {
    let prefix = format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:monitor/");
    let fixed = tags_path(&prefix).len();
    let padding = bytes
        .checked_sub(fixed)
        .unwrap_or_else(|| panic!("a target of {bytes} bytes is shorter than the fixed {fixed}"));
    let arn = format!("{prefix}{}", "q".repeat(padding));
    assert_eq!(
        tags_path(&arn).len(),
        bytes,
        "the padded ARN must address a target of exactly {bytes} bytes"
    );
    arn
}

/// An ARN of this service exactly `length` characters long, padded the same way: for a row
/// that has to sit on a particular side of `Arn`'s own `@length` bound.
fn arn_of_this_vendor(length: usize) -> String {
    let prefix = format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:monitor/");
    let padding = length.checked_sub(prefix.len()).unwrap_or_else(|| {
        panic!("an ARN of {length} characters is shorter than its own {prefix:?}")
    });
    format!("{prefix}{}", "q".repeat(padding))
}

/// An ARN `length` characters long whose vendor segment is `vendor`, padded in its resource
/// segment the same way.
fn arn_of_vendor(partition: &str, vendor: &str, length: usize) -> String {
    let prefix = format!("arn:{partition}:{vendor}:::m/");
    let padding = length.checked_sub(prefix.len()).unwrap_or_else(|| {
        panic!("an ARN of {length} characters is shorter than its own {prefix:?}")
    });
    let arn = format!("{prefix}{}", "q".repeat(padding));
    assert_eq!(
        arn.chars().count(),
        length,
        "the padded ARN must be exactly {length} characters"
    );
    arn
}

/// Assert `answer` is the front door's over-long-target refusal: the status, the fixed
/// sentence, and the HTTP layer's own class in both places a JSON failure names one.
fn assert_uri_too_long(case: &str, answer: &crate::harness::Answer) {
    assert_eq!(
        answer.status, URI_TOO_LONG,
        "case {case:?}: expected HTTP {URI_TOO_LONG}, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.text("message"),
        URI_TOO_LONG_MESSAGE,
        "case {case:?}: expected {URI_TOO_LONG_MESSAGE:?}, got {:?}",
        answer.text("message")
    );
    assert_eq!(
        answer.error_type, URI_TOO_LONG_SHAPE,
        "case {case:?}: expected the header to name {URI_TOO_LONG_SHAPE:?}, got {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.text("__type"),
        URI_TOO_LONG_SHAPE,
        "case {case:?}: expected the body to name {URI_TOO_LONG_SHAPE:?}, got {}",
        answer.body
    );
}

/// Assert `answer` is one of the tagging surface's bad-request refusals, carrying `sentence`.
fn assert_bad_request(case: &str, answer: &crate::harness::Answer, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        BAD_REQUEST_SHAPE,
        "case {case:?}: expected {BAD_REQUEST_SHAPE}, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        sentence,
        "case {case:?}: expected {sentence:?}, got {:?}",
        answer.sentence()
    );
}

/// Assert `answer` is that surface's wrong-vendor refusal.
fn assert_wrong_vendor(case: &str, answer: &crate::harness::Answer) {
    assert_bad_request(case, answer, WRONG_VENDOR_MESSAGE);
}

/// Assert `answer` is that surface's refusal of a value it could not read as an ARN.
fn assert_bad_syntax(case: &str, answer: &crate::harness::Answer) {
    assert_bad_request(case, answer, BAD_SYNTAX_MESSAGE);
}

/// Assert `answer` is the tagging surface's refusal of an ARN it holds no resource under.
fn assert_absent(case: &str, answer: &crate::harness::Answer) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        ABSENT_SHAPE,
        "case {case:?}: expected {ABSENT_SHAPE}, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        ABSENT_MESSAGE,
        "case {case:?}: expected {ABSENT_MESSAGE:?}, got {:?}",
        answer.sentence()
    );
}

/// Every call the ARN-addressed tagging surface serves for one ARN, named by its operation.
async fn tagging_calls(emulator: &Emulator, arn: &str) -> Vec<(&'static str, crate::harness::Answer)>
{
    vec![
        ("ListTagsForResource", emulator.list_tags(arn).await),
        (
            "TagResource",
            emulator.tag_resource(arn, &json!({ "env": "prod" })).await,
        ),
        ("UntagResource", emulator.untag_resource(arn, &["env"]).await),
    ]
}

#[tokio::test]
async fn a_request_target_past_the_ceiling_is_refused_by_the_front_door() {
    let emulator = Emulator::new();
    // A real, tagged resource exists, so nothing below is answered by an empty store.
    let held = create(&emulator, Kind::Monitor, 41, Some(&json!({ "env": "prod" }))).await;

    // An ARN inside `Arn`'s own maximum whose TARGET is one byte past the ceiling: the
    // ceiling is reached before the member's own length is looked at.
    let just_past = arn_for_target_length(MAX_REQUEST_URI_BYTES + 1);
    assert!(
        just_past.chars().count() <= ARN_MAX_LEN,
        "the row must stay inside Arn's own maximum, got {} characters",
        just_past.chars().count()
    );
    // And one just past that maximum, which without the ceiling would be a member-length
    // violation.
    let past_the_member_maximum = arn_of_this_vendor(ARN_MAX_LEN + 1);

    // (case, the answer)
    let mut rows: Vec<(String, crate::harness::Answer)> = Vec::new();
    for (operation, answer) in tagging_calls(&emulator, &just_past).await {
        rows.push((format!("{operation} one byte past the ceiling"), answer));
    }
    for (operation, answer) in tagging_calls(&emulator, &past_the_member_maximum).await {
        rows.push((
            format!("{operation} on an ARN past Arn's own maximum"),
            answer,
        ));
    }
    rows.push((
        "a far longer target still".to_string(),
        emulator
            .list_tags(&arn_for_target_length(4 * MAX_REQUEST_URI_BYTES))
            .await,
    ));
    rows.push((
        // Another plane entirely: the ceiling is the front door's, not the tagging
        // surface's. `monitorName` is bounded 1..255 by the model, so this target would
        // otherwise be a member-length violation.
        "GetMonitor on a name far longer than the ceiling".to_string(),
        emulator.get_monitor(&"m".repeat(3 * MAX_REQUEST_URI_BYTES)).await,
    ));
    rows.push((
        // The QUERY string counts toward the target: the path alone is well inside the
        // ceiling here.
        "UntagResource pushed over by its tagKeys alone".to_string(),
        emulator
            .call(
                "DELETE",
                &format!(
                    "{}?tagKeys={}",
                    tags_path(held.arn()),
                    "k".repeat(MAX_REQUEST_URI_BYTES)
                ),
                None,
            )
            .await,
    ));

    for (case, answer) in &rows {
        assert_uri_too_long(case, answer);
    }

    // The contrast: a target of exactly the ceiling is SERVED by the operation it names —
    // here the tagging surface's own 404, because that ARN resolves to nothing.
    let at_the_ceiling = arn_for_target_length(MAX_REQUEST_URI_BYTES);
    // `UntagResource` carries a query string, so its ARN is shorter by exactly what
    // `?tagKeys=env` adds: its target is the same number of bytes.
    let untag_query = "?tagKeys=env";
    let at_the_ceiling_with_query =
        arn_for_target_length(MAX_REQUEST_URI_BYTES - untag_query.len());
    for (operation, answer) in [
        (
            "ListTagsForResource",
            emulator.list_tags(&at_the_ceiling).await,
        ),
        (
            "TagResource",
            emulator
                .tag_resource(&at_the_ceiling, &json!({ "env": "prod" }))
                .await,
        ),
        (
            "UntagResource",
            emulator
                .untag_resource(&at_the_ceiling_with_query, &["env"])
                .await,
        ),
    ] {
        assert_absent(&format!("{operation} at the ceiling"), &answer);
    }

    // And none of the refusals touched the resource the store does hold.
    let listing = emulator.list_tags(held.arn()).await;
    assert_eq!(
        listing.member("tags"),
        &json!({ "env": "prod" }),
        "a refused request line must not touch a resource, got {}",
        listing.body
    );
}

#[tokio::test]
async fn a_tagging_arn_the_layer_will_not_resolve_is_refused_before_anything_resolves() {
    let emulator = Emulator::new();
    let held = create(&emulator, Kind::Scope, 42, Some(&json!({ "env": "prod" }))).await;

    // (case, an ARN naming another vendor)
    let wrong_vendor = [
        (
            "a short vendor token, one character inside Arn's minimum",
            arn_of_vendor("aws", "nfm", ARN_MIN_LEN - 1),
        ),
        (
            "the same vendor token at exactly Arn's minimum",
            arn_of_vendor("aws", "nfm", ARN_MIN_LEN),
        ),
        (
            "another service of this partition, fully qualified",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT_ID}:vpc/vpc-123"),
        ),
        (
            "a service whose name merely starts the same way",
            format!("arn:aws:networkflow:{REGION}:{ACCOUNT_ID}:monitor/m"),
        ),
        (
            "this service's name in another case",
            format!("arn:aws:NetworkFlowMonitor:{REGION}:{ACCOUNT_ID}:monitor/m"),
        ),
        (
            "another partition's ARN of another vendor",
            arn_of_vendor("aws-cn", "ec2", 40),
        ),
        (
            "a long ARN of another vendor, well inside the ceiling",
            arn_of_vendor("aws", "ec2", 512),
        ),
    ];

    for (case, arn) in &wrong_vendor {
        for (operation, answer) in tagging_calls(&emulator, arn).await {
            assert_wrong_vendor(&format!("{case}/{operation}"), &answer);
        }
    }

    // The other leg of the same reading: a value the layer cannot read as an ARN at all
    // earns its SYNTAX sentence rather than the vendor one, because there is no vendor field
    // to compare. (case, the value a caller sent)
    let bad_syntax = [
        ("a value that is no ARN at all", "not-an-arn-at-all".to_string()),
        (
            "a value stopping before the fields an ARN carries",
            "arn:aws:networkflowmonitor".to_string(),
        ),
        (
            "an ARN whose vendor field is empty",
            "arn:aws:::::resource/whatever".to_string(),
        ),
        (
            "an ARN naming no resource",
            format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:"),
        ),
    ];

    for (case, value) in &bad_syntax {
        for (operation, answer) in tagging_calls(&emulator, value).await {
            assert_bad_syntax(&format!("{case}/{operation}"), &answer);
        }
    }

    // RULE 3: an ARN of THIS vendor is never refused for its vendor, whatever it resolves
    // to — the one the store holds is served, the ones it does not carry the surface's own
    // fixed absence sentence.
    let served = emulator.list_tags(held.arn()).await;
    assert_eq!(
        served.status, 200,
        "an ARN of this vendor that resolves must be served, got {} with body {}",
        served.status, served.body
    );
    for (case, arn) in [
        (
            "a monitor nothing was minted for",
            format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:monitor/never-created"),
        ),
        (
            "this vendor in another partition",
            format!("arn:aws-cn:{SIGNING_NAME}:cn-north-1:{ACCOUNT_ID}:monitor/never-created"),
        ),
        (
            "this vendor with every optional segment empty",
            format!("arn:aws:{SIGNING_NAME}:::monitor/never-created"),
        ),
    ] {
        for (operation, answer) in tagging_calls(&emulator, &arn).await {
            assert_absent(&format!("{case}/{operation}"), &answer);
        }
    }

    // The refusals left the resource the store holds exactly as it was.
    let listing = emulator.list_tags(held.arn()).await;
    assert_eq!(
        listing.member("tags"),
        &json!({ "env": "prod" }),
        "a refused ARN must not touch another resource, got {}",
        listing.body
    );
}

#[tokio::test]
async fn the_request_line_checks_run_in_the_order_the_rules_state() {
    let emulator = Emulator::new();

    // The ceiling is read before the vendor segment: an over-long target naming another
    // vendor is the HTTP-layer refusal, not the vendor one.
    let over_long_wrong_vendor = {
        let prefix = "arn:aws:ec2:::m/";
        format!("{prefix}{}", "q".repeat(2 * MAX_REQUEST_URI_BYTES))
    };
    assert_uri_too_long(
        "an over-long target of another vendor",
        &emulator.list_tags(&over_long_wrong_vendor).await,
    );

    // The vendor segment is read before the member's own `@length`: an ARN shorter than
    // `Arn`'s minimum is the vendor refusal, not a min-length violation.
    let short_wrong_vendor = arn_of_vendor("aws", "nfm", ARN_MIN_LEN - 1);
    assert_wrong_vendor(
        "a wrong-vendor ARN shorter than Arn's minimum",
        &emulator.list_tags(&short_wrong_vendor).await,
    );

    // ... and before the store: one AT the minimum is the vendor refusal, not a 404.
    assert_wrong_vendor(
        "a wrong-vendor ARN at Arn's minimum",
        &emulator
            .list_tags(&arn_of_vendor("aws", "nfm", ARN_MIN_LEN))
            .await,
    );

    // What the layer reads from the value alone is its ARN syntax and its vendor, in that
    // order: a value it cannot read as an ARN carries no vendor field to compare, so it is
    // the syntax sentence rather than the vendor one — and either way it is this layer's
    // refusal rather than the member's own modelled constraint.
    for (case, value) in [
        ("a value that is not an ARN", "not-an-arn-at-all"),
        ("a value with no vendor field to read", "arn:aws"),
    ] {
        assert_bad_syntax(case, &emulator.list_tags(value).await);
    }

    // And the vendor check is the TAGGING SURFACE's: a method the model binds to no
    // operation of `/tags/{resourceArn}` is not that surface, so it keeps the framework's
    // own answer for a request naming no modelled operation rather than this refusal.
    let unbound = emulator
        .call(
            "PUT",
            &tags_path(&arn_of_vendor("aws", "ec2", 40)),
            Some(json!({ "tags": {} })),
        )
        .await;
    assert_ne!(
        unbound.sentence(),
        WRONG_VENDOR_MESSAGE,
        "a method the model binds to no tagging operation must not be vendor-refused, got {} \
         with body {}",
        unbound.status,
        unbound.body
    );
    // The CEILING is the whole door's, though: it is read before any route is looked at, so
    // the same unbound method past it is still the 414.
    assert_uri_too_long(
        "an over-long target on a method no tagging operation binds",
        &emulator
            .call(
                "PUT",
                &tags_path(&arn_of_this_vendor(4 * MAX_REQUEST_URI_BYTES)),
                None,
            )
            .await,
    );
}
