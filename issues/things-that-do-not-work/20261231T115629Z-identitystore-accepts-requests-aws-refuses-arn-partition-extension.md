Issue-Source: trace-sweep-divergence
Issue-Trace: identitystore-update-identity-store-api-source-ip-length-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: identitystore-update-identity-store-api-source-ip-length-refused identitystore-update-identity-store-empty-source-ip-list-refused identitystore-update-identity-store-scim-source-ip-pattern-refused identitystore-update-identity-store-source-ip-cidr-pattern-rejected identitystore-delete-group-membership-id-length-bounds identitystore-group-membership-group-id-length-bound identitystore-describe-user-extensions-count-bounds
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore|UpdateIdentityStore|4xx->2xx|$.Message
Issue-Key: identitystore|UpdateIdentityStore|4xx->2xx|$.ResourceId
Issue-Key: identitystore|UpdateIdentityStore|4xx->2xx|$.ResourceType
Issue-Key: identitystore|UpdateIdentityStore|4xx->2xx|$.__type
Issue-Key: identitystore|UpdateIdentityStore|4xx->2xx|status
Issue-Key: identitystore|DeleteGroupMembership|4xx->2xx|$
Issue-Key: identitystore|DeleteGroupMembership|4xx->2xx|status
Issue-Key: identitystore|CreateGroupMembership|4xx->4xx|$.Message
Issue-Key: identitystore|CreateGroupMembership|4xx->4xx|$.__type
Issue-Key: identitystore|DescribeUser|4xx->2xx|$.Message
Issue-Key: identitystore|DescribeUser|4xx->2xx|$.RequestId
Issue-Key: identitystore|DescribeUser|4xx->2xx|$.__type
Issue-Key: identitystore|DescribeUser|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a

# identitystore accepts requests AWS refuses: ARN partition, extension name and identity store existence unchecked

