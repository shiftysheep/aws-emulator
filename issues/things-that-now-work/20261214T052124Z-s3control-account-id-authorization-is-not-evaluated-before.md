Issue-Source: trace-sweep-divergence
Issue-Trace: s3c-account-id-host-prefix-is-authorized-before-the-request
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3c-account-id-host-prefix-is-authorized-before-the-request s3control-batch-job-create-accepts-an-unresolvable-role s3control-batch-job-terminal-state-refuses-status-change-not-tagging
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|GetAccessPoint|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|GetAccessPoint|4xx->2xx|status
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.AccountId
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|GetAccessPoint|4xx->4xx|status
Issue-Key: s3control|ListAccessPoints|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|ListAccessPoints|4xx->2xx|status
Issue-Key: s3control|DescribeJob|2xx->2xx|$.DescribeJobResult.Job.ProgressSummary.TotalNumberOfTasks
Issue-Related: 20261029T192817Z-s3control-batch-operations-jobs-never-settle-and-refuse.md
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# s3control: account-id authorization is not evaluated before the request, and a batch job with an unassumable role never settles (4 causes)

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
4 net-new root causes on the s3control surface from wire corpus simparity-wire-aws-v1. Causes 1-3 are one family: the account-id an s3control request carries ({AccountId}. host prefix / x-amz-account-id header) is never authorized, so account-scoped reads that AWS denies outright are served, or are answered from resource lookup instead of from authorization. Cause 4 is the Batch Operations job state machine: a job created with a role that cannot be assumed never reaches a terminal status. Note these steps DO reach the emulator, so they are not instances of the open 'the {AccountId}. host prefix is unserved' family (e.g. 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md): the emulator answered them, it answered them wrongly. Cause 4 is the same fault the open issue 20261029T192817Z-s3control-batch-operations-jobs-never-settle-and-refuse.md describes as its cause 2, but that issue's replay pointer binds only s3c-batch-job-client-request-token-is-bound-to-the-request#task#6; the cluster below is not covered by it and still diverges.

--- Cause 1 of 4: an unauthorized account-id is not refused, the access point is returned instead ---
AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820) GetAccessPoint: AccountId is @required, @hostLabel with endpoint hostPrefix '{AccountId}.', bound to httpHeader 'x-amz-account-id', pattern ^\d{12}$; GetAccessPoint models no operation errors, so the refusal is the service-common one. Recorded behavior for the wire shape: when the account-id the request carries is not authorized for the caller, the request is refused BEFORE it is processed with HTTP 403 and an XML ErrorResponse whose Error has Code 'AccessDenied' and Message 'Access Denied' (both fixed text), plus an AccountId element echoing the account-id from the request, and RequestId/HostId on the envelope (per-run values, not requirements).
Emulator: answers HTTP 200 with the GetAccessPoint result and no ErrorResponse at all.
Why: a caller that is not authorized for that account reads another account's access-point configuration; any client or test that asserts cross-account isolation on S3 Control passes against the emulator and fails against AWS.
Fix: an authorization check on the resolved account-id in the s3control request-dispatch path, ahead of every account-scoped handler (it must run before resource resolution - see cause 2).
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#4.

--- Cause 2 of 4: the unauthorized account-id is answered from resource lookup, so a 404 NoSuchAccessPoint leaks existence ---
AWS: same Smithy binding as cause 1; the fixture name states the invariant - the account-id host prefix is authorized BEFORE the request. Recorded behavior: for a name that does not exist under the unauthorized account-id the answer is still HTTP 403, Code 'AccessDenied', Message 'Access Denied' (fixed text) with the request's AccountId echoed; existence is never consulted.
Emulator: answers HTTP 404 with Code 'NoSuchAccessPoint' and Message 'The specified accesspoint does not exist', and omits the Error/AccountId element entirely.
Why: the emulator orders resource lookup ahead of authorization, so the response distinguishes 'exists' from 'does not exist' for an account the caller may not touch - an existence oracle AWS deliberately does not give - and a client branching on AccessDenied vs NoSuchAccessPoint takes the wrong branch (retry/create instead of credentials failure).
Fix: the same dispatch-path authorization gate as cause 1, ordered ahead of the GetAccessPoint handler's state lookup; the NoSuchAccessPoint error itself also omits the AccountId member that the s3control error envelope carries.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#5.

--- Cause 3 of 4: ListAccessPoints under an unauthorized account-id returns the listing ---
AWS: Smithy ListAccessPoints: AccountId @required, @hostLabel, hostPrefix '{AccountId}.', httpHeader 'x-amz-account-id', pattern ^\d{12}$; no modeled operation errors. Recorded behavior: the enumeration is refused with HTTP 403, Error Code 'AccessDenied', Message 'Access Denied' (fixed text) and the request's AccountId echoed, plus RequestId/HostId.
Emulator: answers HTTP 200 with the access-point list and no ErrorResponse.
Why: an unauthorized caller enumerates the access points of an account it has no rights to; the authorization gap is not confined to a single read - it applies to every account-scoped listing.
Fix: the same account-id authorization gate in the s3control dispatch path, covering the list operations, not only per-resource reads.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#8.

