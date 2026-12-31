// SPDX-License-Identifier: CC0-1.0

//! What becomes of an accepted ASYNCHRONOUS submission: the work it was accepted for, and
//! the object that work owes at the location the acceptance reported.
//!
//! # The rule this module implements
//!
//! An asynchronous invocation is a PROMISE-THEN-POLL protocol. The 202 answers the queueing
//! of the submission and reports WHERE its result will be; the service then reads the payload
//! the submission named (the object its `InputLocation` addresses, or the inline `Body`),
//! hands those exact bytes to the model deployed behind the endpoint, and writes the model's
//! response as an object at the reported `OutputLocation` — or the failure at the reported
//! `FailureLocation`. A client that polls the location it was handed eventually reads the
//! answer there, which is the whole point of the asynchronous API: the work happens while the
//! client is away, so it cannot wait for anybody to ask about it.
//!
//! So the transition out of the one non-terminal status, and the OBJECT that transition owes,
//! fall due a fixed span after the submitting call ([`super::ASYNC_OUTCOME_DUE_AFTER`]) and
//! are owed at that instant whether or not anybody calls this service again.
//!
//! # What computes the answer
//!
//! Nothing is synthesised. The payload is handed to the SAME serving step a real-time
//! invocation of that endpoint takes ([`super::inference::serve`]): the model behind the
//! endpoint's variant is read out of this emulator's own Amazon S3 and applied to those exact
//! bytes, so an inline body and an `InputLocation` holding the same bytes give the model the
//! same input and the endpoint answers both the same. Where nothing computed an answer — the
//! payload could not be read, the variant names no artifact, the artifact holds no model this
//! emulator can apply, or the model's own code refused — the submission FAILS with that
//! condition, reported in the failure object and as the record's reason, rather than
//! completing with an output object nothing wrote.
//!
//! # Where the objects are written
//!
//! Through this emulator's own Amazon S3, over the in-process hop every emulated service
//! reaches another by (`sagemaker::state::s3_client_through`), so the object a client polls
//! for with `GetObject` is the object this wrote. The guard of this service's store is NEVER
//! held while that call is made: the object is taken off the record under the guard
//! ([`super::ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState::take_due_async_deliveries`]),
//! written with no guard held, and the record's outcome reported afterwards — so no read ever
//! reports a submission `Completed` whose object is not there yet.

use ::std::time::{Duration, SystemTime};

use ::smithy_server_runtime::EmbeddedEmulator;

/// The SageMaker CONTROL PLANE, which owns the model this submission is served from, the hop
/// into Amazon S3 and the reading and writing of one object over it.
use ::service_com_amazonaws_sagemaker_sagemaker as sagemaker;

use super::{AsyncProduct, DueDelivery};

/// How many bytes of a referenced input payload one submission reads.
///
/// A CHOSEN bound, not a published one: the payload is handed to the model in memory, so the
/// read is bounded the way every other read of a caller's own objects in this emulator is. It
/// is well past the inline source's own modelled ceiling (`AsyncBodyBlob` is
/// `@length 0..128000`), so a submission that could have carried its payload inline can always
/// reference it instead.
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;

/// How long past a submission's due instant the pump wakes up.
///
/// The due instant is a `SystemTime` and the wait is the async runtime's own timer, so a
/// wake-up at exactly the span can land a hair BEFORE the instant it was armed for and find
/// nothing due. The slack is far below any span a caller could observe, and it is never zero,
/// so a wake-up for an instant already past still hands the runtime back.
const DUE_SLACK: Duration = Duration::from_millis(50);

/// The longest one wake-up of the pump waits before it looks at the store again.
///
/// Every object this clock owes falls due [`super::ASYNC_OUTCOME_DUE_AFTER`] after the call
/// that accepted the submission, so a wait is never near this value; it is a backstop, so a due
/// instant far in the future cannot park the pump indefinitely.
const MAX_DELIVERY_WAIT: Duration = Duration::from_secs(5);

