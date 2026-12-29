Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: d2f0057f92ee40ae3af9a3a10c29cb3741ebf5f1

# refusal_message.rs's header says each sentence constant is "the sentence its own shape documents", while CONFLICT_MESSAGE states the opposite about itself

_Filed: 2026-12-28T19:49:43Z_
_Operation: StartDomainExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `d2f0057f92ee40ae3af9a3a10c29cb3741ebf5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/refusal_message.rs` is this crate's one home for the sentences it refuses a request with, and its module header states the rule each constant below it is written under. For the third class of refusal — "an error with neither" a parameter nor a resource — the header says the sentence is "the sentence its own shape documents (the constants below, each with the `smithy_query` that reads it)". Two of the three constants under it satisfy that rule and carry the promised citation (`INVALID_NEXT_TOKEN_MESSAGE`, `EXPORTS_LIMIT_MESSAGE`). The third, `CONFLICT_MESSAGE` — the `message` of the only `ConflictException` this service raises, from `StartDomainExport`'s reused-`clientToken` path — states the exact opposite about itself in its own doc: that the error shape's documentation "describes the error class rather than the sentence the service states for an occurrence of it", and it carries no `smithy_query` citation at all because its text is not read off the model.

So the one statement of how this module's sentences are sourced covers two of its three constants, and the clause "each with the `smithy_query` that reads it" is false for the third by that constant's own admission. Nothing on the wire changes — `StartDomainExport` keeps answering the same sentence — but the header is the only place a reader learns where a new refusal sentence must come from, and as written it would send them to a shape doc that the crate itself records as not being the sentence.

## Evidence

The header's rule, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/refusal_message.rs:18-21:

    //! * an error with neither — a forged pagination token, a conflicting idempotency
    //!   token, a start past the export quota — carries the sentence the service publishes
    //!   for it, which is the sentence its own shape documents (the constants below, each
    //!   with the `smithy_query` that reads it).

The two constants that keep it, refusal_message.rs:104-107 and :120-123:

    /// The `message` every `InvalidNextTokenException` this service raises carries —
    /// source: `smithy_query(query="shape",shape="InvalidNextTokenException")` → doc "The
    /// specified next token is not valid."

    /// The `message` every `NumberExportsLimitExceeded` this service raises carries —
    /// source: `smithy_query(query="shape",shape="NumberExportsLimitExceeded")` → doc
    /// "Cannot start export as export quota limit was exceeded" (no final stop, as the
    /// model writes it).

The third, which says the opposite of the header and carries no citation, refusal_message.rs:109-118:

    /// The `message` the `ConflictException` this service raises carries: the sentence AWS
    /// words an IDEMPOTENCY-TOKEN mismatch with, which is the one conflict this service's
    /// operations can report — a `clientToken` reused inside its window with parameters that
    /// changed — and the wording this operation's recorded behaviour answers it with.
    ///
    /// Fixed text with no variable part: the `clientToken` the conflict is about came from the
    /// caller, so it is stated without it. The error SHAPE's documentation ("Indicates a
    /// conflict with one or more parameters of the request.") describes the error class rather
    /// than the sentence the service states for an occurrence of it.
    pub const CONFLICT_MESSAGE: &str = "Idempotent request failed due to parameter mismatch.";

The constant is reached from exactly one place, services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:317-323:

                audit(ctx, "refused-conflict", Some(&existing.export_arn));
                return Err(StartDomainExportErrorModeled::ConflictException(
                    ConflictException {
                        message: crate::state::refusal_message::CONFLICT_MESSAGE.to_string(),
                    },
                )

Test coverage: the sentence itself is pinned end-to-end by `tests/all/refusal_message_wording.rs:486` ("RULE 2 for `ConflictException`: a `clientToken` reused inside its window with ..."), which asserts the message text; no test asserts where the text was sourced from, so the header clause can disagree with the constant under it without a test failing.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/refusal_message.rs and read the third bullet of the module header (lines 18-21): the "error with neither" sentences are "the constants below, each with the `smithy_query` that reads it".
2. Read the three constants that bullet enumerates: INVALID_NEXT_TOKEN_MESSAGE (:104-107) and EXPORTS_LIMIT_MESSAGE (:120-127) each carry the promised `smithy_query` source line; CONFLICT_MESSAGE (:109-118) carries none.
3. Read CONFLICT_MESSAGE's own doc (:115-117): it records that the error SHAPE's documentation "describes the error class rather than the sentence the service states for an occurrence of it" — the direct negation of the header's rule for this constant.
4. Confirm the constant is the one ConflictException sentence on the wire: src/ops/start_domain_export.rs:317-323, reached by a same-`clientToken` repeat with changed parameters.
5. Run `cargo test -p service-com-amazonaws-simpledbv2-simpledbv2 --test all`: the sentence assertions pass (tests/all/refusal_message_wording.rs:486 onwards); nothing asserts the sourcing rule the header states, so the contradiction is invisible at test time.
