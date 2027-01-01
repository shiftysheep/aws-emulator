Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.exclusive-certificate-attach-to-second-thing-rejected iot.exclusive-principal-attach-to-a-second-thing-rejected iot.thing-in-sibling-group-of-same-hierarchy-rejected iot.static-command-without-payload-rejected iot.create-dynamic-command-without-preprocessor-rejected iot.ca-certificate-provisioning-role-scoped-to-its-arn-after-registration iot.create-job-start-time-under-thirty-minutes-ahead-rejected iot.create-certificate-from-csr-accepts-base64-der-without-pem-armor
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.exclusive-certificate-attach-to-second-thing-rejected|_refusal#13|AssertionError|raise AssertionError(f"the attachment was expected to be refused but was accepted: {result!r}")
Issue-Key: iot.exclusive-principal-attach-to-a-second-thing-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the attach to be refused, but it succeeded: {result!r}")
Issue-Key: iot.thing-in-sibling-group-of-same-hierarchy-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iot.static-command-without-payload-rejected|_rejection#4|AssertionError|raise AssertionError(f"the call went through although a refusal was expected: {reply!r}")
Issue-Key: iot.create-dynamic-command-without-preprocessor-rejected|run#5|AssertionError|raise AssertionError(f"a dynamic command without a preprocessor was accepted: {got!r}")
Issue-Key: iot.ca-certificate-provisioning-role-scoped-to-its-arn-after-registration|_refusal#17|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: iot.create-job-start-time-under-thirty-minutes-ahead-rejected|run#15|AssertionError|assert (code, message) == ("InvalidRequestException", expected), (
Issue-Key: iot|CreateCertificateFromCsr|InvalidRequestException
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: 7 net-new causes — requests AWS refuses are accepted (exclusive thing principal, sibling thing group, two CreateCommand rules, unassumable registrationConfig role, CreateJob startTime window) and one AWS accepts is refused (bare-DER CSR)

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachThingPrincipal

## Description
Seven independent root causes in the iot service where the emulator's acceptance decision is the opposite of AWS's. Six are missing validation — the call returns 200 and mutates state where AWS refuses it — and one is a refusal of a request AWS accepts. Each must be closed separately.

=== Cause 1 of 7: AttachThingPrincipal does not enforce the exclusive-thing attachment ===
AWS: a certificate already attached to a thing as an EXCLUSIVE_THING principal cannot be attached to a second thing. The second AttachThingPrincipal is refused with InvalidRequestException (Smithy: AttachThingPrincipal declares InvalidRequestException, errorKind client, @httpError 400) and the message "Principal already has an exclusive Thing attached to it. Principal: <principal> Attached Exclusive Thing Name: <thingName>" — the fixed text is "Principal already has an exclusive Thing attached to it. Principal: " and " Attached Exclusive Thing Name: "; the principal ARN and the holding thing's name come from the request and from state. This holds whether the second attach asks for NON_EXCLUSIVE_THING or leaves thingPrincipalType unset.
Emulator: answers HTTP 200 with an empty body and links the certificate to the second thing as well.
Why: the single-holder invariant that makes an exclusive certificate identify exactly one device silently does not hold, so a caller believes it has pinned a certificate to one thing while the emulator has it attached to several.
Fix: AttachThingPrincipal's handler/state — record the principal's exclusive holder and refuse a second thing.
Traces: iot.exclusive-certificate-attach-to-second-thing-rejected, iot.exclusive-principal-attach-to-a-second-thing-rejected.

=== Cause 2 of 7: AddThingToThingGroup accepts a thing into two groups of the same hierarchy ===
AWS: a thing may not be a member of two thing groups in the same hierarchy (a group and its sibling under one parent). The second AddThingToThingGroup is refused with InvalidRequestException and a message of the form "Group <...> are in the same hierarchy" (fixed prefix "Group ", fixed suffix " are in the same hierarchy"; the group names come from the request and state).
Emulator: answers HTTP 200 and adds the membership.
Why: the hierarchy exclusivity rule a caller relies on for group-targeted jobs and policies is not enforced, so group-scoped rollouts can reach a device twice.
Fix: AddThingToThingGroup's validation — walk the candidate group's root hierarchy against the thing's existing memberships.
Traces: iot.thing-in-sibling-group-of-same-hierarchy-rejected.

