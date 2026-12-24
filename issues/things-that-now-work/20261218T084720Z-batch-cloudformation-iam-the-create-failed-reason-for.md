Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__cloudformation__iam.compute-environment-missing-service-role-rejected
Issue-Key: batch__cloudformation__iam.compute-environment-missing-service-role-rejected|run#25|AssertionError|assert _mask_ids(reason) == expected, _mask_ids(reason)
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# batch__cloudformation__iam: the CREATE_FAILED reason for an UNMANAGED compute environment with no serviceRole carries an emulator-authored Batch message instead of AWS's "ServiceRole is required."

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
ONE net-new cause.

Cause 1 of 1: when a CloudFormation stack declares an AWS::Batch::ComputeEnvironment of Type UNMANAGED with no ServiceRole, Batch does refuse the create and the stack does roll back, but the message Batch puts inside the refusal is written by the emulator instead of by Batch, so the ResourceStatusReason CloudFormation records on the CREATE_FAILED event for that resource is not AWS's text. Failing check: batch__cloudformation__iam.compute-environment-missing-service-role-rejected.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810) — CreateComputeEnvironment takes required `computeEnvironmentName` and `type` (CEType enum) plus an optional `serviceRole`, and models exactly two errors, ClientException (client, httpError 400) and ServerException (server, 500). Batch refuses an UNMANAGED compute environment submitted without a serviceRole with ClientException / HTTP 400 and the fixed sentence `ServiceRole is required.`. CloudFormation's resource provider wraps that service refusal verbatim, so the CREATE_FAILED ResourceStatusReason has the fixed envelope `Resource handler returned message: "Error executing request, Exception : <service message>, RequestId: <request id> (Service: Batch, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`. Fixed text of the requirement: the whole envelope above, the service name `Batch`, the status code `400`, `HandlerErrorCode: InvalidRequest`, and the inner sentence `ServiceRole is required.`; variable parts: the request ids, the request token and the SDK attempt count, which come from the run.

Emulator: the envelope, the status code 400 and the HandlerErrorCode InvalidRequest are all correct, but the inner service message reads `serviceRole must be provided for an UNMANAGED compute environment` — prose the emulator authored — so the recorded reason is `Resource handler returned message: "Error executing request, Exception : serviceRole must be provided for an UNMANAGED compute environment, RequestId: <id> (Service: Batch, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` where AWS records `... Exception : ServiceRole is required., ...`. Everything else the check asserts passes: the positive-control stack with a ServiceRole reaches CREATE_COMPLETE, the role carries only arn:aws:iam::aws:policy/service-role/AWSBatchServiceRole, Batch reads the UNMANAGED environment back with that role's ARN, the negative stack reaches ROLLBACK_COMPLETE, and the rejected create leaves no compute environment behind.

Why: a client (or a CI gate, or a human reading `describe-stack-events`) that keys off the refusal text — matching AWS's documented `ServiceRole is required.` sentence to distinguish a missing service role from any other Batch client fault — never matches, because the sentence it is given is not the one AWS emits. The refusal message is part of the API contract for a 400 ClientException, so a divergent sentence is a defect even though the code and status are right.

Fix: the CreateComputeEnvironment validation in the Batch service crate that rejects an UNMANAGED environment lacking a serviceRole — it must raise ClientException with AWS's message `ServiceRole is required.` rather than its own wording, so the CloudFormation AWS::Batch::ComputeEnvironment handler (which already builds the envelope correctly) relays AWS's sentence.

Traces: batch__cloudformation__iam.compute-environment-missing-service-role-rejected.

## Evidence
Failing check batch__cloudformation__iam.compute-environment-missing-service-role-rejected [mismatch], assertion at check line 136:

    assert _mask_ids(reason) == expected, _mask_ids(reason)
    AssertionError: Resource handler returned message: "Error executing request, Exception : serviceRole must be provided for an UNMANAGED compute environment, RequestId: {request_id} (Service: Batch, Status Code: 400, Request ID: {request_id}) (SDK Attempt Count: 1)" (RequestToken: {request_token}, HandlerErrorCode: InvalidRequest)

Expected (AWS), the check's pinned value with the per-run ids masked:

    Resource handler returned message: "Error executing request, Exception : ServiceRole is required., RequestId: {request_id} (Service: Batch, Status Code: 400, Request ID: {request_id}) (SDK Attempt Count: 1)" (RequestToken: {request_token}, HandlerErrorCode: InvalidRequest)

Actual (emulator): the same envelope with the inner sentence replaced by `serviceRole must be provided for an UNMANAGED compute environment`. The check masks only `RequestId: <hex>`, `Request ID: <hex>` and `RequestToken: <hex>`, so the sole difference graded is the service sentence, not any per-run value.

Smithy (services/service-com-amazonaws-batch-awsbatchv20160810): com.amazonaws.batch#CreateComputeEnvironment — input members computeEnvironmentName (required), type (required, CEType), serviceRole (String, optional in the model); errors ClientException (errorKind client, httpError 400) and ServerException (500); http POST /v1/createcomputeenvironment.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay check batch__cloudformation__iam.compute-environment-missing-service-role-rejected.
3. It first deploys a positive control: a stack with an IAM role carrying AWSBatchServiceRole and an AWS::Batch::ComputeEnvironment of Type UNMANAGED naming that role, with CAPABILITY_IAM, and waits for CREATE_COMPLETE (this passes).
4. It then deploys the same template with the ServiceRole property omitted and waits for the stack to settle; the stack reaches ROLLBACK_COMPLETE as AWS does.
5. Read the CREATE_FAILED event for logical id `CE` with cloudformation DescribeStackEvents and inspect ResourceStatusReason: the inner Batch message is `serviceRole must be provided for an UNMANAGED compute environment` instead of AWS's `ServiceRole is required.`.
6. The same divergence is visible without CloudFormation by calling batch CreateComputeEnvironment with type=UNMANAGED and no serviceRole: the 400 ClientException message is the emulator's sentence, not AWS's.
