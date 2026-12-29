Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# The primary GetMedia suite still states the superseded framing and cursor rules: "each chunk followed by the Tags element" and a token "that resumes immediately after it"

_Filed: 2026-12-28T20:48:15Z_
_Operation: GetMedia | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/get_media.rs` is this crate's primary end-to-end suite for `GetMedia`, and the "rule under test" its module header states is the one the handler and two sibling suites have since replaced, on two separate points:

1. WHERE the chunk framing sits. The header says the payload is "each chunk followed by the Matroska `Tags` element". The handler states the opposite rule in its own words — the element "belongs INSIDE that chunk's own Segment, in front of the media it describes: the payload's chunks 'include' these tags rather than being followed by them" — and that is what it emits (`carried_into_segment` / `at_insertion_point`). The same file contradicts its own header 310 lines lower, where `split_payload`'s doc states the current rule (inside the Segment, in front of the media; "followed by the element" only for stored bytes that are no Matroska document at all), and `tests/all/get_media_chunk_tag_placement.rs` states it as the rule it exists to pin.

2. WHERE a chunk's continuation token resumes. The header says the element carries "the continuation token that resumes immediately after it". The handler states that a token names "the LOWEST log position still to deliver after it", which is only "immediately after" the chunk when the delivered order is the log's own; `tests/all/get_media_cursor_across_an_out_of_order_ingest.rs` exists precisely to pin the lowest-position rule.

The same residue sits on `tags_of` in `tests/all/put_media_ingest.rs`, whose doc still calls the element "the framing element the response adds after each chunk" (the helper itself scans the whole payload for the `Tags` id, so it keeps passing either way).

Nothing in the served response is wrong: the defect is that the crate now states one rule two ways, and the stale statement is the one on the suite a reader reaches first for this operation — so the next change to the framing or the cursor can be "justified" by a header that describes behaviour the handler deliberately stopped having. (The earlier, now-fixed framing issue quoted this very suite's then-current oracle doc, "every chunk is its stored bytes followed by exactly one `Tags` element"; the helper doc was rewritten when the placement changed, the module header was not.)

## Evidence

The stale statement — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/tests/all/get_media.rs:6-11:

    //! The rule under test: `GetMedia` answers the contiguous run of PERSISTED fragments
    //! that begins at the position its `StartSelector` names, in fragment order, each
    //! chunk followed by the Matroska `Tags` element carrying that chunk's
    //! `AWS_KINESISVIDEO_*` metadata and the continuation token that resumes immediately
    //! after it.

The handler's own rule for (1) — src/ops/get_media.rs:737-740:

    // `Tags` is a LEVEL-1 Matroska element — a child of the Segment — and the values it
    // carries describe the chunk they were written for, so the element belongs INSIDE that
    // chunk's own Segment, in front of the media it describes: the payload's chunks
    // "include" these tags rather than being followed by them.

and what it emits — src/ops/get_media.rs:957-959, 1027-1032:

    /// Write one emitted chunk into `payload` as this operation frames it: the stored chunk
    /// with its own `Tags` element carried INTO the Segment its media sits in, in front of
    /// that media.
    …
    /// Where the framing is carried in: the first element of the Segment that is media, or
    /// the one that closes the Segment for a chunk carrying no media at all.
    ///
    /// In FRONT of the media it describes…

The SAME test file, contradicting its own header — tests/all/get_media.rs:323-328:

    /// WHERE that element sits is the stored bytes' own business, because `Tags` is a level-1
    /// Matroska element — a child of the Segment: a chunk the ingest plane stored as a
    /// Matroska document carries it INSIDE that chunk's Segment, in front of the media it
    /// describes, with every other element the document held still there and in order
    /// ([`framed_document`]); stored bytes that are no document at all have no tree to carry
    /// it in and are served verbatim, followed by the element.

and the suite that pins that rule — tests/all/get_media_chunk_tag_placement.rs:8-11:

    //! > The chunks a `GetMedia` payload carries INCLUDE their `AWS_KINESISVIDEO_*` metadata:
    //! > `Tags` is a level-1 Matroska element — a child of the Segment — so the element
    //! > carrying a chunk's metadata is written inside THAT chunk's own Segment, in front of
    //! > the media it describes, with everything the producer wrote still in it, unchanged.

The handler's own rule for (2) — src/ops/get_media.rs:1551-1557:

    // calls deliver every chunk of the stream between them. A cursor names ONE position
    // in the log, and the chunks a session has left can sit either side of the ones it
    // already delivered once the two orders disagree, so the token a chunk carries names
    // the LOWEST log position still to deliver after it: everything the session had left
    // is then delivered by the read that resumes there, at the cost of repeating a chunk
    // that sits behind it in the log

and the suite that pins it — tests/all/get_media_cursor_across_an_out_of_order_ingest.rs:7-11:

    //! > A continuation token is a resumption cursor over ONE stream's fragment log, so it names
    //! > the LOWEST position in that log among the fragments the session it resumes has not been
    //! > handed: the read presenting it delivers every one of those fragments … and
    //! > skips none of them, at the cost of repeating a chunk that sits between them in the log

The same residue elsewhere — tests/all/put_media_ingest.rs:2009-2011:

    /// The `AWS_KINESISVIDEO_*` tag sets a `GetMedia` payload carries, one per delivered
    /// chunk, found by scanning for the framing element the response adds after each chunk.
    fn tags_of(payload: &[u8]) -> Vec<Vec<(String, String)>> {

Test coverage: the current rules are covered — `get_media_chunk_tag_placement.rs` (placement, read back through the maintained Matroska reader) and `get_media_cursor_across_an_out_of_order_ingest.rs` (lowest-position cursor) — and `tests/all/get_media.rs` itself still passes, because its assertions go through `split_payload`/`framed_document`, whose docs state the current placement. Only the module header and the `put_media_ingest.rs` helper doc are stale, so correcting the prose changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/tests/all/get_media.rs:6-11 — the suite's stated rule: "each chunk followed by the Matroska `Tags` element … and the continuation token that resumes immediately after it".
2. Read src/ops/get_media.rs:737-740 and 957-959 — the handler states and implements the opposite placement: the element is carried INSIDE the chunk's own Segment, in front of its media, "rather than being followed by them".
3. Read tests/all/get_media.rs:323-328 — the same file's own helper doc states the current placement, contradicting its header.
4. Read tests/all/get_media_chunk_tag_placement.rs:8-11 — the sibling suite states the inside-the-Segment rule as the rule under test.
5. Read src/ops/get_media.rs:1551-1557 and tests/all/get_media_cursor_across_an_out_of_order_ingest.rs:7-11 — a chunk's token resumes at the LOWEST log position still to deliver, not "immediately after" the chunk, whenever the delivered (fragment-number) order and the log's capture order disagree.
6. Read tests/all/put_media_ingest.rs:2009-2011 — the same superseded wording describes the framing as what "the response adds after each chunk".
