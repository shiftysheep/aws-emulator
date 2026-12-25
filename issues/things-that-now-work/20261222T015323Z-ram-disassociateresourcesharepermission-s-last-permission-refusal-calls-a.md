Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ram.disassociate-last-permission-from-share-rejected
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram.disassociate-last-permission-from-share-rejected|run#21|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 974c5d361e148828ea097159876ae1a0bd5c4f15

# ram DisassociateResourceSharePermission's last-permission refusal calls a customer-managed permission "the default permission"

> _Note: this issue was identified against the code base at commit `974c5d361e148828ea097159876ae1a0bd5c4f15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateResourceSharePermission

## Description
One net-new root cause in RAM's permission-association path.

Cause 1 of 1: DisassociateResourceSharePermission refuses to detach the only permission a share's resources depend on with the right error class but the wrong message text — it hard-codes the word "default" into the sentence even when the sole attached permission is a customer-managed one that replaced the AWS-managed default. Failing check id: ram.disassociate-last-permission-from-share-rejected.

AWS: Smithy DisassociateResourceSharePermission takes required resourceShareArn and permissionArn and models InvalidParameterException (awsQueryError InvalidParameter, httpError 400) among its errors; it does not model a separate error for the last-permission case. Recorded behavior: removing the only permission attached for a resource type the share actually holds is refused 400 InvalidParameterException with the message "The permission <permissionArn> cannot be disassociated because it is the last permission being used by resources of type <resourceType> in the share." The fixed text is "The permission " ... " cannot be disassociated because it is the last permission being used by resources of type " ... " in the share."; the only variable parts are <permissionArn>, taken verbatim from the request's permissionArn, and <resourceType>, taken from the permission's/share's resource type in emulator state (here codebuild:Project). AWS says "The permission", with no qualifier, regardless of whether the attached permission is AWS-managed or customer-managed.

Emulator: same HTTP status (400) and same error code (InvalidParameterException), but the message is "The default permission <permissionArn> cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share." — the word "default" is inserted before "permission". The permission named in that message is the customer-managed permission the check created and associated with replace=true, so the emulator both diverges from AWS's fixed text and asserts a property (default/AWS-managed) that is false for the permission it names.

Why: a client or operator matching RAM's documented refusal sentence (or parsing it to extract the blocking permission ARN and resource type) does not match the emulator's text, and a human reading it is told the blocking permission is the service default when it is in fact their own customer-managed permission — so the remediation they derive (restore/replace the default) is the wrong one. The error code and status being right means the divergence is invisible to code that only switches on the code, and surfaces only in logs and message-matching tests.

Fix: the message template in the last-permission guard of the DisassociateResourceSharePermission handler in the ram crate (the permission-association handler/validation that raises InvalidParameterException for this case) — emit "The permission " with no qualifier and keep the permission ARN from the request and the resource type from state as the only interpolated values.

Traces: ram.disassociate-last-permission-from-share-rejected (the check's positive controls all pass: the project associates ASSOCIATED, the AWS-managed default AWSRAMDefaultPermissionCodeBuildProject attaches, the customer-managed permission replaces it, and only the refusal's message diverges).

Related open issues do not cover this: 20261218T020231Z-ram-refusal-error-codes-and-messages-diverge-from.md clusters RAM refusals that answer the generic Smithy ValidationException instead of a modeled RAM error on GetResourceShareAssociations/GetResourceShares/ListPendingInvitationResources/ListPermissionAssociations/ListPermissions/CreatePermission/GetPermission/GetResourcePolicies — here the modeled error IS raised and only the sentence is wrong, and DisassociateResourceSharePermission is not among its causes. The ram ListPermissions resourceOwner issues and 20261219T205744Z-ram-createpermission-refuses-an-out-of-enum-permissiontemplateparameters.md are unrelated operations.

## Evidence
Check ram.disassociate-last-permission-from-share-rejected, DisassociateResourceSharePermission, 400 InvalidParameterException vs 400 InvalidParameterException (code and status match):

Expected Error.Message (AWS): "The permission arn:aws:ram:<region>:<account>:permission/<name> cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share."
Actual Error.Message (emulator): "The default permission arn:aws:ram:us-west-2:000000000000:permission/sim2real-ram-cmp-5f8ab8a0d881 cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share."

Assertion raised: AssertionError: unexpected message 'The default permission arn:aws:ram:us-west-2:000000000000:permission/sim2real-ram-cmp-5f8ab8a0d881 cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share.'

Fixed text vs variable parts: everything except the permission ARN and the resource type is fixed text; the ARN comes from the request's permissionArn and the resource type from the permission/share in state. The emulator's extra word "default" is inside the fixed text, and is additionally untrue of the named permission (a customer-managed permission created by CreatePermission and attached with AssociateResourceSharePermission replace=true, not the AWS-managed default). Region, account id and the generated permission name shown above are environment values, not requirements.

## Steps to Reproduce
1. CreatePermission(name=<unique>, resourceType="codebuild:Project", policyTemplate={"Effect":"Allow","Action":["codebuild:BatchGetProjects"]}) -> customer-managed permission ARN P.
2. Create a CodeBuild project (with an IAM service role assumable by codebuild.amazonaws.com) -> project ARN R.
3. CreateResourceShare(name=<unique>, resourceArns=[R]) -> share ARN S; wait until the resource association for R is ASSOCIATED and ListResourceSharePermissions(S) shows arn:aws:ram::aws:permission/AWSRAMDefaultPermissionCodeBuildProject ASSOCIATED.
4. AssociateResourceSharePermission(resourceShareArn=S, permissionArn=P, replace=True); wait until ListResourceSharePermissions(S) shows exactly P, ASSOCIATED.
5. DisassociateResourceSharePermission(resourceShareArn=S, permissionArn=P) -> the call is refused 400 InvalidParameterException (correct), but Error.Message reads "The default permission P cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share." instead of AWS's "The permission P cannot be disassociated because it is the last permission being used by resources of type codebuild:Project in the share."