/// How many wake-ups one pump makes before it stands down.
///
/// A backstop, not a budget: the objects the store owes are already finite — one per accepted
/// submission, and the queue is capped by [`super::MAX_QUEUED_ASYNC_INVOCATIONS`] — and every
/// wake-up either writes what the clock has made due or clears the due instant that woke it. The
/// cap guarantees termination even if a record the settle cannot place were to leave its due
/// instant standing, and the next submission starts a fresh pump.
const MAX_DELIVERY_WAKE_UPS: usize = 4_096;

/// What one accepted submission's input is, as the request named it.
///
/// Exactly one of the two, which is the request's own rule ("Body and InputLocation are
/// mutually exclusive. Provide exactly one of them.") and is decided by the handler before
/// anything here runs.
#[derive(Debug, Clone, Copy)]
pub enum InputSource<'r> {
    /// The inline `Body` the submission carried.
    Inline(&'r [u8]),
    /// The `InputLocation` it referenced: "the Amazon S3 URI where the inference request
    /// payload is stored", in either spelling the member's pattern admits
    /// (`^(https|s3)://([^/]+)/?(.*)$`).
    Referenced(&'r str),
}

/// The submission whose work [`perform`] carries out.
#[derive(Debug, Clone, Copy)]
pub struct Submission<'r> {
    /// The endpoint the submission addressed, whose deployed model serves it.
    pub endpoint_name: &'r str,
    pub input: InputSource<'r>,
    /// `ContentType`: the media type the payload is offered under.
    pub content_type: Option<&'r str>,
    /// `Accept`: the media type the answer is asked for in.
    pub accept: Option<&'r str>,
    /// The id the response reported for this submission.
    pub inference_id: &'r str,
}

/// The error code a failure object names, as the REAL-TIME invocation of the same endpoint
/// would be refused: a condition of the model is that operation's `ModelError`, one of the
/// request its `ValidationError`, and a fault of this process its `InternalFailure`.
#[derive(Debug, Clone, Copy)]
enum FailureCode {
    /// The model behind the endpoint did not answer.
    ModelError,
    /// The submission's own input could not be read, so there was nothing to hand the model.
    ValidationError,
    /// The work could not be performed at all.
    InternalFailure,
}

impl FailureCode {
    /// The code as the failure object names it, which is the error shape the equivalent
    /// real-time refusal carries.
    fn label(self) -> &'static str {
        match self {
            Self::ModelError => "ModelError",
            Self::ValidationError => "ValidationError",
            Self::InternalFailure => "InternalFailure",
        }
    }
}

/// Carry out the work `submission` was accepted for, and answer the object it produced.
///
/// Call it with no guard of this service's store held: the payload is read and the model is
/// applied over calls into other services.
pub async fn perform<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    submission: &Submission<'_>,
    now: SystemTime,
) -> AsyncProduct {
    let payload = match input_payload(ctx.callback(), region, submission.input).await {
        Ok(payload) => payload,
        Err(reason) => return refused(FailureCode::ValidationError, reason, None, None),
    };
    // The variant the submission routes to: this operation binds neither `TargetVariant` nor
    // `InferenceComponentName`, so it routes to the first variant the endpoint's configuration
    // listed — the same one a real-time invocation naming nothing routes to.
    let serving = super::serving_variants(engine, submission.endpoint_name)
        .into_iter()
        .next();
    let served = super::inference::serve(
        engine,
        ctx,
        region,
        submission.endpoint_name,
        serving.as_ref(),
        &super::inference::Payload {
            body: &payload,
            content_type: submission.content_type,
            accept: submission.accept,
            inference_id: Some(submission.inference_id),
        },
        now,
    )
    .await;
    match served {
        Ok(answered) => AsyncProduct::Answered(answered.answer.body),
        Err(super::inference::NoInference::Refused(refusal)) => {
            // What the model reported for an invocation it did not answer, in the same words
            // the real-time routes refuse one with (`sagemaker::state::model_failure`), so a
            // failure object and a `ModelError` say the same thing about the same model.
            let reported = sagemaker::state::model_failure(
                &refusal,
                submission.endpoint_name,
                region,
                ::engine::EMULATOR_ACCOUNT_ID,
            );
            refused(
                FailureCode::ModelError,
                reported.message,
                reported.original_status_code,
                reported.original_message,
            )
        }
        Err(super::inference::NoInference::Fault(reason)) => {
            refused(FailureCode::InternalFailure, reason.to_string(), None, None)
        }
    }
}