--- Cause 4 of 4: a job created with an unassumable role stays Suspended forever instead of settling to Failed ---
AWS: Smithy CreateJob: RoleArn @required with pattern ^arn:[^:]+:iam::\d{12}:role/, ConfirmationRequired boolean; DescribeJob returns a JobDescriptor and models BadRequestException/NotFoundException/TooManyRequestsException/InternalServiceException. Recorded behavior only for the settlement: CreateJob accepts a role that cannot be assumed, and the job then reaches a TERMINAL state - DescribeJob reports Job.Status 'Failed', a TerminationDate, and a FailureReasons member with FailureCode 'AccessDenied' and a FailureReason of the form 'Could not assume the IAM role: <RoleArn from the request>, Please ensure that a trust policy is attached to the role that allows batchoperations.s3.amazonaws.com to assume the role' - the sentence is fixed text, only the role ARN is taken from the request.
Emulator: DescribeJob reports Job.Status 'Suspended' indefinitely, FailureReasons serialized as empty, and no TerminationDate; the fixture's poll is capped at 180s without ever observing a terminal status. (The same poll also shows ProgressSummary.TotalNumberOfTasks '1' where the recording has '0'.)
Why: any client that waits for a Batch Operations job to settle waits forever, and the single most common Batch Operations failure - a job role without the batchoperations.s3.amazonaws.com trust policy - is never surfaced, so no remediation path is ever exercised.
Fix: the Batch Operations job execution/state machine in the s3control crate - advance a created job out of Suspended and fail it with the AccessDenied FailureReason when its role cannot be assumed, setting TerminationDate.
Traces: s3control-batch-job-create-accepts-an-unresolvable-role#task#4 (2 steps in cluster, also s3control-batch-job-terminal-state-refuses-status-change-not-tagging#task#6).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator (emulator_up=true, 380 steps, 26 mismatched, score 93.2%):
- Cause 1 - GetAccessPoint, s3c-account-id-host-prefix-is-authorized-before-the-request#task#4: `status: expected 403, got 200`; `$.ErrorResponse: missing (expected {'Error': {'Code': 'AccessDenied', 'Message': 'Access Denied', 'AccountId': '000000000000'}, ...}, got None)`.
- Cause 2 - GetAccessPoint, same fixture #task#5: `status: expected 403, got 404`; `$.ErrorResponse.Error.Code: value_mismatch (expected 'AccessDenied', got 'NoSuchAccessPoint')`; `$.ErrorResponse.Error.Message: value_mismatch (expected 'Access Denied', got 'The specified accesspoint does not exist')`; `$.ErrorResponse.Error.AccountId: missing`.
- Cause 3 - ListAccessPoints, same fixture #task#8: `status: expected 403, got 200`; `$.ErrorResponse: missing (expected Error.Code 'AccessDenied' / Error.Message 'Access Denied' / Error.AccountId)`.
- Cause 4 - DescribeJob, s3control-batch-job-create-accepts-an-unresolvable-role#task#4 (cluster of 2, also s3control-batch-job-terminal-state-refuses-status-change-not-tagging#task#6): `$: poll capped at 180s` - expected Job.Status 'Failed' with FailureReasons {FailureCode 'AccessDenied', FailureReason 'Could not assume the IAM role: <role arn>, Please ensure that a trust policy is attached to the role that allows batchoperations.s3.amazonaws.com to assume the role'} and a TerminationDate; got Job.Status 'Suspended', `FailureReasons: ''`, no TerminationDate, ProgressSummary.TotalNumberOfTasks '1' vs expected '0'.
RequestId/HostId and the generated job id / CreationTime in these recordings are per-run values and are not asserted as requirements.

## Steps to Reproduce
1. Replay s3c-account-id-host-prefix-is-authorized-before-the-request#task#4: issue GetAccessPoint for an existing access point under an account-id the caller is not authorized for (AccountId in the {AccountId}. host prefix / x-amz-account-id header) - the emulator answers 200 with the access point instead of 403 AccessDenied / 'Access Denied'.
2. Same fixture #task#5: repeat for an access-point name that does not exist under that account-id - the emulator answers 404 NoSuchAccessPoint / 'The specified accesspoint does not exist' instead of 403 AccessDenied, revealing non-existence to an unauthorized caller.
3. Same fixture #task#8: issue ListAccessPoints under that account-id - the emulator answers 200 with the listing instead of 403 AccessDenied.
4. Replay s3control-batch-job-create-accepts-an-unresolvable-role#task#4: CreateJob with RoleArn naming a role that cannot be assumed, then poll DescribeJob - the job stays Status 'Suspended' with empty FailureReasons and no TerminationDate past the 180s poll cap, instead of settling to Status 'Failed' with the AccessDenied / 'Could not assume the IAM role: ...' FailureReason.