=== Cause 3 of 7: CreateCommand accepts an AWS-IoT command with no payload ===
AWS: a command in the AWS-IoT namespace must carry a payload. CreateCommand without one is refused with ValidationException (Smithy: CreateCommand declares ValidationException, errorKind client, @httpError 400) and the fixed message "The 'payload' field of the command is required when using the 'AWS-IoT' namespace.", and no command exists afterwards (GetCommand answers ResourceNotFoundException "Command <commandId> cannot be found.").
Emulator: answers HTTP 200 and creates the command, returning commandId and commandArn.
Why: a device fetching the command gets a command with nothing to execute; the caller never learns at create time that the command is unusable.
Fix: CreateCommand's validation.
Traces: iot.static-command-without-payload-rejected.

=== Cause 4 of 7: CreateCommand accepts a dynamic command (payloadTemplate) with no preprocessor ===
AWS: payloadTemplate and preprocessor must be set together. CreateCommand with a payloadTemplate and no preprocessor is refused with ValidationException and the fixed message "both 'payloadTemplate' and 'preprocessor' must be set to use dynamic commands.", leaving no command behind.
Emulator: answers HTTP 200 and creates the command.
Why: the template can never be rendered at execution time, and the error surfaces (if at all) only when a device runs the command.
Fix: CreateCommand's validation — require the pair.
Traces: iot.create-dynamic-command-without-preprocessor-rejected.

=== Cause 5 of 7: UpdateCACertificate accepts a registrationConfig whose role IoT cannot assume ===
AWS: UpdateCACertificate with a registrationConfig naming a role whose trust policy does not let AWS IoT assume it for this CA is refused with InvalidRequestException (Smithy: UpdateCACertificate declares InvalidRequestException, errorKind client, @httpError 400) and a message whose fixed parts are the prefix "The role " and the suffix " included in the RegistrationConfig does not exist or cannot be assumed by AWS IoT.", with the refused role's ARN between them; the previously stored registrationConfig and the CA's status/autoRegistrationStatus are left untouched.
Emulator: answers HTTP 200 (empty body) and stores the unassumable role.
Why: just-in-time provisioning is configured against a role that will fail at device-registration time, with no error at configuration time; an operator believes the CA's provisioning role is valid.
Fix: UpdateCACertificate's validation — resolve the role and check its trust policy against iot.amazonaws.com and this CA's ARN before storing registrationConfig.
Traces: iot.ca-certificate-provisioning-role-scoped-to-its-arn-after-registration.

=== Cause 6 of 7: CreateJob's startTime window is never validated; every schedulingConfig is refused outright instead ===
AWS: CreateJob with a schedulingConfig.startTime less than 30 minutes ahead is refused with InvalidRequestException and the message "1 validation error detected: Provided StartTime <asked> UTC must be after <server time + 30 min> UTC and before <server time + 1 year> UTC." — the fixed text is "1 validation error detected: Provided StartTime ", " UTC must be after ", " UTC and before ", " UTC."; the three timestamps are the requested start time and the window bounds computed from the server's own clock (minute resolution). A startTime past that lower bound is accepted and the job reads status SCHEDULED, and the refused job id does not exist (DescribeJob answers ResourceNotFoundException "Job <jobId> cannot be found.").
Emulator: refuses any CreateJob carrying a schedulingConfig with InvalidRequestException "schedulingConfig is not supported: this emulator dispatches a job's executions when the job is created", so the startTime window is never evaluated and no job is ever SCHEDULED. The blanket refusal itself is already carried by open issue 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md; this cause is the validation that must exist once scheduling is honoured — the window check and its message — and the check below is not covered by that issue's replay keys.
Why: a caller cannot distinguish "your start time is too soon" (fixable) from "scheduling is unavailable", and gets no window bounds to correct against.
Fix: CreateJob's validation and its scheduling state — validate startTime against [now+30min, now+1y] and park the job as SCHEDULED otherwise.
Traces: iot.create-job-start-time-under-thirty-minutes-ahead-rejected.

