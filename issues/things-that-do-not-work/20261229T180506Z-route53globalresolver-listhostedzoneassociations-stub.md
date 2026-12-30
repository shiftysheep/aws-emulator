Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53globalresolver.hosted-zone-association-on-a-global-resolver-arn-rejected
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver.hosted-zone-association-on-a-global-resolver-arn-rejected|run#8|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# Implement route53globalresolver ListHostedZoneAssociations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZoneAssociations

## Description
`ListHostedZoneAssociations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/list_hosted_zone_associations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListHostedZoneAssociations` call, so each one unblocks only when `ListHostedZoneAssociations` works: `route53globalresolver.hosted-zone-association-on-a-global-resolver-arn-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/list_hosted_zone_associations.rs`. Replaying the corpus, the emulator refused the `ListHostedZoneAssociations` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_route53globalresolver_hosted_zone_association_on_a_global_resolver_arn_rejected.py", line 44, in run
    assert got == (
           ^^^^^^^^
AssertionError: listing by a DNS view ARN must reach the view lookup, got (501, 'NotImplemented', 'operation ListHostedZoneAssociations is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the route53globalresolver emulator
Call ListHostedZoneAssociations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
