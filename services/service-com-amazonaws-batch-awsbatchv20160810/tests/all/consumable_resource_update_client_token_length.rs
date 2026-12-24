// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateConsumableResource` request may carry on its idempotency token, end to end
//! over the wire.
//!
//! The rules under test:
//!
//! * **the token is read whatever its LENGTH.** `clientToken` targets `ClientRequestToken`,
//!   which carries `@length(min: 1, max: 64)`, but the token is the caller's own idempotency
//!   key and this service holds it to no length: an update carrying a longer one is accepted,
//!   the update it applies is keyed by that token, the response reports the total the update
//!   left the resource at and a describe reads that same total back. What the emulator STORES
//!   is still bounded by its own ceiling (`state::limits::MAX_CLIENT_TOKEN_BYTES`), far above
//!   the published maximum;
//! * **a long token keys the update exactly as a short one does**: the identical repeat under
//!   it is the SAME request — it answers the same response and applies the arithmetic once —
//!   while the same token carrying a DIFFERENT payload is refused with the fixed sentence this
//!   operation words that conflict with.
//!
//! The rows vary what the rule generalises over: the length of the token (the published
//! maximum, one past it, far past it and the longest one stored), the `operation` the update
//! names, and which member of the repeat differs.

use serde_json::json;

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{arn, error_code, error_message, Batch};

/// The one error shape a client of this service branches on.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The longest token `ClientRequestToken` declares
/// (`smithy_query(query="shape", shape="ClientRequestToken")`: `@length(min: 1, max: 64)`).
const DECLARED_MAX_TOKEN_LEN: usize = 64;

/// A token of exactly `length` characters, which is what each row varies.
fn token(length: usize) -> String {
    "t".repeat(length)
}

/// Create a consumable resource holding `total`, failing the test if the create is refused.
async fn create(batch: &Batch, name: &str, total: i64) {
    let (status, created) = batch
        .call(
            "/v1/createconsumableresource",
            json!({"consumableResourceName": name, "totalQuantity": total}),
        )
        .await;
    assert_eq!(
        status, 200,
        "creating {name:?}: expected 200, got {status} {created}"
    );
}

