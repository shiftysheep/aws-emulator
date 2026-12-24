Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: macie2.disassociate-member-refused-while-macie-off
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2.disassociate-member-refused-while-macie-off|run#9|AssertionError|assert got == want, f"DisassociateMember with a 10-digit id answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Trace-Services: com.amazonaws.macie2#Macie2
Issue-Commit: 17abef2c4f9a23bf79a736481d3bada2bceb5e12

# Implement macie2 DisassociateMember: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `17abef2c4f9a23bf79a736481d3bada2bceb5e12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateMember

## Description
`DisassociateMember` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-macie2-macie2/src/ops/disassociate_member.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DisassociateMember` call, so each one unblocks only when `DisassociateMember` works: `macie2.disassociate-member-refused-while-macie-off`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-macie2-macie2/src/ops/disassociate_member.rs`. Replaying the corpus, the emulator refused the `DisassociateMember` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_macie2_disassociate_member_refused_while_macie_off.py", line 51, in run
    assert got == want, f"DisassociateMember with a 10-digit id answered {got!r}, expected {want!r}"
           ^^^^^^^^^^^
AssertionError: DisassociateMember with a 10-digit id answered (501, 'NotImplemented', 'operation DisassociateMember is scaffolded but not implemented in this emulator'), expected (400, 'ValidationException', "1 validation error detected: Value '1234567890' at 'accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}")

## Steps to Reproduce
Boot the macie2 emulator
Call DisassociateMember and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
