Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-rejected
Issue-Key: cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-rejected|run#21|AssertionError|assert got == _REFUSED, f"handler reason {got!r}, expected {_REFUSED!r}"
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: e3f52598bf55cf2a6630396d226afe851ebc9e20

# identitystore ConflictException is served with HTTP 409, but AWS answers 400 — the CloudFormation AWS::IdentityStore::Group handler reason reports the wrong Status Code

> _Note: this issue was identified against the code base at commit `e3f52598bf55cf2a6630396d226afe851ebc9e20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Cause 1 of 1: the HTTP status the identitystore emulator attaches to ConflictException diverges from the status the recorded service answers, and that status is republished verbatim inside the CloudFormation resource-handler failure reason for AWS::IdentityStore::Group.

AWS: a CreateGroup whose DisplayName is already claimed in the identity store is refused with error code ConflictException and message "Duplicate GroupDisplayName" (Smithy: CreateGroup errors include com.amazonaws.identitystore#ConflictException, @error("client"), and the model annotates @httpError(409); the identitystore wire protocol is awsJson1_1). Recorded behavior: the refusal is served over HTTP **400**, not the 409 the model annotates — the recording is ground truth here and the model's httpError is not what the service puts on the wire for this error. The AWS::IdentityStore::Group resource handler embeds the SDK's rendering of that service refusal in the CREATE_FAILED ResourceStatusReason, so the recorded reason reads, as a template:
  Resource handler returned message: "Resource of type 'AWS::IdentityStore::Group' with identifier '<service error message> (Service: Identitystore, Status Code: <service http status>, Request ID: <request id>) (SDK Attempt Count: <n>)' already exists." (RequestToken: <token>, HandlerErrorCode: AlreadyExists)
Fixed text of that template: "Resource handler returned message:", "Resource of type 'AWS::IdentityStore::Group' with identifier '", "(Service: Identitystore, Status Code:", "Request ID:", "(SDK Attempt Count:", "' already exists.", "HandlerErrorCode: AlreadyExists". Variable parts taken from the request/state/transport: the service error message ("Duplicate GroupDisplayName" for this claim), the service HTTP status (400), the request id, the SDK attempt count and the request token.

Emulator: everything in that reason matches except the status — the emulator answers the duplicate-DisplayName ConflictException with HTTP 409, so the handler reason reads "... 'Duplicate GroupDisplayName (Service: Identitystore, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)' already exists." The error code (ConflictException), the message ("Duplicate GroupDisplayName") and the HandlerErrorCode (AlreadyExists) are all correct; only the HTTP status diverges (409 vs the recorded 400). The stack does reach ROLLBACK_COMPLETE with no early-validation rows, and the existing group remains the only holder of the name, so the rest of the scenario is faithful.

Why: a client that keys off the HTTP status rather than the JSON error code — an SDK retry/error-classification policy, a proxy or gateway that maps 4xx statuses, a log/alarm rule matching "Status Code: 400" in a CloudFormation failure reason, or any assertion on the CREATE_FAILED ResourceStatusReason text — sees a status AWS never returns for this refusal. The divergence is also visible to any direct identitystore caller, not only through CloudFormation: every ConflictException this service raises (the uniqueness-claim conflicts of CreateGroup/CreateUser/CreateGroupMembership and the UpdateGroup/UpdateUser rename conflicts) carries the same wrong status.

Fix: the identitystore crate's error serialization for ConflictException — the status is being taken from the model's @httpError(409) annotation, while the recorded service answers 400, so this service needs the recorded status applied where the ConflictException response is rendered rather than inheriting the modelled one. The handler itself is correct: it raises CreateGroupErrorModeled::ConflictException(crate::state::uniqueness_conflict(UniquenessClaim::GroupDisplayName)) with the right message, so no handler logic changes. Related context (neither covers this): the open issue 20261229T114228Z-cloudtrail-identitystore-identitystore-error-responses-carry-no-request-id-so.md concerns the missing RequestId on identitystore refusals, and the fixed issue 20261209T124555Z-cloudformation-identitystore-cloudformation-does-not-register-aws-identitystore-group-or.md registered the resource types (that fix landed — the stack now deploys and rolls back; the only residue is this status).

Traces: cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-rejected.

## Evidence
Check cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-rejected, assertion at line 319 (`assert got == _REFUSED`):

Expected (recorded AWS, masked for request id / attempt count / run names):
  ("Resource of type 'AWS::IdentityStore::Group' with identifier 'Duplicate GroupDisplayName (Service: Identitystore, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' already exists.", 'AlreadyExists')

Actual (emulator):
  ("Resource of type 'AWS::IdentityStore::Group' with identifier 'Duplicate GroupDisplayName (Service: Identitystore, Status Code: 409, Request ID: <id>) (SDK Attempt Count: <n>)' already exists.", 'AlreadyExists')

The sole difference is the embedded service HTTP status: 409 (emulator) vs 400 (recorded AWS). HandlerErrorCode AlreadyExists, the error message "Duplicate GroupDisplayName", the ROLLBACK_COMPLETE stack status, the absence of early-validation (VALIDATION_ERROR) rows and the post-rollback holder set all matched.

Model for reference: smithy_query(operation="CreateGroup") on services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json reports ConflictException with errorKind client and httpError 409 — i.e. the emulator is faithful to the annotation and the annotation is not what AWS serves.

## Steps to Reproduce
1. Resolve the account's IAM Identity Center instance and its IdentityStoreId (sso-admin ListInstances, creating an account instance if none exists).
2. identitystore CreateGroup(IdentityStoreId=<store>, DisplayName=<held>) — succeeds, claiming the display name.
3. Create a CloudFormation stack from a template whose only resource is AWS::IdentityStore::Group with Properties {IdentityStoreId: <store>, DisplayName: <held>, Description: "Release managers"} and an output Fn::GetAtt [Guild, GroupId].
4. Poll DescribeStacks until terminal: the stack reaches ROLLBACK_COMPLETE (correct).
5. Read the CREATE_FAILED row for logical id "Guild" from DescribeStackEvents and inspect ResourceStatusReason.
   Observed: ... 'Duplicate GroupDisplayName (Service: Identitystore, Status Code: 409, Request ID: ...)' already exists. (HandlerErrorCode: AlreadyExists)
   Expected: the same sentence with Status Code: 400.
6. Equivalently, without CloudFormation: call identitystore CreateGroup twice with the same DisplayName and inspect ResponseMetadata.HTTPStatusCode on the ClientError — the emulator returns 409 where AWS returns 400 for ConflictException.
