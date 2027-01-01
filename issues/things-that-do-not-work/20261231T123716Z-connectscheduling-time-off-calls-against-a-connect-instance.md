Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance
Issue-Shape-Id: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Key: connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance|_refusal#37|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Trace-Services: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Commit: 4aa668fe860738be6b023610b033a907188163ce

# connectscheduling: time off calls against a Connect instance without agent scheduling enabled are served (200, TimeOffId created) instead of being refused 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `4aa668fe860738be6b023610b033a907188163ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTimeOff

## Description
One cause (Cause 1 of 1), grounded in failing check connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance.

Cause 1 of 1: the Connect Scheduling surface does not gate time off calls on the target Connect instance being a scheduling-enabled instance the caller may use. A Connect instance that exists and is ACTIVE, but that does not have agent scheduling enabled, is treated by the emulator as a fully usable scheduling instance, so CreateTimeOff succeeds and writes a time off request into state.

AWS: every one of the six bound Connect Scheduling operations carries AccessDeniedException as a service common error (Smithy: com.amazonaws.connectscheduling#AccessDeniedException, errorKind client, @httpError 403, member Message required, doc "You do not have sufficient permissions to perform this action."; common_errors of com.amazonaws.connectscheduling#AmazonConnectScheduling = AccessDeniedException, InternalServerException, ResourceNotFoundException, ThrottlingException, ValidationException). Recorded behavior: an instance the caller may not use for scheduling — including an ACTIVE Connect instance on which agent scheduling was never enabled — is refused by CreateTimeOff, PutTimeOffBalance, GetTimeOff, ApproveTimeOff, RejectTimeOff and CancelTimeOff with HTTP 403, x-amzn-errortype: AccessDeniedException, and body {"Message": "Caller is not authorized to access the requested instance."}. That message is entirely FIXED text for this error class: it names no instance id, user id, time off id or other request value, so it must be reproduced verbatim; the only per-run content of the response is the request id header, which is not asserted. The refusal is decided BEFORE the operation's own semantic checks — the recording shows a CreateTimeOff whose EndAt precedes its StartAt still answered 403, and a GetTimeOff/ApproveTimeOff/RejectTimeOff/CancelTimeOff for a TimeOffId that does not exist answered 403 rather than 404 ResourceNotFoundException. It is decided AFTER modeled field validation: the same request with ApprovalType outside its enum (Smithy: CreateTimeOffRequest.ApprovalType required, target ApprovalType enum [AUTOMATIC, AWAIT_APPROVAL]) is still answered 400 ValidationException with Message "ApprovalType must satisfy enum value set: [AUTOMATIC, AWAIT_APPROVAL]." — fixed text being "<Name> must satisfy enum value set: [<enum members>].", with <Name> the failing member path and the bracketed list the member's own enum values from the model. The InstanceId may be given either as the bare instance UUID or as the instance ARN (Smithy: CreateTimeOffRequest.InstanceId targets InstanceIdOrArn, @pattern ^(arn:(aws|aws-us-gov):connect:...:instance/)?[a-f0-9]{8}-...$), and both forms get the same 403. Deleting the instance afterwards does not change any of these answers.

Emulator: CreateTimeOff against such an instance answers HTTP 200 with {"TimeOffId": "<uuid>"} (content-type application/json), i.e. it accepts the request and mutates state. No 403 and no AccessDeniedException is produced at all for this instance class, by either the bare-id or the ARN form of InstanceId. The check aborts on this first call, so the remaining assertions of the same gate (PutTimeOffBalance, GetTimeOff, ApproveTimeOff, RejectTimeOff, CancelTimeOff, the start/end-window ordering being decided after the gate, the ValidationException neighbour winning ahead of the gate, and the unchanged answers after the instance is deleted) are left unrun and must also be satisfied by the fix.

Why: a client that tests least-privilege or feature-enablement handling never sees the refusal — it concludes that scheduling works on an instance where AWS would refuse every call, and it never exercises its AccessDeniedException branch (which is remediated by enabling agent scheduling / granting access, not by re-shaping the request). Worse, the emulator mutates state on a call AWS rejects outright: a time off request now exists for an instance that cannot hold one, so every later read of that instance's scheduling state diverges from AWS as well.

Note: the fixed issue 20261216T224543Z-connectscheduling-accessdeniedexception-is-never-raised-unauthorized-instance-callers-get.md addressed the unauthorized-caller form of this gate from the wire corpus; this check shows the gate is still absent for an instance that exists and is ACTIVE but is not scheduling-enabled, and the call is answered 200 rather than refused, so this is reported as a net-new gap in that gate rather than a reopen of a refusal.

Fix: the Connect Scheduling shared request pre-handler — the instance-resolution/authorization step that runs for every bound operation. It must resolve the InstanceId (bare UUID or instance ARN) against the Connect instance state, determine whether the instance is a scheduling-enabled instance the caller may use, and raise AccessDeniedException(403, "Caller is not authorized to access the requested instance.") when it is not — after modeled field validation, but before the operation handler's window/ordering checks and before any time off or balance lookup, and before any state write. The six operation handlers must not run for such a request.

Traces: failing check connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance.

## Evidence
Check connectscheduling.time-off-on-unscheduled-instance-rejected-like-absent-instance (verdict: mismatch).

Setup performed by the check, all of which succeeded against the emulator: connect.CreateInstance(IdentityManagementType=CONNECT_MANAGED, InboundCallsEnabled=false, OutboundCallsEnabled=false) -> instance Id + Arn, DescribeInstance polled to InstanceStatus ACTIVE, the instance's default 'Agent' security profile and a routing profile listed, connect.CreateUser -> UserId, DescribeUser confirming the agent is live. Agent scheduling is never enabled on the instance.

First asserted call, CreateTimeOff (POST /scheduling/instances/{InstanceId}/users/{UserId}/timeoffs) with ShiftActivityId=<uuid>, StartAt=<now+21d, hour-aligned>, EndAt=StartAt+8h, ApprovalType=AWAIT_APPROVAL:
  expected: refusal — HTTP 403, Error.Code 'AccessDeniedException', Error.Message 'Caller is not authorized to access the requested instance.'
  actual:   HTTP 200, body {'TimeOffId': 'f9897dcd-3ec5-49dd-84ed-ca51439a5fa2'} (the UUID is a per-run generated value, not part of the requirement)

Harness output:
  File "check_connectscheduling_time_off_on_unscheduled_instance_rejected_like_absent_instance.py", line 230, in assert_answers
    code, message = _refusal(call)
  File "...", line 64, in _refusal
    raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'TimeOffId': 'f9897dcd-3ec5-49dd-84ed-ca51439a5fa2'}

