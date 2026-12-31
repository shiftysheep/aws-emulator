Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediatailor.channel-policy-replace-then-delete-round-trip
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor.channel-policy-replace-then-delete-round-trip|run#10|AssertionError|assert code == "NotFoundException", f"a channel with no policy answered {code}: {message!r}"
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: e835224e49e40bc62c7870b754f1f934d1bc5e83

# Implement mediatailor GetChannelPolicy: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e835224e49e40bc62c7870b754f1f934d1bc5e83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetChannelPolicy

## Description
`GetChannelPolicy` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/get_channel_policy.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetChannelPolicy` call, so each one unblocks only when `GetChannelPolicy` works: `mediatailor.channel-policy-replace-then-delete-round-trip`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-mediatailor-mediatailor/src/ops/get_channel_policy.rs`. Replaying the corpus, the emulator refused the `GetChannelPolicy` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_mediatailor_channel_policy_replace_then_delete_round_trip.py", line 94, in run
    assert code == "NotFoundException", f"a channel with no policy answered {code}: {message!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a channel with no policy answered NotImplemented: 'operation GetChannelPolicy is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the mediatailor emulator
Call GetChannelPolicy and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