> _Note: this issue was identified against the code base at commit `c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateIdentityStore

## Description
Four causes, one shared shape of fault: a precondition the recorded service checks before it does any work is not checked by the emulator, so a request AWS refuses with 400 is either carried out and answered 200 or refused with the wrong error. Three of the four return SUCCESS for a request AWS never performs.

Cause 1 of 4 — UpdateIdentityStore succeeds against an identity store that does not exist (5 fixtures).
AWS: UpdateIdentityStore addressed at an IdentityStoreId that is not an identity store of the calling account is refused before its payload is considered, with HTTP 400 and error ResourceNotFoundException carrying Message "IdentityStore not present for IdentityStoreId: <requested id>", ResourceId "<requested id>" and ResourceType "IDENTITY_STORE". Fixed text: "IdentityStore not present for IdentityStoreId: "; variable part: the IdentityStoreId taken verbatim from the request. (Smithy: UpdateIdentityStore errors include ConflictException and ResourceNotFoundException; ResourceNotFoundException carries ResourceType/ResourceId/Message/RequestId, ResourceType being the enum with USER, GROUP, IDENTITY_STORE. Note the recorded status is 400, not the model's @httpError(404) — the recording is ground truth and the emulator's own 400s for this error class already agree.)
Emulator: answers HTTP 200 with a success body and no error members at all — the replay reports status: expected 400, got 200, with $.__type, $.Message, $.ResourceId and $.ResourceType all missing. The store's existence is never resolved, so the call reports that it reconfigured a store that is not there.
Why: a caller that targets the wrong (or a deleted) identity store believes its network configuration landed; worse, because the existence check is also what scopes the call to the account, every UpdateIdentityStore in this emulator reports success regardless of which store id it names, and no subsequent read can show the configuration it claims to have written.
Fix: the UpdateIdentityStore handler must resolve the addressed identity store against the stores the account HAS (the identity_center submodule of the crate's state module already answers which stores exist) and raise ResourceNotFoundException before applying the payload.
Traces: identitystore-update-identity-store-api-source-ip-length-refused#task#1 (5 steps: also #task#4, identitystore-update-identity-store-empty-source-ip-list-refused#task#1, identitystore-update-identity-store-scim-source-ip-pattern-refused#task#1, identitystore-update-identity-store-source-ip-cidr-pattern-rejected#task#2).

Cause 2 of 4 — DeleteGroupMembership accepts a resource ARN from a FOREIGN PARTITION and reports success.
AWS: every id member of this API also accepts the resource's ARN (Smithy: ResourceId @pattern "^(arn:aws[a-z-]*:identitystore:::(user|group|membership)/)?..."), and an ARN whose partition is not the partition of the Region the call was made in is refused 400 ValidationException with Message "The partition in the resource arn [ <arn> ] does not match the partition of the AWS Region this API call was made in." Fixed text: "The partition in the resource arn [ ", " ] does not match the partition of the AWS Region this API call was made in." — note the spaces inside the brackets; variable part: the ARN exactly as the request supplied it.
Emulator: answers HTTP 200 with an empty body ({}, a successful DeleteGroupMembershipResponse) — status: expected 400, got 200. The ARN's partition is never compared; the id simply resolves to nothing and the delete is treated as idempotently done.
Why: a cross-partition id — the classic copy/paste between an aws-cn/aws-us-gov and a commercial console — is reported as deleted instead of refused, so a client concludes a membership it never addressed is gone.
Fix: the shared identifier resolution in the crate's state module (every id member also accepts the resource's ARN) must compare the ARN's partition before resolving, and raise the ValidationException above; it is the same helper Cause 3 reaches.
Traces: identitystore-delete-group-membership-id-length-bounds#task#8.

Cause 3 of 4 — CreateGroupMembership turns the same unchecked foreign-partition ARN into the wrong error.
AWS: refuses with 400 ValidationException and the same partition message, naming the ARN from the request: "The partition in the resource arn [ arn:aws-abcde-abcde-abcde:identitystore:::membership/<uuid> ] does not match the partition of the AWS Region this API call was made in."
Emulator: refuses with the right status (400) but as ResourceNotFoundException with Message "Group not found" — $.__type: expected ValidationException, got ResourceNotFoundException. Having skipped the partition check it falls through to a lookup miss.
Why: the client is told the group does not exist, which invites a create/retry loop, instead of being told its ARN belongs to another partition; error-code-based handling (NotFound vs Validation) branches the wrong way.
Fix: same helper as Cause 2 — the partition comparison must happen in identifier resolution, ahead of the group lookup, for every operation that accepts an ARN-form id.
Traces: identitystore-group-membership-group-id-length-bound#task#5.

Cause 4 of 4 — DescribeUser ignores an unsupported Extensions name instead of refusing it.
AWS: DescribeUser naming an extension that the service does not support is refused 400 ValidationException with Message "Request contains unsupported extension name. Please validate your request." — that whole sentence is fixed text, with no variable part (it does not echo the offending name). Smithy: DescribeUser.Extensions -> ExtensionNames, @length 1..10, @uniqueItems; the only supported extension namespace is the one the model documents.
Emulator: answers HTTP 200 with the user record and no error — status: expected 400, got 200, with $.__type, $.Message and $.RequestId all missing. The Extensions member is accepted and silently ignored.
Why: a client asking for an extension it misspelled gets a response that looks complete but carries none of the requested data, so the omission is read as "this user has no such attributes" rather than "your request was invalid".
Fix: the DescribeUser handler's validation of the Extensions member — reject any name outside the supported set before serving the record. Related but NOT covering this: open issue 20261126T182946Z-identitystore-createuser-validation.md reports that CreateUser PERSISTS extensions under any name; this cause is the read side (DescribeUser), a different handler and a different refusal.
Traces: identitystore-describe-user-extensions-count-bounds#task#7.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up). Four mismatch clusters:

1. service=identitystore|UpdateIdentityStore|status=400->200|keys=$.Message,$.ResourceId,$.ResourceType,$.__type,status — fixture identitystore-update-identity-store-api-source-ip-length-refused step task#1, 5 steps affected.
   status: expected 400, got 200
   $.__type: missing (expected 'ResourceNotFoundException', got None)
   $.Message: missing (expected 'IdentityStore not present for IdentityStoreId: d-689f4b702e', got None)
   $.ResourceId: missing (expected 'd-689f4b702e', got None)
   $.ResourceType: missing (expected 'IDENTITY_STORE', got None)
   (d-689f4b702e is the id the request carried in this recording; the requirement is that the refusal echoes the requested id, not that value.)

2. service=identitystore|DeleteGroupMembership|status=400->200|keys=$,status — fixture identitystore-delete-group-membership-id-length-bounds step task#8.
   status: expected 400, got 200
   $: empty_body (expected {'__type': 'ValidationException', 'Message': 'The partition in the resource arn [ arn:aws-abcde-abcde-abcde:identitystore:::membership/ffffffffff-ffffffff-ffff-ffff-ffff-ffffffffffff ] does not match the partition of the AWS Region this API call was made in.', 'RequestId': '<shaped-not-asserted>'}, got {})

3. service=identitystore|CreateGroupMembership|status=400->400|keys=$.Message,$.__type — fixture identitystore-group-membership-group-id-length-bound step task#5.
   $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
   $.Message: expected 'The partition in the resource arn [ arn:aws-abcde-abcde-abcde:identitystore:::membership/a0b1c2d3e4-0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0 ] does not match the partition of the AWS Region this API call was made in.', got 'Group not found'

4. service=identitystore|DescribeUser|status=400->200|keys=$.Message,$.RequestId,$.__type,status — fixture identitystore-describe-user-extensions-count-bounds step task#7.
   status: expected 400, got 200
   $.__type: missing (expected 'ValidationException', got None)
   $.Message: missing (expected 'Request contains unsupported extension name. Please validate your request.', got None)
   $.RequestId: missing (expected '<shaped-not-asserted>', got None)

Model reference (services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json): ResourceId's @pattern admits the ARN form "arn:aws[a-z-]*:identitystore:::(user|group|membership)/...", so a foreign-partition ARN passes the syntactic check and must be refused semantically; ResourceNotFoundException carries ResourceType (enum USER|GROUP|IDENTITY_STORE), ResourceId, Message, RequestId.

## Steps to Reproduce
1. Resolve the IdentityStoreId (sso-admin ListInstances) — call it <store>.
2. Cause 1: identitystore UpdateIdentityStore(IdentityStoreId="d-689f4b702e" (any id that is not <store>), NetworkConfiguration={ApiAllowSourceIps:["10.0.0.0/8"]}). Observed: HTTP 200 success. Expected: HTTP 400 ResourceNotFoundException, Message "IdentityStore not present for IdentityStoreId: d-689f4b702e", ResourceId "d-689f4b702e", ResourceType "IDENTITY_STORE".
3. Cause 2: identitystore DeleteGroupMembership(IdentityStoreId=<store>, MembershipId="arn:aws-abcde-abcde-abcde:identitystore:::membership/ffffffffff-ffffffff-ffff-ffff-ffff-ffffffffffff"). Observed: HTTP 200, empty body. Expected: HTTP 400 ValidationException with the partition message naming that ARN.
4. Cause 3: identitystore CreateGroupMembership(IdentityStoreId=<store>, GroupId="arn:aws-abcde-abcde-abcde:identitystore:::membership/<uuid>", MemberId={UserId:<existing user>}). Observed: HTTP 400 ResourceNotFoundException "Group not found". Expected: HTTP 400 ValidationException with the partition message naming that ARN.
5. Cause 4: CreateUser a user, then identitystore DescribeUser(IdentityStoreId=<store>, UserId=<id>, Extensions=["aws:identitystore:notarealextension"]). Observed: HTTP 200 with the user record. Expected: HTTP 400 ValidationException "Request contains unsupported extension name. Please validate your request."