Not reached because the check aborts on the first call, and therefore also unverified: CreateTimeOff with InstanceId given as the instance ARN; CreateTimeOff with EndAt before StartAt (must still be 403, not a window ValidationException); PutTimeOffBalance (PUT /scheduling/instances/{InstanceId}/users/{UserId}/timeoff-balances/{ShiftActivityId}, Balance={Value:480,Unit:MINUTES}); GetTimeOff/ApproveTimeOff/RejectTimeOff/CancelTimeOff for a nonexistent TimeOffId (must be 403, not 404 ResourceNotFoundException); CreateTimeOff with ApprovalType='ON_DEMAND' (must be 400 ValidationException, Message 'ApprovalType must satisfy enum value set: [AUTOMATIC, AWAIT_APPROVAL].'); and all of the above repeated after the instance is deleted, with identical answers.

Model grounding: com.amazonaws.connectscheduling#AccessDeniedException — structure, errorKind client, @httpError 403, member Message required; a service common error bound to all six operations (CreateTimeOff, GetTimeOff, ApproveTimeOff, RejectTimeOff, CancelTimeOff, PutTimeOffBalance). Protocol restJson1, so the error class is discriminated by the x-amzn-errortype header. CreateTimeOffRequest.InstanceId targets InstanceIdOrArn (@length 1..250, @pattern allowing a bare instance UUID or an instance ARN); CreateTimeOffRequest.ApprovalType is required and targets the ApprovalType enum [AUTOMATIC, AWAIT_APPROVAL].

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. connect.CreateInstance(IdentityManagementType='CONNECT_MANAGED', InstanceAlias=<unique>, InboundCallsEnabled=False, OutboundCallsEnabled=False); poll connect.DescribeInstance until InstanceStatus is ACTIVE. Do NOT enable agent scheduling on the instance.
3. connect.ListSecurityProfiles / connect.ListRoutingProfiles on the instance, then connect.CreateUser with the 'Agent' security profile and that routing profile; connect.DescribeUser to confirm the agent is readable (positive control: the Connect API itself works for this instance).
4. connectscheduling.CreateTimeOff(InstanceId=<instance id>, UserId=<user id>, ShiftActivityId=<uuid>, StartAt=<now+21d>, EndAt=<StartAt+8h>, ApprovalType='AWAIT_APPROVAL').
   Observed: HTTP 200 with a TimeOffId — the request is accepted and persisted.
   Expected: HTTP 403, x-amzn-errortype: AccessDeniedException, body {"Message": "Caller is not authorized to access the requested instance."}.
5. Repeat step 4 with InstanceId set to the instance ARN, and again with StartAt/EndAt swapped so the window ends before it starts: both must also answer the same 403, i.e. the gate precedes the window check.
6. Issue PutTimeOffBalance, and GetTimeOff / ApproveTimeOff / RejectTimeOff / CancelTimeOff for a TimeOffId that does not exist, on the same instance: each must answer 403 AccessDeniedException with that same Message, not 404 ResourceNotFoundException and not 200.
7. Issue the step-4 CreateTimeOff with ApprovalType='ON_DEMAND': this must still answer 400 ValidationException with Message 'ApprovalType must satisfy enum value set: [AUTOMATIC, AWAIT_APPROVAL].', confirming modeled field validation is decided ahead of the gate.
8. connect.DeleteInstance and poll DescribeInstance to not-found, then repeat steps 4-7: every answer must be unchanged.
