Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift__iam.create-container-fleet-without-pass-role-rejected
Issue-Key: gamelift__iam.create-container-fleet-without-pass-role-rejected|run#22|AssertionError|assert got == denied, f"no PassRole grant: expected {denied!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.gamelift#GameLift com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Implement gamelift CreateContainerFleet: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContainerFleet

## Description
`CreateContainerFleet` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-gamelift-gamelift/src/ops/create_container_fleet.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateContainerFleet` call, so each one unblocks only when `CreateContainerFleet` works: `gamelift__iam.create-container-fleet-without-pass-role-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-gamelift-gamelift/src/ops/create_container_fleet.rs`. Replaying the corpus, the emulator refused the `CreateContainerFleet` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_gamelift__iam_create_container_fleet_without_pass_role_rejected.py", line 180, in run
    assert got == denied, f"no PassRole grant: expected {denied!r}, got {got!r}"
           ^^^^^^^^^^^^^
AssertionError: no PassRole grant: expected ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-glcf-100d884b9bee-c/fleets is not authorized to perform: iam:PassRole on resource: arn:aws:iam::000000000000:role/sim2real-xsvc-glcf-100d884b9bee-f because no identity-based policy allows the iam:PassRole action'), got ('NotImplemented', 'operation CreateContainerFleet is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the gamelift emulator
Call CreateContainerFleet and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
