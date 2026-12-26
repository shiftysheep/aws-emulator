// SPDX-License-Identifier: CC0-1.0

//! The files a trading partner DROPS in a capability's input location, taken in and
//! transformed.
//!
//! An EDI file does not usually arrive through an API call: the partner writes it into the
//! Amazon S3 location an `edi` capability names as its `inputLocation`, under the
//! `tradingPartnerId` of the partnership that capability is bound to, and the processing runs
//! by itself. So a capability a partnership trades under is WATCHED: each object dropped
//! under `<inputLocation key>/<tradingPartnerId>/` is read, transformed by the transformer the
//! capability names (one output document per transaction set for a transformer that splits by
//! transaction set), written under `<outputLocation key>/<tradingPartnerId>/`, acknowledged
//! with the X12 documents the partnership asks for, and announced on the account's default
//! event bus exactly as a job a caller started is ([`super::events`]) — with the partnership
//! named beside the transformer in the announcement's `resources`, because a partnership is
//! what drove the run.
//!
//! The run itself is the ONE run this service has ([`super::run_job`]), so a dropped file and
//! an API-started job transform the same way, write the same documents and announce the same
//! outcomes; the only difference is what addressed them. The job each drop runs is recorded
//! like any other ([`crate::state::TransformerJob`]), so `GetTransformerJob` reports it.
//!
//! EXACTLY ONCE per object: the watcher claims a dropped object under the state guard before
//! it reads it ([`crate::state::ComAmazonawsB2biB2biState::claim_ingested_object`]), so
//! looking at one location again does not transform a file again.
//!
//! One task serves the whole account, started by the call that first makes an ingestion
//! possible ([`watch`]) and stopped once no partnership is left to trade under. It holds no
//! store guard across a look, reaches Amazon S3 and EventBridge the way every other part of
//! this service does — the AWS SDK over the framework's in-process callback, through
//! [`crate::state::s3_client`] — and opens no socket, resolves no name and reaches nothing
//! outside this process.

use std::sync::Arc;
use std::time::Duration;

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{events, run_job, under, JobFiles, Outcome};
use crate::ops::types::{CapabilityConfiguration, S3Location, X12AcknowledgmentOptions};

/// How long the watcher waits between two looks at the locations it watches.
///
/// The pause is what bounds the rate at which watching one account costs work: the loop
/// yields here every round, so a partnership deleted while it waits stops it on the next
/// round. Short beside the span anything else in this emulator is owed in, so a file written
/// a moment ago is taken in a moment later.
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// How many dropped objects ONE look at one location lists.
///
/// The clamp the object store itself applies to a listing, so a location holding more objects
/// than this has the rest listed by the looks after it.
const MAX_OBJECTS_PER_LOOK: i32 = 100;

/// How many locations ONE round looks at, how many (partnership, capability) pairs it WALKS
/// to find them, and how many dropped objects it takes in ACROSS all of them.
///
/// What bounds the work one round does, as a product rather than one factor at a time: the
/// locations are those of the capabilities this account's partnerships trade under, every one
/// of them created by a caller (up to [`crate::state::MAX_RECORDS_PER_STORE`] partnerships,
/// each binding a list of capabilities the model bounds only per element), so without these
/// three a single round would enumerate, list and transform as much as a caller had asked
/// for — four times a second, for as long as the process runs. A round therefore WALKS a
/// fixed number of pairs, builds at most a fixed number of locations out of them, and takes
/// in a fixed number of files however many are waiting; each round RESUMES at the pair the
/// last one stopped at ([`Cursor`]), so the rest are served by the rounds after it and no
/// location is starved by the ones ahead of it.
const MAX_LOCATIONS_PER_ROUND: usize = 10;
const MAX_PAIRS_PER_ROUND: usize = 100;
const MAX_INGESTS_PER_ROUND: usize = 25;

/// How the reason a dropped object could not be read names it: a drop addresses the
/// capability's own `inputLocation`, not a member of any request.
const INPUT_MEMBER: &str = "inputLocation";

/// The `CapabilityDirection` of a capability that TAKES IN the files a partner sends
/// (`smithy_query(query="shape",shape="CapabilityDirection")` -> `INBOUND | OUTBOUND`).
const DIRECTION_INBOUND: &str = "INBOUND";

/// Where a round's walk over the (partnership, capability) pairs STARTS: the position in the
/// partnership creation order, and the position in that partnership's own capability list.
///
/// Carried from round to round, so the walk one round is allowed makes progress through the
/// store instead of re-reading its beginning, and wraps around once it runs past the end.
#[derive(Debug, Default, Clone, Copy)]
struct Cursor {
    partnership: usize,
    capability: usize,
}

