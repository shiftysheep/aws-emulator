// SPDX-License-Identifier: CC0-1.0

//! The LEGACY subresource policy type, which applies ONE document to the LIST of resources it
//! names and which no resource provider stands behind.
//!
//! The rule this suite holds the service to: **Cloud Control API acts on a resource only through
//! the handlers the resource type's provider publishes, so a type that publishes no handler
//! package at all — the provisioning class the CloudFormation registry reports as
//! `NON_PROVISIONABLE` — has nothing for any action of this service to call: the action is
//! refused with the modelled `UnsupportedActionException` naming the type and the action, the
//! owning service is never asked anything, and the resource the request described is left
//! exactly as it was.**
//!
//! Why it matters: a client reads the registry to learn which types it may drive through this
//! API. A legacy type served here instead of refused writes, through Cloud Control, a resource
//! AWS only provisions inside a stack — and a client that never sees the refusal never learns it
//! must declare the type in a template.
//!
//! The halves of the rule are asserted together because they are one fact: the refusal is
//! reached BEFORE the owning service is called, so "refused" and "the queue carries no document"
//! cannot be separated. The last case is the positive control and the reason the gate is about
//! the TYPE rather than about the document: the single-resource replacement
//! (`AWS::SQS::QueueInlinePolicy`), whose provider answers every event, writes the very same
//! document to the very same queue.
//!
//! The class as a whole — every action against every type with no provider — is
//! `unsupported_actions`; the registry side of it, the `ProvisioningType` each class is reported
//! in, is the owning service's own suite.

use serde_json::json;

use super::emulator::Emulator;
use super::queue_policy_identity::{carried_policy, document};
use super::sqs_queue_read_through::create_native;
use super::unsupported_actions::assert_unsupported;

/// The policy over a LIST of queues, whose declaration names them in `Queues`: the legacy type,
/// which publishes no handler package.
const QUEUE_POLICY: &str = "AWS::SQS::QueuePolicy";

/// The policy of ONE queue, whose declaration names it in `Queue`: the provider-backed
/// replacement.
const QUEUE_INLINE_POLICY: &str = "AWS::SQS::QueueInlinePolicy";

#[tokio::test]
async fn a_legacy_policy_type_is_refused_and_leaves_the_queue_as_it_was() {
    let emulator = Emulator::with_sqs();
    let url = create_native(&emulator, "legacy-policy-refusal", &json!({})).await;
    let declared = document("Deny");

    // The create the issue's client would have issued: a well-formed desired state of the legacy
    // type, naming the queue it would write to.
    let (status, body) = emulator
        .create(
            QUEUE_POLICY,
            &json!({ "Queues": [url.clone()], "PolicyDocument": declared.clone() }),
            None,
        )
        .await;
    assert_unsupported(
        status,
        &body,
        QUEUE_POLICY,
        "CREATE",
        "a create of the legacy plural policy type",
    );

    // ...and the enumeration of it, which has no list handler to run either.
    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(QUEUE_POLICY, None, None, None),
        )
        .await;
    assert_unsupported(
        status,
        &body,
        QUEUE_POLICY,
        "LIST",
        "a listing of the legacy plural policy type",
    );

    // The refusal is reached before the owning service is asked anything, so the queue the
    // refused create named carries no document at all.
    let carried = carried_policy(&emulator, &url).await;
    assert_eq!(
        carried, None,
        "after the refused create: expected Amazon SQS to hold no policy on {url:?}, got \
         {carried:?}"
    );

    // The positive control: the replacement type a provider DOES stand behind writes that same
    // document to that same queue.
    let identifier = emulator
        .provision(
            QUEUE_INLINE_POLICY,
            &json!({ "Queue": url.clone(), "PolicyDocument": declared.clone() }),
        )
        .await;
    assert_eq!(
        identifier, url,
        "the replacement type: expected the policy to be identified by its queue ({url:?}), got \
         {identifier:?}"
    );
    let carried = carried_policy(&emulator, &url).await;
    assert_eq!(
        carried.as_ref(),
        Some(&declared),
        "the replacement type: expected Amazon SQS to hold the declared policy on {url:?}, got \
         {carried:?}"
    );
}
