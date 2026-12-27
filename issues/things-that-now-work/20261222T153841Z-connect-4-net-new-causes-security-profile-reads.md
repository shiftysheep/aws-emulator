Issue-Source: trace-sweep-divergence
Issue-Trace: connect-security-profile-ai-agent-association-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-security-profile-ai-agent-association-lifecycle connect-start-contact-media-processing-unresolved-type-by-identifier-form connect-test-case-execution-client-token-and-unknown-instance connect-test-case-execution-unknown-instance connect-test-case-execution-unknown-instance-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|DescribeSecurityProfile|2xx->2xx|$.SecurityProfile.GranularAccessControlConfiguration
Issue-Key: connect|DescribeSecurityProfile|4xx->2xx|$.Message
Issue-Key: connect|DescribeSecurityProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribeSecurityProfile|4xx->2xx|status
Issue-Key: connect|StartContactMediaProcessing|4xx->4xx|$.Message
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|status
Issue-Related: 20261220T114343Z-connect-getcurrentmetricdata-and-starttestcaseexecution-input-validation-refusals-are.md
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 31219f61c5570307a9cfecbb2b97720c268fd258

# connect: 4 net-new causes — security-profile reads and refusals diverge on body, status and wording

> _Note: this issue was identified against the code base at commit `31219f61c5570307a9cfecbb2b97720c268fd258`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityProfile

## Description
Four net-new wire root causes in the Amazon Connect emulator, replayed from the simparity-wire-aws-v1 corpus. Cause 1 of 4 through Cause 4 of 4 are listed below and EACH must be closed before submitting — they are four distinct defects that happen to share this service, not one. None of them is covered by an open issue: 20261220T114343Z-connect-getcurrentmetricdata-and-starttestcaseexecution-input-validation-refusals-are.md discusses StartTestCaseExecution in prose, but its replay pointer names only bare fixture ids with no step, so Cause 4's step is not bound by it and a fixer working that issue never re-replays it; 20261214T130138Z-connect-the-prompt-not-found-refusal-carries-the.md owns the Prompt not-found wording only, not the security-profile or contact-media-processing refusals below.

Cause 1 of 4: DescribeSecurityProfile omits SecurityProfile.GranularAccessControlConfiguration from a successful read.
AWS: Smithy: DescribeSecurityProfile is GET /security-profiles/{InstanceId}/{SecurityProfileId}, output SecurityProfile targets com.amazonaws.connect#SecurityProfile, whose member GranularAccessControlConfiguration targets com.amazonaws.connect#GranularAccessControlConfiguration ("The granular access control configuration for the security profile, including data table permissions"). Recorded behavior only for the server-applied default: AWS answers HTTP 200 and ALWAYS materialises this member on a profile that has granular access control, with the sub-structures the service defaults rather than leaving the member absent — the recording shows the data-classification sub-structure present and carrying an empty allowed-classification list, with the data-table and tags sub-structures null. The requirement is that the member is present and reflects the profile's configured/defaulted granular access control; the particular ids and the empty list in one recording are that run's values, not the requirement.
Emulator: answers HTTP 200 but the member is entirely absent — replay reports "$.SecurityProfile.GranularAccessControlConfiguration: missing (expected {'DataClassificationAccessControlConfiguration': {'AllowedDataClassifications': []}, 'DataTableAccessControlConfiguration': None, 'TagsAccessControlConfiguration': None}, got None)".
Why: a client that reads a security profile to inspect or round-trip its granular access control (for example, read-modify-write through UpdateSecurityProfile, or an IaC provider diffing current against desired state) sees the member as unset, concludes granular access control is not configured, and either drops the configuration on the next write or reports a spurious drift. Nothing in the response distinguishes "not configured" from "the emulator does not serve this member".
Fix: the DescribeSecurityProfile handler's response projection / serializer for the SecurityProfile shape, plus the state that should hold the profile's granular-access-control configuration and its service-applied defaults at create/update time.
Traces: connect-security-profile-ai-agent-association-lifecycle#task#7 (representative of this issue).