/// One capability a partnership trades under, as a round reads it: where its partner's files
/// are dropped, what transforms them, where the results go and what they are acknowledged
/// with.
///
/// Every member is SMALL: a round reads one of these per watched location under the state
/// guard, so it holds no transformer record — which carries the caller's whole mapping
/// template — and names the transformer by id instead. The record itself is read once, for a
/// file that is really being taken in ([`take_in`]).
struct Ingest {
    /// The partnership the files are traded under, which an announcement names beside the
    /// transformer.
    partnership_arn: String,
    /// The transformer the capability names, which the run is performed by.
    transformer_id: String,
    /// The bucket the partner drops into, and the prefix its drops sit under.
    input_bucket: String,
    input_prefix: String,
    /// Where the documents of a drop are written: the capability's output location under the
    /// same partner's own prefix.
    output: S3Location,
    /// The acknowledgments the partnership asks the dropped files to be answered with.
    acknowledgment: Option<X12AcknowledgmentOptions>,
}

/// The locations one round watches, walked from `cursor`, and the cursor the next round
/// resumes at.
///
/// BOUNDED on both counts, because it runs under the state guard: it advances the cursor by
/// one position per step and takes at most [`MAX_PAIRS_PER_ROUND`] steps, building at most
/// [`MAX_LOCATIONS_PER_ROUND`] locations out of them, so neither the work nor the allocation
/// of one round grows with how many partnerships a caller created or how long a capability
/// list it bound. A cursor past the end of the store starts the walk over.
fn watched(state: &crate::state::ComAmazonawsB2biB2biState, cursor: Cursor) -> (Vec<Ingest>, Cursor) {
    let mut watching: Vec<Ingest> = Vec::new();
    let mut at = cursor;
    for _ in 0..MAX_PAIRS_PER_ROUND {
        if watching.len() >= MAX_LOCATIONS_PER_ROUND || state.partnership_order.is_empty() {
            break;
        }
        if at.partnership >= state.partnership_order.len() {
            at = Cursor::default();
        }
        let held = state
            .partnership_order
            .get(at.partnership)
            .and_then(|partnership_id| state.partnerships.get(partnership_id));
        // A position naming no partnership, and a partnership whose list this walk has
        // reached the end of, are both "on to the next partnership": the step the loop
        // counts is the cursor's, so the walk always advances and always terminates.
        let Some(partnership) = held else {
            at = Cursor {
                partnership: at.partnership.saturating_add(1),
                capability: 0,
            };
            continue;
        };
        let Some(capability_id) = partnership.capabilities.get(at.capability) else {
            at = Cursor {
                partnership: at.partnership.saturating_add(1),
                capability: 0,
            };
            continue;
        };
        if let Some(ingest) = watchable(state, partnership, capability_id) {
            watching.push(ingest);
        }
        at.capability = at.capability.saturating_add(1);
    }
    (watching, at)
}

/// The location the capability `capability_id` makes watchable for `partnership`, or `None`
/// when it makes none.
///
/// A capability is watched when a partnership binds it, it is an `edi` capability that is not
/// the OUTBOUND direction (`capabilityDirection` "specifies whether this is capability is for
/// inbound or outbound transformations"), and the transformer it names is ACTIVE — "for the
/// transformer to be used in a capability, its status must active"
/// (`CreateTransformerResponse$status`), so a capability naming one that is not takes nothing
/// in until it is.
fn watchable(
    state: &crate::state::ComAmazonawsB2biB2biState,
    partnership: &crate::state::Partnership,
    capability_id: &str,
) -> Option<Ingest> {
    let capability = state.capabilities.get(capability_id)?;
    let CapabilityConfiguration::Edi(edi) = &capability.configuration;
    if edi
        .capability_direction
        .as_deref()
        .is_some_and(|direction| direction != DIRECTION_INBOUND)
    {
        return None;
    }
    if state
        .transformers
        .get(&edi.transformer_id)
        .is_none_or(|transformer| transformer.status != crate::state::TRANSFORMER_STATUS_ACTIVE)
    {
        return None;
    }
    let input_bucket = edi.input_location.bucket_name.clone().unwrap_or_default();
    if input_bucket.is_empty() {
        return None;
    }
    // The partner's own prefix inside each location: the files one partnership trades sit
    // apart from every other partnership's, under the id this service minted for it.
    let input_prefix = format!(
        "{}/",
        under(
            edi.input_location.key.as_deref().unwrap_or_default(),
            &partnership.trading_partner_id,
        )
    );
    let output = S3Location {
        bucket_name: edi.output_location.bucket_name.clone(),
        key: Some(format!(
            "{}/",
            under(
                edi.output_location.key.as_deref().unwrap_or_default(),
                &partnership.trading_partner_id,
            )
        )),
    };
    Some(Ingest {
        partnership_arn: partnership.partnership_arn.clone(),
        transformer_id: edi.transformer_id.clone(),
        input_bucket,
        input_prefix,
        output,
        acknowledgment: partnership
            .capability_options
            .as_ref()
            .and_then(|options| options.inbound_edi.as_ref())
            .and_then(|inbound| inbound.x12.as_ref())
            .and_then(|x12| x12.acknowledgment_options.clone()),
    })
}

