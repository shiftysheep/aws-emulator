Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53globalresolver.associate-hosted-zone-refuses-an-unknown-zone-ahead-of-an-unknown-dns-view
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver.associate-hosted-zone-refuses-an-unknown-zone-ahead-of-an-unknown-dns-view|run#28|AssertionError|assert got == zone_missing, f"for a zone Route 53 does not hold, expected {zone_missing!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# Implement route53globalresolver AssociateHostedZone: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateHostedZone

## Description
`AssociateHostedZone` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/associate_hosted_zone.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `AssociateHostedZone` call, so each one unblocks only when `AssociateHostedZone` works: `route53globalresolver.associate-hosted-zone-refuses-an-unknown-zone-ahead-of-an-unknown-dns-view`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/associate_hosted_zone.rs`. Replaying the corpus, the emulator refused the `AssociateHostedZone` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_route53globalresolver_associate_hosted_zone_refuses_an_unknown_zone_ahead_of_an_unknown_dns_view.py", line 126, in run
    assert got == zone_missing, f"for a zone Route 53 does not hold, expected {zone_missing!r}, got {got!r}"
           ^^^^^^^^^^^^^^^^^^^
AssertionError: for a zone Route 53 does not hold, expected ('ResourceNotFoundException', '[GR-ERR03600] Hosted zone not found: Z00000000A1627F7161AB'), got ('NotImplemented', 'operation AssociateHostedZone is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the route53globalresolver emulator
Call AssociateHostedZone and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
