Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__serverlessrepo.sar-change-set-missing-required-parameter-rejected
Issue-Key: cloudformation__serverlessrepo.sar-change-set-missing-required-parameter-rejected|run#13|ValueError|assert str(uuid.UUID(request_id)) == request_id, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.serverlessapplicationrepository#ServerlessApplicationRepository
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__serverlessrepo: the RequestId on a Serverless Application Repository change-set refusal is not a UUID

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCloudFormationChangeSet

## Description
Cause 1 of 1: the RequestId the emulator returns on a Serverless Application Repository CreateCloudFormationChangeSet refusal is not a well-formed UUID.
AWS: every AWS API response — refusals included — carries a ResponseMetadata.RequestId that is a canonical lower-case hyphenated UUID (8-4-4-12 hex). The identity of the value is per-run and is never a requirement; its *form* is. Here the refusal under test is CreateCloudFormationChangeSet for an application whose required parameter is missing.
Emulator: the request id it serves cannot be parsed as a UUID at all — uuid.UUID(request_id) raises ValueError('badly formed hexadecimal UUID string'), so the check errors on the response metadata before it can assert the refusal itself.
Why: a client that logs, correlates or validates request ids (and every SDK's retry/debug tooling that echoes them) gets a value that is not in AWS's form; anything that round-trips the id through a UUID type fails outright.
Fix: the request-id generation/serialisation for the serverlessrepo responses (it must mint a canonical hyphenated UUID and render it unchanged in ResponseMetadata).
Traces: the failing check id below.

## Evidence
cloudformation__serverlessrepo.sar-change-set-missing-required-parameter-rejected — Error: File "check_...py", line 123, in run: assert str(uuid.UUID(request_id)) == request_id -> File "uuid.py", line 178, in __init__: raise ValueError('badly formed hexadecimal UUID string'); ValueError: badly formed hexadecimal UUID string.

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids: call serverlessrepo CreateCloudFormationChangeSet for an application omitting a required parameter, catch the ClientError and parse response['ResponseMetadata']['RequestId'] as a UUID — it must be a canonical lower-case hyphenated UUID that round-trips unchanged.