/// Start watching this account's capability input locations, if nothing is watching them yet.
///
/// Called by every operation that can make an ingestion possible — a partnership binding a
/// capability is what gives a drop somewhere to be dropped — and returns at once: the watching
/// itself runs in a task of its own, over the caller's own clone of the in-process callback,
/// so a dropped file is read exactly where that call could have read it. Starting twice is a
/// no-op: the flag is taken under the state guard, so of any number of calls exactly one
/// starts the task.
pub(crate) fn watch<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) {
    let Some(state) = crate::state::service_state(&**engine) else {
        return;
    };
    {
        let mut store = state.lock();
        if store.ingestion_watcher_running {
            return;
        }
        store.ingestion_watcher_running = true;
    }
    // Nothing to spawn onto outside a runtime (a direct unit test of a handler), and the
    // flag is given back so a later call inside one starts the watching after all.
    if ::tokio::runtime::Handle::try_current().is_err() {
        state.lock().ingestion_watcher_running = false;
        return;
    }
    let engine = Arc::clone(engine);
    let callback = ctx.callback().clone();
    let region = crate::state::request_region(ctx.parts());
    let watching = ::tokio::spawn(async move { watching(&engine, &callback, &region).await });
    // Held so the task stays abortable for as long as it runs; a task that has already
    // finished is replaced rather than kept.
    state.lock().ingestion_watcher = Some(watching);
}

