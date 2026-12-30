Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition.start-project-version-project-arn-in-place-of-model-arn-rejected rekognition__s3.copy-project-version-naming-an-untrained-source-version-rejected-and-writes-nothing
Issue-Key: rekognition|DescribeProjectVersions|NotImplemented
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService com.amazonaws.s3#AmazonS3
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# Implement rekognition DescribeProjectVersions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeProjectVersions

## Description
`DescribeProjectVersions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/describe_project_versions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `DescribeProjectVersions` call, so each one unblocks only when `DescribeProjectVersions` works: `rekognition.start-project-version-project-arn-in-place-of-model-arn-rejected`, `rekognition__s3.copy-project-version-naming-an-untrained-source-version-rejected-and-writes-nothing`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/describe_project_versions.rs`. Replaying the corpus, the emulator refused the `DescribeProjectVersions` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DescribeProjectVersions operation: operation DescribeProjectVersions is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the rekognition emulator
Call DescribeProjectVersions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