/// The bytes the model is handed: the inline source as it arrived, or the object the
/// referenced location addresses, read out of this emulator's own Amazon S3.
///
/// `Err` is the sentence the submission fails with — a location that addresses no object at
/// all, or one the object store answered nothing for.
async fn input_payload(
    callback: &EmbeddedEmulator,
    region: &str,
    source: InputSource<'_>,
) -> Result<Vec<u8>, String> {
    let location = match source {
        InputSource::Inline(body) => return Ok(body.to_vec()),
        InputSource::Referenced(location) => location,
    };
    let Some(object) = input_object(location) else {
        return Err(format!(
            "The InputLocation {location} does not address an Amazon S3 object."
        ));
    };
    let client = sagemaker::state::s3_client_through(callback, region);
    sagemaker::state::read_object(&client, &object, MAX_INPUT_BYTES)
        .await
        .map_err(|detail| {
            format!(
                "The inference request payload at {} could not be read: {detail}",
                object.uri()
            )
        })
}

/// The object an `InputLocation` addresses, in either spelling the member's pattern admits.
///
/// The `s3://` URI, the object's Amazon S3 endpoint URL (virtual-hosted or path-style), and the
/// URL of an endpoint of THIS EMULATOR, where a bucket travels in the path, are all read by the
/// ONE reading of such a value this workspace keeps
/// (`service_common::s3_uri::served_url_object_address`). The host is only ever read FOR the
/// bucket and then dropped: the read itself goes over the in-process hop, so no part of a
/// caller's URL is ever a destination.
fn input_object(location: &str) -> Option<sagemaker::state::S3Location> {
    let (bucket, key) = ::service_common::s3_uri::served_url_object_address(location)?;
    Some(sagemaker::state::S3Location { bucket, key })
}

/// The product of a submission nothing answered: the failure object naming the condition, and
/// the sentence the record reports once that object is written.
///
/// The document states what the equivalent real-time refusal states: the error shape it would
/// carry, the service's own sentence about the invocation, and — where the model's CONTAINER
/// itself answered — that container's own status and sentence, unwrapped beside it.
fn refused(
    code: FailureCode,
    reason: String,
    original_status_code: Option<i32>,
    original_message: Option<String>,
) -> AsyncProduct {
    let mut document = ::serde_json::Map::new();
    document.insert(
        "ErrorCode".to_string(),
        ::serde_json::Value::from(code.label()),
    );
    document.insert(
        "ErrorMessage".to_string(),
        ::serde_json::Value::from(reason.clone()),
    );
    if let Some(status) = original_status_code {
        document.insert(
            "OriginalStatusCode".to_string(),
            ::serde_json::Value::from(status),
        );
    }
    if let Some(message) = original_message {
        document.insert(
            "OriginalMessage".to_string(),
            ::serde_json::Value::from(message),
        );
    }
    AsyncProduct::Refused {
        document: ::serde_json::Value::Object(document)
            .to_string()
            .into_bytes(),
        reason,
    }
}