/// The `totalQuantity` and `availableQuantity` a describe of `name` reports.
async fn read_back(batch: &Batch, case: &str, name: &str) -> (i64, i64) {
    let (status, described) = batch
        .call(
            "/v1/describeconsumableresource",
            json!({"consumableResource": name}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from DescribeConsumableResource, got {status} {described}"
    );
    let total = described["totalQuantity"].as_i64().unwrap_or_else(|| {
        panic!("case {case}: expected a totalQuantity in {described}");
    });
    let available = described["availableQuantity"].as_i64().unwrap_or_else(|| {
        panic!("case {case}: expected an availableQuantity in {described}");
    });
    (total, available)
}

/// RULE: a `clientToken` of any length is accepted, the update it keys is applied to the
/// stored total, the response reports that total, and a describe reads it back.
#[tokio::test]
async fn a_client_token_of_any_length_keys_the_update_it_applies() {
    let batch = Batch::new();

    // (case, the token's length, the update's members, the total one application leaves)
    for (case, length, members, expected_total) in [
        (
            "the published maximum",
            DECLARED_MAX_TOKEN_LEN,
            json!({"operation": "ADD", "quantity": 5}),
            9_i64,
        ),
        (
            "one past the published maximum",
            DECLARED_MAX_TOKEN_LEN + 1,
            json!({"operation": "ADD", "quantity": 5}),
            9,
        ),
        (
            "far past the published maximum",
            DECLARED_MAX_TOKEN_LEN * 8,
            json!({"operation": "REMOVE", "quantity": 2}),
            2,
        ),
        (
            "a long token with SET",
            DECLARED_MAX_TOKEN_LEN * 2,
            json!({"operation": "SET", "quantity": 7}),
            7,
        ),
        (
            "a long token naming no operation",
            DECLARED_MAX_TOKEN_LEN + 17,
            json!({"quantity": 42}),
            42,
        ),
        (
            "the longest token this emulator stores",
            state::limits::MAX_CLIENT_TOKEN_BYTES,
            json!({"operation": "ADD", "quantity": 1}),
            5,
        ),
    ] {
        let name = format!("crlen-{length}-{}", expected_total);
        let expected_arn = arn(&format!("consumable-resource/{name}"));
        // Every row starts from the same baseline, so the total each one must leave is the
        // one application of its own arithmetic and nothing else.
        create(&batch, &name, 4).await;

        let sent = token(length);
        let mut body = json!({"consumableResource": &name, "clientToken": &sent});
        for (member, value) in members.as_object().expect("the row's members") {
            body[member] = value.clone();
        }

        let (status, updated) = batch.call("/v1/updateconsumableresource", body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from UpdateConsumableResource, got {status} {updated}"
        );
        assert_eq!(
            updated["consumableResourceName"],
            json!(&name),
            "case {case}: expected the stored name {name:?}, got {updated}"
        );
        assert_eq!(
            updated["consumableResourceArn"],
            json!(&expected_arn),
            "case {case}: expected the stored ARN {expected_arn:?}, got {updated}"
        );
        assert_eq!(
            updated["totalQuantity"],
            json!(expected_total),
            "case {case}: expected the total this update left, {expected_total}, got {updated}"
        );

        // Persisted, not merely answered: the reader sees the same total, and the derived
        // availableQuantity follows it (nothing holds the resource).
        let (total, available) = read_back(&batch, case, &name).await;
        assert_eq!(
            total, expected_total,
            "case {case}: expected the reader to report totalQuantity {expected_total}, got \
             {total}"
        );
        assert_eq!(
            available, expected_total,
            "case {case}: expected availableQuantity = totalQuantity - inUseQuantity = \
             {expected_total}, got {available}"
        );

        // The identical repeat under that token is the SAME request: the same response, and
        // the arithmetic applied once.
        let (status, repeat) = batch.call("/v1/updateconsumableresource", body).await;
        assert_eq!(
            status, 200,
            "case {case}: the identical repeat succeeds, got {status} {repeat}"
        );
        assert_eq!(
            repeat, updated,
            "case {case}: the same request must answer the same response, got {repeat}"
        );
        let (total, _available) = read_back(&batch, case, &name).await;
        assert_eq!(
            total, expected_total,
            "case {case}: the repeat applies nothing further, so the total stays \
             {expected_total}, got {total}"
        );
    }
}

/// RULE (what the emulator stores is bounded): a token past this service's own ceiling is
/// refused with the modelled `ClientException`, naming its size and the maximum, and applies
/// nothing — the model's published maximum is not what bounds this operation, but something
/// is.
#[tokio::test]
async fn a_token_past_the_stored_ceiling_is_refused_and_applies_nothing() {
    let batch = Batch::new();
    let ceiling = state::limits::MAX_CLIENT_TOKEN_BYTES;
    create(&batch, "crlen-ceiling", 4).await;

    for (case, length) in [
        ("one past the ceiling", ceiling + 1),
        ("far past the ceiling", ceiling * 8),
    ] {
        let sent = token(length);
        let (status, refused) = batch
            .call(
                "/v1/updateconsumableresource",
                json!({
                    "consumableResource": "crlen-ceiling",
                    "clientToken": &sent,
                    "operation": "ADD",
                    "quantity": 5,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message,
            format!("clientToken is {length} bytes: at most {ceiling} are stored"),
            "case {case}: expected the size and the ceiling named, got {message:?}"
        );
        let (total, _available) = read_back(&batch, case, "crlen-ceiling").await;
        assert_eq!(
            total, 4,
            "case {case}: a refused update leaves the stored totalQuantity at 4, got {total}"
        );
    }
}

/// RULE: a LONG token carrying a different payload is the same conflict a short one is — the
/// fixed sentence this operation words it with, which names no value of the call, and nothing
/// applied.
#[tokio::test]
async fn a_long_token_reused_for_another_payload_is_refused() {
    let batch = Batch::new();

    // The rows vary the length of the reused token and which member of the repeat differs.
    for (case, length, change) in [
        (
            "a different quantity, under a token within the bound",
            DECLARED_MAX_TOKEN_LEN,
            json!({"quantity": 11}),
        ),
        (
            "a different quantity, under a longer token",
            DECLARED_MAX_TOKEN_LEN + 1,
            json!({"quantity": 11}),
        ),
        (
            "a different operation, under a longer token",
            DECLARED_MAX_TOKEN_LEN * 4,
            json!({"operation": "REMOVE"}),
        ),
    ] {
        let name = format!("crlen-conflict-{length}");
        create(&batch, &name, 4).await;
        let sent = token(length);
        let first = json!({
            "consumableResource": &name,
            "clientToken": &sent,
            "operation": "ADD",
            "quantity": 5,
        });
        let (status, applied) = batch
            .call("/v1/updateconsumableresource", first.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case}: the first update under the token succeeds, got {status} {applied}"
        );

        let mut other = first;
        for (member, value) in change.as_object().expect("the row's change") {
            other[member] = value.clone();
        }
        let (status, refused) = batch.call("/v1/updateconsumableresource", other).await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message,
            state::CONSUMABLE_RESOURCE_TOKEN_CONFLICT,
            "case {case}: expected the sentence this operation words that conflict with, got \
             {message:?}"
        );
        assert!(
            !message.contains(&sent),
            "case {case}: the sentence states no value of the call, got {message:?}"
        );
        let (total, _available) = read_back(&batch, case, &name).await;
        assert_eq!(
            total, 9,
            "case {case}: the refused repeat applies nothing, so the total stays where the \
             token's own update left it, got {total}"
        );
    }
}
