Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 6924de8305e84367faeb600f43a77a70e336579f

# The GetMedia handler names put_fragment as the producer's write path, the one write this crate documents as a producer-impossible seeding write

_Filed: 2026-12-28T21:34:34Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6924de8305e84367faeb600f43a77a70e336579f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/get_media.rs` opens by telling a reader where the media it serves comes from, and it names the wrong one of this store's two media-log entry points. The handler doc says the state `GetMedia` reads is what "the producer path writes through … put_fragment". The state module says the opposite twice: the producer path is `ingest_fragment`, and `put_fragment` is the half "which a test seeding only this plane calls". The code agrees with the state module and not with the handler: the only media-log write reached from `src/` is `ingest_fragment` (`src/service/put_media.rs:465`); nothing in `src/` calls `put_fragment` at all.

This is not a naming preference, because the two writes differ precisely on the rule the handler's whole cursor resolution is built against. `MediaLogWrite::Produced` (what `ingest_fragment` uses) inserts a fragment at its CAPTURE instant and bounds the log; `MediaLogWrite::AsGiven` (what `put_fragment` uses) appends at the END of the log and bounds nothing, and the enum's own doc calls that "a log a producer could not have written". So the handler's opening paragraph points a maintainer at an end-append, write-ordered log, while every cursor rule below it (`cursor_delivering`, `delivery_order`, `cursor_at_the_latest_chunk`, `cursor_after_fragment_number`) is written for a capture-ordered log whose index order the fragment numbers need not run with. The crate therefore states one fact two ways, and the stale statement is the first thing a reader of this operation meets.

The fix is a doc correction in `src/ops/get_media.rs` (name `ingest_fragment`, the entry point the producer path actually uses): no response byte and no existing test changes.

## Evidence

The stale statement — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:13-16:

    //! Nothing here is canned: every byte of the payload, every fragment number and
    //! timestamp, and every continuation token come from [`crate::state`], which the
    //! producer path writes through
    //! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`](crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment).

The same crate's state module, contradicting it — src/state.rs:22-32:

    //! The producer side of the media is this service's ingest plane
    //! ([`crate::service::put_media`], `POST /putMedia`), and it writes through
    //! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::ingest_fragment`] — the
    //! one entry point of a produced fragment. … 
    //! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`] is the
    //! media-log half of it, which a test seeding only this plane calls;

and again on `put_fragment` itself — src/state.rs:807-810:

    /// The write itself is this store's one media-log write, so the fragment is one chunk
    /// of the stream under one minted number exactly as an ingested one is. The ingest
    /// plane writes through [`ingest_fragment`](Self::ingest_fragment) instead, which
    /// records the same fragment on the archive read plane as well.

The code that settles it — src/service/put_media.rs:465 (the producer route's only media-log write; `grep -n "put_fragment|ingest_fragment" src/` finds no call to `put_fragment` anywhere under `src/`):

            let Some(fragment_number) = store.ingest_fragment(

Why the two are not interchangeable — src/state.rs:514-523 and 538-545:

    /// A fragment written onto the log exactly as it is given.
    ///
    /// It goes at the END of the log, where a cursor that delivered everything sits, … the
    /// writer bounds nothing and reorders nothing … That is what makes this the write a log
    /// is SEEDED by — including a log a producer could not have written
    AsGiven,
    …
            Self::Produced => fragments
                .iter()
                .rposition(|held| held.producer_timestamp <= producer_timestamp)
                .map_or(0, |last| last + 1),
            Self::AsGiven => fragments.len(),

and the rule the handler actually implements against — src/ops/get_media.rs:574-585:

    /// A session is a CONTIGUOUS run of the log to its end, and the log is held in one
    /// order only — by the instant the producer captured each fragment at
    /// ([`crate::state::MediaStream::fragments`]) — so for any OTHER property of a fragment
    /// index order and that property's order need not agree

Test coverage: unchanged by the fix. The producer path is exercised end to end by tests/all/put_media_ingest.rs and tests/all/put_media_reconnecting_producer.rs (through `ingest_fragment`), while `put_fragment` is used only by suites that seed a log directly (e.g. tests/all/get_media_published_read_rate.rs:174 `store.put_fragment(...)`), which is exactly the role src/state.rs:30-32 assigns it.

## Steps to Reproduce

1. Read services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:13-16 — the handler states the media it serves is what "the producer path writes through … put_fragment".
2. Read src/state.rs:22-32 and src/state.rs:807-810 — the state module states the producer path writes through `ingest_fragment`, and that `put_fragment` is the half "which a test seeding only this plane calls".
3. Grep the crate's sources for the two entry points (`grep -n "put_fragment\|ingest_fragment" services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src`): every hit for `put_fragment` under `src/` is a doc link; the only call site of a media-log write is `store.ingest_fragment(` at src/service/put_media.rs:465.
4. Read src/state.rs:514-523 and 538-545 — `put_fragment` writes `MediaLogWrite::AsGiven`, which appends at `fragments.len()` and bounds nothing ("a log a producer could not have written"), while `ingest_fragment` writes `MediaLogWrite::Produced`, which inserts at the capture instant and bounds the log.
5. Read src/ops/get_media.rs:574-585 — every cursor the handler resolves assumes the capture-ordered log the PRODUCED write builds, not the end-appended log the handler's own opening paragraph points at.
