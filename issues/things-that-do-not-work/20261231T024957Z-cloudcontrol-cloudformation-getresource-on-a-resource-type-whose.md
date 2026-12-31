Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id
Issue-Key: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id|_refused#23|AssertionError|assert got[0] == code and fragment in got[1], (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# cloudcontrol__cloudformation: GetResource on a resource type whose schema declares no read handler is refused ResourceNotFoundException/NotFound instead of UnsupportedActionException "does not support READ action"

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
REOPENS 20261217T020047Z-cloudcontrol-six-net-new-causes-unsupportedactionexception-is-never.md: its fix left the call refused.

That issue (and the earlier 20261103T055802Z-cloudcontrol-no-non-provisionable-public-resource-type-exists.md, also fixed) claimed Cloud Control would raise UnsupportedActionException for a resource operation the type's schema does not support. GetResource on AWS::IAM::Policy is still refused, now with the wrong error class: ResourceNotFoundException / HandlerErrorCode NotFound. Also related but NOT covering: open issue 20261217T020047Z-cloudcontrol-cloudformation-logs-the-type-registry-exposes-no.md records that the type registry's schemas carry no `handlers` block at all, which is the metadata a correct READ-unsupported decision reads; it is scoped to the registry's own reads, names different checks, and does not describe this refusal.

Cause 1 of 1: Cloud Control cannot tell "this type has no read handler" from "this identifier does not exist".
AWS: AWS::IAM::Policy (the inline-policy type) declares create/update/delete handlers and no `read` handler in its resource schema. Smithy (services/service-com-amazonaws-cloudcontrol-cloudapiservice) models UnsupportedActionException — HTTP 405, doc "The specified resource doesn't support this resource operation." — and models ResourceNotFoundException separately at HTTP 404 with the doc "A resource with the specified identifier can't be found." For a GetResource naming a type with no read handler, the recording shows UnsupportedActionException whose message states that the type does not support the READ action; the fixed text is the "does not support READ action" phrase and the variable part is the type name taken from the request's TypeName. It is answered synchronously as a request refusal, not as a FAILED ProgressEvent.
Emulator: the call is refused with `ResourceNotFoundException` carrying a handler-shaped message — `AWS::IAM::Policy Handler returned status FAILED: Resource of type 'AWS::IAM::Policy' with identifier '<physical id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <uuid>)` — i.e. the request was dispatched to a read handler that does not exist and the miss was reported as a not-found on the identifier.
Why: a client uses the two classes to decide what to do next. UnsupportedActionException means "this type is write-only through Cloud Control; read it through the owning service" and is a permanent property of the type. ResourceNotFoundException means "the identifier is wrong or the resource is gone" and invites a retry, a re-resolve of the physical id, or a re-create. A tool that inventories a stack's resources through Cloud Control concludes the inline policy was never created, and a generic retry loop retries forever against a type that can never answer. The HTTP status also diverges (404 vs 405).
Fix: the GetResource dispatch in the Cloud Control service — before invoking a type's read handler it must consult the type's schema `handlers` block in the type registry and refuse with UnsupportedActionException when no `read` handler is declared, rather than falling through to a handler miss reported as NotFound. The not-found path itself (a real missing identifier on a readable type) is correct and must not change.
Traces: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 2402/3771 passed, 729 mismatched, 640 errored, bootstrap_signal false. Per-service: cloudcontrol__cloudformation 10/15 (67%), 5 failed. This check is not marked OWNED or ALREADY FILED.

[mismatch] cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id
  check_cloudcontrol__cloudformation_deploy_account_types_getresource_by_stack_physical_id.py, line 295:
    _refused(_get(cc, "AWS::IAM::Policy", pid["RolePolicy"]), "UnsupportedActionException", ... )
  line 236: assert got[0] == code and fragment in got[1]
  AssertionError: GetResource of the inline policy answered ('ResourceNotFoundException', "AWS::IAM::Policy Handler returned status FAILED: Resource of type 'AWS::IAM::Policy' with identifier 'sim2real-xsvc-ccacct-policy-6cc126f997c2' was not found. (HandlerErrorCode: NotFound, RequestToken: 153a8dcf-9d49-441c-8def-5eff1ee87092)", None), expected UnsupportedActionException with 'does not support READ action'

  Expected: error code UnsupportedActionException (HTTP 405), message containing the fixed phrase "does not support READ action".
  Actual:   error code ResourceNotFoundException (HTTP 404), message "AWS::IAM::Policy Handler returned status FAILED: Resource of type 'AWS::IAM::Policy' with identifier '<id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <uuid>)".
  In the actual message the policy name and the RequestToken uuid are values from the request and from state; the rest is emulator-authored handler framing that AWS does not use for this refusal at all.

Model (smithy_query, services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json):
  UnsupportedActionException — error/client, httpError 405, Message: ErrorMessage (length 1..2048), doc "The specified resource doesn't support this resource operation."
  ResourceNotFoundException — error/client, httpError 404, doc "A resource with the specified identifier can't be found."
Both are bound to GetResource, so the emulator picks the wrong one of two modeled alternatives.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Replay cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id.
3. By hand: CreateStack with an AWS::IAM::Role plus an AWS::IAM::Policy (inline policy) attached to it and wait for CREATE_COMPLETE; read the policy's PhysicalResourceId from DescribeStackResources.
4. Call cloudcontrol GetResource(TypeName="AWS::IAM::Policy", Identifier=<that physical id>). The emulator answers HTTP 404 ResourceNotFoundException with the handler-miss message; AWS answers HTTP 405 UnsupportedActionException stating the type does not support the READ action.
5. Confirm the fix is scoped: GetResource for a readable type with a genuinely absent identifier must still answer ResourceNotFoundException, and the other types the same check reads back (the role and its managed-policy attachment) must keep answering successfully.
6. Re-replay the check id in trace_ids before closing.