Cause 2 of 4: DescribeSecurityProfile answers 200 for a security profile that no longer exists, instead of 404 ResourceNotFoundException.
AWS: Smithy: DescribeSecurityProfile models ResourceNotFoundException (client, httpError 404). After the profile has been deleted (or for an id that was never created in that instance), AWS refuses the read with HTTP 404, x-amzn-errortype: ResourceNotFoundException, and a message whose fixed frame is "Security Profile '<securityProfileId>' was not found in instance '<instanceId>'." — the two quoted ids are variable parts taken from the request URI, the rest of the sentence including the quoting and the trailing period is fixed text.
Emulator: answers HTTP 200 with a security-profile body and no error at all — replay reports "status: expected 404, got 200", "$.Message: missing", "$headers.x-amzn-errortype: missing". The deletion is not reflected in the read path, so a removed profile stays readable.
Why: this is a correctness failure, not just a wording one. A caller that deletes a security profile and then polls DescribeSecurityProfile to confirm removal never observes removal and loops or reports success incorrectly; a caller that treats a successful read as "this profile exists, I may attach it" proceeds against a deleted resource. Error-class branching (404 -> recreate, 200 -> reuse) inverts relative to AWS.
Fix: DescribeSecurityProfile's handler and the security-profile state — the delete must remove the profile (or mark it unreadable) from the store the read consults, and the read must raise ResourceNotFoundException with the message above when the (instance, profile) pair does not resolve.
Traces: connect-security-profile-ai-agent-association-lifecycle#task#17.

Cause 3 of 4: StartContactMediaProcessing's not-found refusal names the request MEMBER instead of the unresolved resource TYPE.
AWS: Smithy: StartContactMediaProcessing is POST /contact/start-contact-media-processing with input members InstanceId (@length 1..100), ContactId (@length 1..256), ProcessorArn and FailureMode, and models ResourceNotFoundException (client, httpError 404). Recorded behavior only for the message: AWS answers HTTP 404 with a message whose fixed frame is "Resource not found of Type: <TYPE>", where <TYPE> is the service's resource type token for the thing that failed to resolve — for an unresolved contact that token is CONTACT. The fixed text is "Resource not found of Type: "; the variable part is the resource-type token, chosen from the lookup that actually failed, not from the name of the request member that carried the identifier.
Emulator: answers HTTP 404 but with "Resource not found of Type: InstanceId" — it substitutes the input member name ('InstanceId') and, in this scenario, attributes the failure to the wrong lookup entirely. Replay reports "$.Message: value_mismatch (expected 'Resource not found of Type: CONTACT', got 'Resource not found of Type: InstanceId')".
Why: the message is the only thing in the refusal that says WHAT was not found, so a client (or an operator reading logs) is pointed at the Connect instance when the contact is what did not resolve. Callers that parse the type token to decide a remediation path — re-resolve the contact vs. re-check the instance id — take the wrong branch, and retries against a perfectly valid instance never succeed.
Fix: the StartContactMediaProcessing handler's not-found path — emit the resource-type token for the lookup that failed, from the shared resource-type vocabulary, rather than interpolating the input member name.
Traces: connect-start-contact-media-processing-unresolved-type-by-identifier-form#task#6.

Cause 4 of 4: StartTestCaseExecution resolves the instance before validating its input, so a request that is both malformed and names an unknown instance is refused 404 instead of 400.
AWS: Smithy: StartTestCaseExecution is PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution; it models InvalidParameterException and InvalidRequestException (client, httpError 400) as well as ResourceNotFoundException (client, httpError 404), and ClientToken targets com.amazonaws.connect#ClientToken (@length 0..500, @idempotencyToken). Recorded behavior only for the precedence and the effective bound: AWS validates the request shape BEFORE any resource lookup, so an empty ClientToken is refused with HTTP 400 and the SDK validation-framework message even when the InstanceId in the URI does not exist. The message's fixed frame is "<n> validation errors detected: Value at '<memberName>' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; its variable parts are the error count, the wire member name ('clientToken'), the enforced minimum (1) and the enforced pattern ([\\S\\s]+).
Emulator: answers HTTP 404 with header x-amzn-errortype: ResourceNotFoundException and message "The specified resource was not found." — the instance lookup runs first and input validation is never reached, so the 400 refusal is unreachable for any malformed request whose instance is unknown. Replay reports "status: expected 400, got 404" plus the message and errortype mismatches.
Why: a client that distinguishes "I sent a bad request" (400, do not retry, fix the call) from "that instance does not exist" (404, a provisioning/permissions problem) is told the wrong thing and chases the wrong fault; SDK retry policies and test suites keyed on the error class behave differently than against AWS. The response also never names clientToken, so the caller never learns which member was rejected.
Fix: the StartTestCaseExecution handler's ordering — run request/member validation (ClientToken length and pattern) before instance resolution, as the sibling Connect operations do, and emit the 400 validation error.
Traces: connect-test-case-execution-client-token-and-unknown-instance#task#1 (cluster representative), also connect-test-case-execution-unknown-instance#task#2 and connect-test-case-execution-unknown-instance-refusals#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 558 steps, 305 passed, score 54.7%). Four clusters with empty stub_path and empty owned_by, all service=connect:

Cause 1 — fixture connect-security-profile-ai-agent-association-lifecycle, step task#7, operation DescribeSecurityProfile. Divergence key service=connect|DescribeSecurityProfile|status=200->200|keys=$.SecurityProfile.GranularAccessControlConfiguration. Expected: HTTP 200 with $.SecurityProfile.GranularAccessControlConfiguration = {'DataClassificationAccessControlConfiguration': {'AllowedDataClassifications': []}, 'DataTableAccessControlConfiguration': None, 'TagsAccessControlConfiguration': None}. Actual: HTTP 200, member missing (None). Affected count 1.

Cause 2 — fixture connect-security-profile-ai-agent-association-lifecycle, step task#17, operation DescribeSecurityProfile. Divergence key service=connect|DescribeSecurityProfile|status=404->200|keys=$.Message,$headers.x-amzn-errortype,status. Expected: HTTP 404, x-amzn-errortype present, $.Message = "Security Profile '<securityProfileId>' was not found in instance '<instanceId>'." (recorded run rendered the ids 2cc22d95-46d6-4c5a-85aa-642189efd732 and 4cd1aa0d-5ae8-497f-901e-e5a6892bcee8 — per-run values, not requirements). Actual: HTTP 200, no Message, no x-amzn-errortype header. Affected count 1.

Cause 3 — fixture connect-start-contact-media-processing-unresolved-type-by-identifier-form, step task#6, operation StartContactMediaProcessing. Divergence key service=connect|StartContactMediaProcessing|status=404->404|keys=$.Message. Expected: HTTP 404 with $.Message = 'Resource not found of Type: CONTACT'. Actual: HTTP 404 with $.Message = 'Resource not found of Type: InstanceId'. Affected count 1.

Cause 4 — fixture connect-test-case-execution-client-token-and-unknown-instance, step task#1, operation StartTestCaseExecution. Divergence key service=connect|StartTestCaseExecution|status=400->404|keys=$.message,$headers.x-amzn-errortype,status. Expected: HTTP 400 with $.message = "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\S\\s]+". Actual: HTTP 404, x-amzn-errortype: ResourceNotFoundException, $.message = 'The specified resource was not found.'. Affected count 3: connect-test-case-execution-client-token-and-unknown-instance#task#1, connect-test-case-execution-unknown-instance#task#2, connect-test-case-execution-unknown-instance-refusals#task#4.

## Steps to Reproduce
Cause 1:
1. Create a Connect instance and a security profile in it, then GET /security-profiles/{InstanceId}/{SecurityProfileId} (DescribeSecurityProfile).
2. Observe the 200 body: AWS carries SecurityProfile.GranularAccessControlConfiguration with the service-applied granular-access-control sub-structures; the emulator omits the member entirely.

Cause 2:
1. Create a security profile in an instance, note its id, then delete it (DeleteSecurityProfile).
2. GET /security-profiles/{InstanceId}/{SecurityProfileId} for the deleted id.
3. Observe the response: AWS answers 404 with x-amzn-errortype ResourceNotFoundException and Message "Security Profile '<id>' was not found in instance '<instanceId>'."; the emulator answers 200 with a profile body.

Cause 3:
1. POST /contact/start-contact-media-processing (StartContactMediaProcessing) against an existing instance, naming a ContactId that does not resolve, with a ProcessorArn and FailureMode set.
2. Observe the 404 Message: AWS reports 'Resource not found of Type: CONTACT'; the emulator reports 'Resource not found of Type: InstanceId'.

Cause 4:
1. PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution (StartTestCaseExecution) with an InstanceId that does not exist AND ClientToken set to the empty string.
2. Observe the response: AWS answers 400 with the two-error clientToken validation message (length >= 1 and pattern [\\S\\s]+); the emulator answers 404 ResourceNotFoundException 'The specified resource was not found.'.
3. Repeat with a valid instance and an empty ClientToken to confirm the validation itself fires from the request shape alone, before any instance lookup.
