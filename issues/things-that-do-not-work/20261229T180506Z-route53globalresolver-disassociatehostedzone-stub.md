Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53globalresolver.disassociate-hosted-zone-refuses-a-missing-dns-view-and-a-non-view-arn
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver.disassociate-hosted-zone-refuses-a-missing-dns-view-and-a-non-view-arn|run#19|AssertionError|assert got == view_refusal, f"for a zone Route 53 does not hold, expected {view_refusal!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# Implement route53globalresolver DisassociateHostedZone: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateHostedZone

## Description
`DisassociateHostedZone` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/disassociate_hosted_zone.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DisassociateHostedZone` call, so each one unblocks only when `DisassociateHostedZone` works: `route53globalresolver.disassociate-hosted-zone-refuses-a-missing-dns-view-and-a-non-view-arn`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/disassociate_hosted_zone.rs`. Replaying the corpus, the emulator refused the `DisassociateHostedZone` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_route53globalresolver_disassociate_hosted_zone_refuses_a_missing_dns_view_and_a_non_view_arn.py", line 85, in run
    assert got == view_refusal, f"for a zone Route 53 does not hold, expected {view_refusal!r}, got {got!r}"
           ^^^^^^^^^^^^^^^^^^^
AssertionError: for a zone Route 53 does not hold, expected ('ValidationException', '[GR-ERR03400] Unable to disassociate hosted zone. Please verify the resource ARN and your permissions.'), got ('NotImplemented', 'operation DisassociateHostedZone is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the route53globalresolver emulator
Call DisassociateHostedZone and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