/// Look at the watched locations, round after round, until this account has no partnership
/// left to trade under.
///
/// Each round does a bounded amount of work — it WALKS at most [`MAX_PAIRS_PER_ROUND`]
/// (partnership, capability) pairs, looks at at most [`MAX_LOCATIONS_PER_ROUND`] of the
/// locations they name and takes in at most [`MAX_INGESTS_PER_ROUND`] files, whatever is
/// waiting — and resumes at the pair the last round stopped at, so the work one round costs
/// does not grow with how many partnerships, capability bindings or dropped files a caller has
/// created, and no watched location is starved by the ones ahead of it.
async fn watching<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    region: &str,
) {
    let mut resume_at = Cursor::default();
    loop {
        let Some(state) = crate::state::service_state(&**engine) else {
            return;
        };
        let (watching, partnerships, remembered) = {
            let store = state.lock();
            let (watching, next) = watched(&store, resume_at);
            resume_at = next;
            (watching, store.partnerships.len(), store.ingested_objects.len())
        };
        // Nothing left to trade under, or no room left to remember another file taken in:
        // the watching ends, and the flag is given back so a partnership created later
        // starts it again. Stopping is what keeps a file from being transformed TWICE — the
        // memory of what was taken in is never forgotten, so it is the watching that gives
        // way once the memory is full, never the exactly-once guarantee.
        if partnerships == 0 || remembered >= crate::state::MAX_INGESTED_OBJECTS {
            if remembered >= crate::state::MAX_INGESTED_OBJECTS {
                ::tracing::warn!(
                    remembered,
                    "no further dropped file is taken in: this emulator remembers as many as \
                     it holds"
                );
            }
            state.lock().ingestion_watcher_running = false;
            return;
        }
        let mut taken = 0usize;
        for ingest in &watching {
            if taken >= MAX_INGESTS_PER_ROUND {
                break;
            }
            for key in dropped(callback, region, ingest).await {
                if taken >= MAX_INGESTS_PER_ROUND {
                    break;
                }
                // The claim is taken BEFORE the object is read, so a file is transformed
                // once however many rounds list it.
                let claimed = state
                    .lock()
                    .claim_ingested_object(&ingest.input_bucket, &key);
                if !claimed {
                    continue;
                }
                taken += 1;
                take_in(engine, callback, region, ingest, &key).await;
            }
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The objects dropped under `ingest`'s input prefix, as the object store lists them.
///
/// A key ending in `/` is the folder marker a console creates and holds no interchange, so it
/// is not one of them; a listing the store does not answer — no object storage mounted, a
/// bucket that is not there — is no drop at all rather than a failure of anything.
async fn dropped(callback: &EmbeddedEmulator, region: &str, ingest: &Ingest) -> Vec<String> {
    match crate::state::s3_client(callback, region)
        .list_objects_v2()
        .bucket(&ingest.input_bucket)
        .prefix(&ingest.input_prefix)
        .max_keys(MAX_OBJECTS_PER_LOOK)
        .send()
        .await
    {
        Ok(listed) => listed
            .contents()
            .iter()
            .filter_map(|object| object.key())
            .filter(|key| !key.is_empty() && !key.ends_with('/'))
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Take ONE dropped object in: run the capability's transformer over it, record the job and
/// announce what the run did.
async fn take_in<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    region: &str,
    ingest: &Ingest,
    key: &str,
) {
    let Some(state) = crate::state::service_state(&**engine) else {
        return;
    };
    let input = S3Location {
        bucket_name: Some(ingest.input_bucket.clone()),
        key: Some(key.to_string()),
    };
    // The transformer this run is performed by, read ONCE for a file that is really being
    // taken in rather than per round: a transformer record carries the caller's whole mapping
    // template. One that was deleted, or taken out of ACTIVE, between the look and here runs
    // nothing.
    let (transformer, job_id) = {
        let store = state.lock();
        let Some(transformer) = store
            .transformers
            .get(&ingest.transformer_id)
            .filter(|transformer| {
                transformer.status == crate::state::TRANSFORMER_STATUS_ACTIVE
            })
            .cloned()
        else {
            return;
        };
        let mut job_id = crate::state::new_transformer_job_id();
        while store.transformer_jobs.contains_key(&job_id) {
            job_id = crate::state::new_transformer_job_id();
        }
        (transformer, job_id)
    };

    // The run, with no store guard held: it reads the dropped object and writes its
    // documents through the emulator's own Amazon S3.
    let (outcome, read_file) =
        match crate::state::read_edi_object(callback, region, &input, INPUT_MEMBER).await {
            Ok(text) => {
                let read_file = events::FileAttributes::of(&input, text.len());
                (
                    run_job(
                        callback,
                        region,
                        &transformer,
                        ingest.acknowledgment.clone(),
                        text,
                        JobFiles {
                            input: &input,
                            output: &ingest.output,
                        },
                        &job_id,
                    )
                    .await,
                    read_file,
                )
            }
            Err(failure) => (
                Outcome::failed(format!(
                    "The input file could not be read: {}",
                    failure.message()
                )),
                events::FileAttributes::unmeasured(&input),
            ),
        };

    // The job the drop ran, recorded the way a job a caller started is, so a client that
    // reads the id off the announcement is answered about it. It carries no request digest:
    // no request started it, so no `@idempotencyToken` can replay it.
    {
        let mut store = state.lock();
        store.record_transformer_job(crate::state::TransformerJob {
            transformer_job_id: job_id.clone(),
            transformer_id: transformer.transformer_id.clone(),
            request_digest: String::new(),
            status: outcome.status.to_string(),
            output_files: outcome.output_locations(),
            message: outcome.message.clone(),
        });
    }

    // …and announced, with nothing held: the resources a partnership-driven run is about
    // are the transformer that ran it and the partnership the file was traded under.
    let announcements =
        outcome.announcements(&job_id, &read_file, &events::X12Type::of(&transformer));
    events::publish(
        callback,
        region,
        &[
            transformer.transformer_arn.clone(),
            ingest.partnership_arn.clone(),
        ],
        &announcements,
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{EdiConfiguration, EdiType, X12Details};

    /// A store holding `partnerships` partnerships, each binding `bindings` entries of one
    /// watchable capability — the shape a caller can grow without limit, and the one a round's
    /// walk has to stay bounded over.
    fn given(partnerships: usize, bindings: usize) -> crate::state::ComAmazonawsB2biB2biState {
        let mut store = crate::state::ComAmazonawsB2biB2biState::default();
        let at = crate::state::now();
        store.transformers.insert(
            "tr-1".to_string(),
            crate::state::Transformer {
                transformer_id: "tr-1".to_string(),
                transformer_arn: "arn:aws:b2bi:us-east-1:000000000000:transformer/tr-1"
                    .to_string(),
                name: "tr-1".to_string(),
                status: crate::state::TRANSFORMER_STATUS_ACTIVE.to_string(),
                file_format: None,
                mapping_template: None,
                edi_type: None,
                sample_document: None,
                input_conversion: None,
                mapping: None,
                output_conversion: None,
                sample_documents: None,
                created_at: at,
                modified_at: None,
                tags: Vec::new(),
                request_digest: String::new(),
            },
        );
        store.capabilities.insert(
            "ca-1".to_string(),
            crate::state::Capability {
                capability_id: "ca-1".to_string(),
                capability_arn: "arn:aws:b2bi:us-east-1:000000000000:capability/ca-1".to_string(),
                name: "ca-1".to_string(),
                r#type: "edi".to_string(),
                configuration: CapabilityConfiguration::Edi(EdiConfiguration {
                    capability_direction: Some(DIRECTION_INBOUND.to_string()),
                    r#type: EdiType::x12Details(X12Details::default()),
                    input_location: S3Location {
                        bucket_name: Some("edi".to_string()),
                        key: Some("inbox".to_string()),
                    },
                    output_location: S3Location {
                        bucket_name: Some("edi".to_string()),
                        key: Some("outbox".to_string()),
                    },
                    transformer_id: "tr-1".to_string(),
                }),
                instructions_documents: None,
                created_at: at,
                modified_at: None,
                tags: Vec::new(),
                request_digest: String::new(),
            },
        );
        for number in 0..partnerships {
            let partnership_id = format!("ps-{number}");
            store.partnerships.insert(
                partnership_id.clone(),
                crate::state::Partnership {
                    partnership_arn: format!(
                        "arn:aws:b2bi:us-east-1:000000000000:partnership/{partnership_id}"
                    ),
                    partnership_id: partnership_id.clone(),
                    profile_id: "p-1".to_string(),
                    name: partnership_id.clone(),
                    email: "partner@example.com".to_string(),
                    phone: None,
                    capabilities: vec!["ca-1".to_string(); bindings],
                    capability_options: None,
                    trading_partner_id: format!("tp-{number}"),
                    created_at: at,
                    modified_at: None,
                    tags: Vec::new(),
                    request_digest: String::new(),
                },
            );
            store.partnership_order.push(partnership_id);
        }
        store
    }

    /// RULE: one round's walk over the (partnership, capability) pairs is bounded whatever the
    /// store holds — at most [`MAX_LOCATIONS_PER_ROUND`] locations out of at most
    /// [`MAX_PAIRS_PER_ROUND`] pairs — and the cursor it answers makes the next round carry on
    /// from where it stopped rather than read the same pairs again.
    ///
    /// The rows differ along what the bound generalises over: an empty store, a store with
    /// fewer pairs than one round walks, one with more locations than a round builds, and one
    /// whose pairs a caller multiplied by binding the same capability many times over.
    #[test]
    fn one_rounds_walk_is_bounded_whatever_the_store_holds() {
        let rows: [(&str, usize, usize); 4] = [
            ("nothing to watch", 0, 0),
            ("fewer pairs than one round walks", 3, 1),
            ("more locations than one round builds", 40, 1),
            ("one partnership binding a capability many times over", 1, 500),
        ];
        for (case, partnerships, bindings) in rows {
            let store = given(partnerships, bindings);
            let mut cursor = Cursor::default();
            let mut seen = 0usize;
            // Several rounds, so the walk is asked to make progress rather than to start over.
            for round in 0..4 {
                let (watching, next) = watched(&store, cursor);
                assert!(
                    watching.len() <= MAX_LOCATIONS_PER_ROUND,
                    "case {case:?}, round {round}: a round builds at most \
                     {MAX_LOCATIONS_PER_ROUND} locations, got {}",
                    watching.len()
                );
                for ingest in &watching {
                    assert!(
                        ingest.input_prefix.starts_with("inbox/")
                            && ingest.input_prefix.ends_with('/'),
                        "case {case:?}: a watched location is the partner's own prefix inside \
                         the capability's input location, got {:?}",
                        ingest.input_prefix
                    );
                }
                seen += watching.len();
                assert!(
                    next.partnership != cursor.partnership || next.capability != cursor.capability
                        || partnerships == 0,
                    "case {case:?}, round {round}: the walk must advance, got the same cursor \
                     {cursor:?}"
                );
                cursor = next;
            }
            // A store with pairs to walk yields locations; an empty one yields none at all.
            assert_eq!(
                seen == 0,
                partnerships == 0,
                "case {case:?}: expected {} location(s) over four rounds, got {seen}",
                if partnerships == 0 { "no" } else { "some" }
            );
        }
    }
}
