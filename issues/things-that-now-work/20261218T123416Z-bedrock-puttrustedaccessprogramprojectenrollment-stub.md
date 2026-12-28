Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.archived-project-refuses-program-enrollment-write bedrock.trusted-access-program-list-item-matches-get-for-project
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|PutTrustedAccessProgramProjectEnrollment|NotImplemented
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 32924ce52896d9498f3855ff52c14eeb38d40da3

# Implement bedrock PutTrustedAccessProgramProjectEnrollment: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `32924ce52896d9498f3855ff52c14eeb38d40da3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTrustedAccessProgramProjectEnrollment

## Description
`PutTrustedAccessProgramProjectEnrollment` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/put_trusted_access_program_project_enrollment.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `PutTrustedAccessProgramProjectEnrollment` call, so each one unblocks only when `PutTrustedAccessProgramProjectEnrollment` works: `bedrock.archived-project-refuses-program-enrollment-write`, `bedrock.trusted-access-program-list-item-matches-get-for-project`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/put_trusted_access_program_project_enrollment.rs`. Replaying the corpus, the emulator refused the `PutTrustedAccessProgramProjectEnrollment` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the PutTrustedAccessProgramProjectEnrollment operation: operation PutTrustedAccessProgramProjectEnrollment is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock emulator
Call PutTrustedAccessProgramProjectEnrollment and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
