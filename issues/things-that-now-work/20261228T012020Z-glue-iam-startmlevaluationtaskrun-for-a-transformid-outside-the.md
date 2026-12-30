Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam.ml-evaluation-grant-scoped-to-one-transform-denies-other-ids-and-overlong-id-rejected
Issue-Key: glue__iam.ml-evaluation-grant-scoped-to-one-transform-denies-other-ids-and-overlong-id-rejected|run#33|AssertionError|assert (code, denied) == ("AccessDeniedException",
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0e89f43af3e107b7a0d15b6c8faf46c22a2feef1

# glue__iam: StartMLEvaluationTaskRun for a TransformId outside the caller's grant is answered by entity lookup (EntityNotFoundException) instead of IAM's AccessDeniedException

> _Note: this issue was identified against the code base at commit `0e89f43af3e107b7a0d15b6c8faf46c22a2feef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMLEvaluationTaskRun

## Description
Cause 1 of 1: a resource-scoped identity policy on an ML transform is not evaluated, so a call the caller is not authorized to make is answered with the lookup result instead of a denial.

AWS: Smithy: StartMLEvaluationTaskRun input {TransformId HashString @required, @length 1..255, printable pattern}; declared errors ConcurrentRunsExceededException, EntityNotFoundException, InvalidInputException, MLTransformNotReadyException, OperationTimeoutException (all client, httpError 400) and InternalServiceException (500) — AccessDeniedException is not in the operation's modelled list but is the service-common refusal IAM produces before the operation runs. Recorded behavior: a caller assuming a role whose inline policy allows glue:GetMLTransform and glue:StartMLEvaluationTaskRun on exactly one resource, 'arn:aws:glue:<region>:<account>:mlTransform/<grantedTransformId>', may start an evaluation of THAT transform (answered on its merits — here MLTransformNotReadyException 'This operation can only be applied to a transform that is in a READY state', which the emulator now serves correctly) and is refused for every OTHER TransformId with 400 AccessDeniedException whose message is AWS's fixed 'User: <principal-arn> is not authorized to perform: glue:StartMLEvaluationTaskRun on resource: arn:aws:glue:<region>:<account>:mlTransform/<requestedTransformId> because no identity-based policy allows the glue:StartMLEvaluationTaskRun action' — fixed text with the principal taken from the caller's session, and the action and resource ARN taken from the request (the resource ARN is built from the TransformId AS SENT, including one that is 256 bytes long). Authorization is answered BEFORE both the TransformId length bound and the entity lookup: for a caller the grant does not cover, a 256-byte id is still AccessDeniedException, while for a caller whose grant covers every transform the same ids reach the operation itself — an unknown 255-byte id is EntityNotFoundException 'Cannot find MLTransform in account <accountId> with handle <transformId>' and a 256-byte id is ValidationException '1 validation error detected: Value '<value>' at 'transformId' failed to satisfy constraint: Member must have length less than or equal to 255'.

Emulator: the scoped caller's request for a TransformId outside its grant is answered 'EntityNotFoundException' with a message that contains no ' is not authorized to perform: ' clause at all — i.e. the request was dispatched to the operation and resolved by looking the transform up, with the caller's identity policy never consulted. The grant's resource scope is therefore unobservable: a caller granted one transform ARN is treated exactly like a caller granted every transform.

Why: a client validating least-privilege policies against the emulator sees a resource-scoped grant behave identically to an unscoped one, so an over-broad (or an insufficiently broad) policy ships and only fails in AWS; the refusal class is also wrong, so the caller's access-denied branch (re-assume, escalate, surface a permissions error) never fires and the failure is reported as 'no such transform' — which an operator will chase as a missing resource rather than a missing permission. Because authorization is skipped, the ordering guarantee that a denial precedes input validation is lost too: an id the caller may not touch is instead parsed, bounded and looked up.

Fix: the authorization stage of the Glue request pipeline — identity-policy evaluation against the request's action and the mlTransform resource ARN built from the TransformId as sent — must run before StartMLEvaluationTaskRun's handler, its TransformId length validation and its transform lookup. The open issue 20261216T225108Z-glue-iam-glue-ignores-iam-authorization-including-iam-passrole-and.md describes the same missing authorization stage for other Glue operations and lists this check in its trace ids, but it does NOT carry this failure: its replay key for this check is the earlier MLTransformNotReadyException assertion (which now passes), so the replay reports this failure as unowned and it must be closed on its own.

Traces: glue__iam.ml-evaluation-grant-scoped-to-one-transform-denies-other-ids-and-overlong-id-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 871/1018 passed; glue__iam 4/11 (7 failed), of which this is the only check with no 'OWNED by' owner and no 'ALREADY FILED' marker.

check_glue__iam_ml_evaluation_grant_scoped_to_one_transform_denies_other_ids_and_overlong_id_rejected.py line 185: `assert (code, denied) == ("AccessDeniedException", f"glue:StartMLEvaluationTaskRun on resource: {arn_of}{other}")` -> "AssertionError: a 255-byte id outside the grant was answered 'EntityNotFoundException', denying ''". The empty 'denied' is the message split on ' is not authorized to perform: ' coming back empty, i.e. the refusal carried no authorization clause.

The check reached that assertion only because the preceding steps now pass: the scoped caller reads its own transform (GetMLTransform -> Status NOT_READY) and starting an evaluation of the GRANTED transform is answered on its merits with MLTransformNotReadyException 'This operation can only be applied to a transform that is in a READY state'. So the grant is in effect for the allowed resource and only the per-resource denial is missing.

Not reached, and part of the same cause: the 256-byte id outside the grant must also be AccessDeniedException naming that id's ARN; with the unscoped caller the same 255-byte id must be EntityNotFoundException 'Cannot find MLTransform in account <accountId> with handle <transformId>' and the 256-byte id ValidationException '1 validation error detected: Value '<value>' at 'transformId' failed to satisfy constraint: Member must have length less than or equal to 255'; and GetMLTaskRuns on the granted transform must list no task runs afterwards. (Account ids, region, generated transform ids and session names in these strings are per-run values; the requirements are the error classes, the ordering and the fixed message text.)

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Create an S3 bucket with a CSV object, a glue.amazonaws.com service role that can read it, a database and an EXTERNAL_TABLE over the object; CreateMLTransform(InputRecordTables=[that table], Parameters={TransformType:'FIND_MATCHES', FindMatchesParameters:{PrimaryKeyColumnName:'vendor_id'}}, Role=<service role>) and keep its TransformId.
3. Create a second role trusted by arn:aws:iam::<account>:root with ONE inline statement: Allow ['glue:GetMLTransform','glue:StartMLEvaluationTaskRun'] on 'arn:aws:glue:<region>:<account>:mlTransform/<that TransformId>'. sts:AssumeRole it and build a Glue client from the returned credentials.
4. With that client: start_ml_evaluation_task_run(TransformId=<granted id>) — answered on the transform's merits (MLTransformNotReadyException). Then start_ml_evaluation_task_run(TransformId='tfm' + '0'*252) and again with one more '0' (256 bytes): expect 400 AccessDeniedException whose message denies 'glue:StartMLEvaluationTaskRun on resource: arn:aws:glue:<region>:<account>:mlTransform/<the id as sent>'; observed EntityNotFoundException with no authorization clause.
5. With the unscoped admin client, repeat both ids: expect EntityNotFoundException for the 255-byte one and ValidationException for the 256-byte one.
6. Re-replay glue__iam.ml-evaluation-grant-scoped-to-one-transform-denies-other-ids-and-overlong-id-rejected to confirm.
