Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-insights.create-log-pattern-backreference-rejected application-insights.list-log-patterns-next-token-pages-every-pattern-once application-insights.update-log-pattern-non-dfa-pattern-rejected application-insights.update-log-pattern-rank-above-limit-rejected
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: application-insights|CreateLogPattern|NotImplemented
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# Implement application-insights CreateLogPattern: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLogPattern

## Description
`CreateLogPattern` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/ops/create_log_pattern.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `CreateLogPattern` call, so each one unblocks only when `CreateLogPattern` works: `application-insights.create-log-pattern-backreference-rejected`, `application-insights.list-log-patterns-next-token-pages-every-pattern-once`, `application-insights.update-log-pattern-non-dfa-pattern-rejected`, `application-insights.update-log-pattern-rank-above-limit-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/src/ops/create_log_pattern.rs`. Replaying the corpus, the emulator refused the `CreateLogPattern` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateLogPattern operation: operation CreateLogPattern is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the application-insights emulator
Call CreateLogPattern and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