/// Write the objects the clock has already made due at `now`, and report each submission's
/// outcome once its object is in the location the acceptance reported.
///
/// The ONE settle path, taken by every request this service answers and by the delivery each
/// accepted submission arms ([`deliver_when_due`]), so an object is written and an outcome
/// reported the same way whichever got there first. Each object is taken off its record, so
/// two settles racing each other write one object once.
///
/// Call it with NO guard of this service's store held — it awaits.
pub async fn settle_due_async_invocations<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    region: &str,
    now: SystemTime,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let due = state.lock().take_due_async_deliveries(now);
    if due.is_empty() {
        return;
    }
    for delivery in due {
        let reported = match write_delivery(callback, region, &delivery).await {
            Ok(()) => delivery.reason.clone(),
            Err(detail) => Some(undelivered(&delivery, &detail)),
        };
        state
            .lock()
            .settle_async_delivery(delivery.sequence, reported);
    }
}

/// Write one due submission's object at the location its acceptance reported.
///
/// A delivery with no location at all is a FAILURE of a submission whose endpoint configures
/// no failure path: nothing was promised anywhere, so there is nothing to write and nothing
/// failed to be written.
async fn write_delivery(
    callback: &EmbeddedEmulator,
    region: &str,
    delivery: &DueDelivery,
) -> Result<(), String> {
    let Some(location) = delivery.location.as_deref() else {
        return Ok(());
    };
    let Some(object) = sagemaker::state::S3Location::parse(location) else {
        return Err(format!("{location} does not address an Amazon S3 object"));
    };
    let client = sagemaker::state::s3_client_through(callback, region);
    // The object belongs to the endpoint's own asynchronous output configuration, which
    // declares no key of its own, so the destination bucket's default encryption applies to
    // it.
    sagemaker::state::write_object(&client, &object, delivery.body.clone(), None).await
}

/// What a submission reports when its object could not be written: the condition that stopped
/// the delivery, after whatever stopped the work itself.
///
/// The caller's own values are rendered in their escaped `Debug` form in the log beside it, so
/// a location carrying a newline cannot forge a log line.
fn undelivered(delivery: &DueDelivery, detail: &str) -> String {
    ::tracing::warn!(
        endpoint = ?delivery.endpoint_name,
        inference_id = ?delivery.inference_id,
        location = ?delivery.location,
        detail,
        "an asynchronous inference object could not be written to this emulator's Amazon S3"
    );
    let location = delivery.location.as_deref().unwrap_or_default();
    let undelivered =
        format!("The object of this inference could not be written to {location}: {detail}");
    match delivery.reason.as_deref() {
        Some(reason) => format!("{reason} {undelivered}"),
        None => undelivered,
    }
}

/// Drive the delivery of everything this store owes, with no further call from anybody.
///
/// Call it from the operation that ACCEPTS a submission, with no guard held: the work the
/// submission was accepted for is what the pump then writes, so a client that submits and never
/// calls this service again still finds the object at the location it was handed.
///
/// ONE task per store, never one per submission: it takes the store's single pump claim
/// ([`super::DeliveryPump`]), waits for the earliest instant the store owes an object at,
/// writes what is then due through the same settle every request takes, and stands down in the
/// one critical section that observes the store owing nothing. The claim is what bounds how
/// many waits are in flight however many submissions arrive, and the task's handle is KEPT on
/// the store, so the pump can be aborted and a pump it replaces is aborted rather than
/// forgotten. Every wake-up either writes an object the clock has made due or clears the due
/// instant that woke it, and the wake-ups are capped ([`MAX_DELIVERY_WAKE_UPS`]) so the loop
/// terminates even if a record the settle cannot place were to leave its due instant standing.
///
/// With no async runtime to drive it on — a store driven from a synchronous test — there is no
/// pump, and the objects are written by the next request instead, exactly as
/// [`settle_due_async_invocations`] does for one that arrives first.
pub fn drive_async_deliveries<Eng: Send + Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    callback: &EmbeddedEmulator,
    region: &str,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(generation) = state.lock().claim_delivery_pump() else {
        return;
    };
    let engine = ::std::sync::Arc::clone(engine);
    let callback = callback.clone();
    let region = region.to_string();
    let pumped = ::engine::ServiceState::clone(&state);
    let task = runtime.spawn(async move {
        // `true` only if the wake-up cap below is what ended the loop; a pump that ran out of
        // work has already released its claim inside the one critical section that observed it.
        let mut capped = true;
        for _ in 0..MAX_DELIVERY_WAKE_UPS {
            let Some(due_at) = state
                .lock()
                .next_delivery_due_or_release_pump(generation)
            else {
                capped = false;
                break;
            };
            // Every wake-up waits, even for an instant already past (the slack is never zero),
            // so the loop cannot become a spin and the runtime is handed back between wake-ups.
            let wait = due_at
                .duration_since(SystemTime::now())
                .unwrap_or_default()
                .saturating_add(DUE_SLACK)
                .min(MAX_DELIVERY_WAIT);
            ::tokio::time::sleep(wait).await;
            settle_due_async_invocations(&*engine, &callback, &region, SystemTime::now()).await;
        }
        if capped {
            // Only THIS pump's claim, so a pump started since keeps holding its own.
            state.lock().release_delivery_pump(generation);
        }
    });
    pumped.lock().set_delivery_pump(generation, task);
}

