Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.issue-workload-identity-context-from-a-customer-role-session-rejected sts.trust-bundles-of-a-deleted-workload-identity-provider-rejected
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|GetTrustBundles|NotImplemented
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# Implement sts GetTrustBundles: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrustBundles

## Description
`GetTrustBundles` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/ops/get_trust_bundles.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `GetTrustBundles` call, so each one unblocks only when `GetTrustBundles` works: `sts.issue-workload-identity-context-from-a-customer-role-session-rejected`, `sts.trust-bundles-of-a-deleted-workload-identity-provider-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/ops/get_trust_bundles.rs`. Replaying the corpus, the emulator refused the `GetTrustBundles` call: File "check_sts_issue_workload_identity_context_from_a_customer_role_session_rejected.py", line 143, in run
    _until_visible(
  File "check_sts_issue_workload_identity_context_from_a_customer_role_session_rejected.py", line 48, in _until_visible
    raise AssertionError(f"{what} kept failing with {exc.response['Error']['Code']!r}") from exc
AssertionError: the new provider reaching STS kept failing with 'NotImplemented'

## Steps to Reproduce
Boot the sts emulator
Call GetTrustBundles and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
