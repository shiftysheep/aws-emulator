Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mailmanager.update-ingress-point-outside-traffic-policy-arn-condition-denied mailmanager.open-ingress-point-tls-policy-switches-between-required-and-optional
Issue-Key: iam__mailmanager.update-ingress-point-outside-traffic-policy-arn-condition-denied|run#18|AssertionError|assert control == not_found, f"the granted traffic policy was answered {control!r}"
Issue-Key: mailmanager|UpdateIngressPoint|NotImplemented
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: 5070f17343c0da6f5f189cdd6634554ea7fca3f2

# Implement mailmanager UpdateIngressPoint: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5070f17343c0da6f5f189cdd6634554ea7fca3f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateIngressPoint

## Description
`UpdateIngressPoint` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/update_ingress_point.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `UpdateIngressPoint` call, so each one unblocks only when `UpdateIngressPoint` works: `iam__mailmanager.update-ingress-point-outside-traffic-policy-arn-condition-denied`, `mailmanager.open-ingress-point-tls-policy-switches-between-required-and-optional`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/update_ingress_point.rs`. Replaying the corpus, the emulator refused the `UpdateIngressPoint` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_iam__mailmanager_update_ingress_point_outside_traffic_policy_arn_condition_denied.py", line 143, in run
    assert control == not_found, f"the granted traffic policy was answered {control!r}"
           ^^^^^^^^^^^^^^^^^^^^
AssertionError: the granted traffic policy was answered ('NotImplemented', 'operation UpdateIngressPoint is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the mailmanager emulator
Call UpdateIngressPoint and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
