Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize.metric-attribution-caller-without-pass-role-denied iam__personalize.metric-attribution-pass-role-scoped-to-another-service-denied
Issue-Key: personalize|ListMetricAttributions|NotImplemented
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize ListMetricAttributions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMetricAttributions

## Description
`ListMetricAttributions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ListMetricAttributions` call, so each one unblocks only when `ListMetricAttributions` works: `iam__personalize.metric-attribution-caller-without-pass-role-denied`, `iam__personalize.metric-attribution-pass-role-scoped-to-another-service-denied`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions.rs`. Replaying the corpus, the emulator refused the `ListMetricAttributions` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListMetricAttributions operation: operation ListMetricAttributions is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the personalize emulator
Call ListMetricAttributions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