#[cfg(test)]
mod tests {
    use super::input_object;

    /// One row of the table below: the case, the location, and the bucket and key it
    /// addresses.
    type Row = (&'static str, &'static str, Option<(&'static str, &'static str)>);

    /// RULE: an `InputLocation` addresses one Amazon S3 object in either spelling the member's
    /// own pattern admits (`^(https|s3)://([^/]+)/?(.*)$`) — the `s3://` URI and the object's
    /// HTTPS URL — and a value that addresses no object at all addresses nothing.
    ///
    /// The rows differ along what the rule generalises over: the scheme, the addressing style
    /// (virtual-hosted, path-style, an endpoint of this emulator), the key's shape, and the
    /// values that name no object.
    #[test]
    fn an_input_location_addresses_the_object_it_names() {
        // (case, the location, the bucket and key it addresses)
        let rows: &[Row] = &[
            (
                "an s3 URI",
                "s3://payloads/in/req.json",
                Some(("payloads", "in/req.json")),
            ),
            (
                "an s3 URI with a nested key",
                "s3://payloads/in/2026/01/req.bin",
                Some(("payloads", "in/2026/01/req.bin")),
            ),
            (
                "a virtual-hosted object URL",
                "https://payloads.s3.us-east-1.amazonaws.com/in/req.json",
                Some(("payloads", "in/req.json")),
            ),
            (
                "a virtual-hosted URL on the global endpoint",
                "https://payloads.s3.amazonaws.com/in/req.json",
                Some(("payloads", "in/req.json")),
            ),
            (
                "a path-style object URL",
                "https://s3.us-east-1.amazonaws.com/payloads/in/req.json",
                Some(("payloads", "in/req.json")),
            ),
            (
                "an escaped path, which spells the key it decodes to",
                "https://s3.us-east-1.amazonaws.com/payloads/in/one%20two.bin",
                Some(("payloads", "in/one two.bin")),
            ),
            (
                "an object URL at an endpoint of this emulator, where the bucket is the path",
                "https://127.0.0.1:9297/payloads/in/req.json",
                Some(("payloads", "in/req.json")),
            ),
            (
                "a URL naming a bucket and nothing under it",
                "https://s3.us-east-1.amazonaws.com/payloads",
                None,
            ),
            ("an s3 URI naming no bucket", "s3:///in/req.json", None),
            (
                "a first segment that is no bucket name",
                "https://127.0.0.1:9297/Payloads/in/req.json",
                None,
            ),
            ("no URL at all", "", None),
        ];
        for (case, location, expected) in rows {
            let actual = input_object(location)
                .map(|object| (object.bucket.clone(), object.key.clone()));
            let read = actual
                .as_ref()
                .map(|(bucket, key)| (bucket.as_str(), key.as_str()));
            assert_eq!(
                read, *expected,
                "case {case:?} ({location}): expected {expected:?}, got {read:?}"
            );
        }
    }
}