=== Cause 7 of 7: CreateCertificateFromCsr refuses a bare base64-DER CSR that AWS accepts ===
AWS: CreateCertificateFromCsr accepts a certificateSigningRequest with no PEM armor — a bare base64 encoding of the CSR's DER bytes. Smithy: CertificateSigningRequest is @length 1..4096 with pattern ^[\\s\\S]*$ — nothing requires the BEGIN/END armor. AWS issues a certificate for the CSR's public key (status INACTIVE when setAsActive is not set), with a distinct certificateId from the same CSR submitted PEM-armored, and the returned certificatePem's SubjectPublicKeyInfo equals the CSR's.
Emulator: refuses the bare encoding with InvalidRequestException "Invalid CSR format".
Why: a client that submits a DER CSR base64-encoded — which AWS supports — cannot enroll a device at all; the refusal is of a request AWS answers 200.
Fix: CreateCertificateFromCsr's input parsing — accept a bare base64 DER CSR as well as a PEM-armored one.
Traces: iot.create-certificate-from-csr-accepts-base64-der-without-pem-armor.

## Evidence
Cause 1 — expected InvalidRequestException "Principal already has an exclusive Thing attached to it. Principal: <principal> Attached Exclusive Thing Name: <thing>"; actual HTTP 200, empty body (content-length 2), the attach succeeded. Two checks, one via thingPrincipalType=NON_EXCLUSIVE_THING and one via the default.

Cause 2 — expected InvalidRequestException with message starting "Group " and ending " are in the same hierarchy"; actual HTTP 200, the membership was created.

Cause 3 — expected ('ValidationException', "The 'payload' field of the command is required when using the 'AWS-IoT' namespace."); actual HTTP 200 returning commandId/commandArn for the created command.

Cause 4 — expected ('ValidationException', "both 'payloadTemplate' and 'preprocessor' must be set to use dynamic commands."); actual HTTP 200 returning commandId/commandArn.

Cause 5 — expected InvalidRequestException "The role <roleArn> included in the RegistrationConfig does not exist or cannot be assumed by AWS IoT."; actual HTTP 200 with an empty body, the registrationConfig stored.

Cause 6 — expected ('InvalidRequestException', '1 validation error detected: Provided StartTime <t> UTC must be after <t+30m> UTC and before <t+1y> UTC.'); actual ('InvalidRequestException', "schedulingConfig is not supported: this emulator dispatches a job's executions when the job is created").

Cause 7 — expected a 200 issuing an INACTIVE certificate whose public key equals the CSR's; actual ('InvalidRequestException', 'Invalid CSR format').

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Cause 1: CreateKeysAndCertificate; AttachThingPrincipal(thingName=A, principal=<certArn>, thingPrincipalType='EXCLUSIVE_THING'); then AttachThingPrincipal(thingName=B, principal=<certArn>) and again with thingPrincipalType='NON_EXCLUSIVE_THING'.
3. Cause 2: CreateThingGroup parent; CreateThingGroup left and right with parentGroupName=parent; AddThingToThingGroup(thing, left); AddThingToThingGroup(thing, right).
4. Cause 3: CreateCommand(commandId=<id>, namespace='AWS-IoT', displayName=<name>) with no payload.
5. Cause 4: CreateCommand(commandId=<id>, payloadTemplate=<template>, mandatoryParameters=[...]) with no preprocessor.
6. Cause 5: RegisterCACertificate; create an IAM role whose trust condition names a DIFFERENT CA ARN; UpdateCACertificate(certificateId=<caId>, registrationConfig={templateBody, roleArn=<that role>}).
7. Cause 6: CreateJob(..., schedulingConfig={'startTime': <25 minutes from now, 'YYYY-MM-DDTHH:MM'>}).
8. Cause 7: build a CSR, base64-encode its DER bytes with no BEGIN/END armor, and call CreateCertificateFromCsr(certificateSigningRequest=<that string>).
