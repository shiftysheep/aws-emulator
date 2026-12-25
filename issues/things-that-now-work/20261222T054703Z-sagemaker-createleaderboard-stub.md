Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.add-candidate-again-replaces-labels-and-keeps-display-name sagemaker.add-candidate-for-same-model-and-criteria-extends-one-candidate sagemaker.delete-candidate-discards-its-evaluation-history sagemaker.get-candidate-through-another-leaderboard-rejected sagemaker.list-candidates-metric-ranking-follows-each-candidates-latest-run sagemaker.list-candidates-next-token-walks-each-candidate-once
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateLeaderboard|NotImplemented
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7e822343557bebcb4d5954bcd521bd4e68226dfd

# Implement sagemaker CreateLeaderboard: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7e822343557bebcb4d5954bcd521bd4e68226dfd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLeaderboard

## Description
`CreateLeaderboard` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_leaderboard.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

6 recorded unit(s) fail on their `CreateLeaderboard` call, so each one unblocks only when `CreateLeaderboard` works: `sagemaker.add-candidate-again-replaces-labels-and-keeps-display-name`, `sagemaker.add-candidate-for-same-model-and-criteria-extends-one-candidate`, `sagemaker.delete-candidate-discards-its-evaluation-history`, `sagemaker.get-candidate-through-another-leaderboard-rejected`, `sagemaker.list-candidates-metric-ranking-follows-each-candidates-latest-run`, `sagemaker.list-candidates-next-token-walks-each-candidate-once`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_leaderboard.rs`. Replaying the corpus, the emulator refused the `CreateLeaderboard` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateLeaderboard operation: operation CreateLeaderboard is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the sagemaker emulator
Call CreateLeaderboard and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
