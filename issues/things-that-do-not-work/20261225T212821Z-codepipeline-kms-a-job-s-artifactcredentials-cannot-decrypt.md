Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key
Issue-Key: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key|run#41|AssertionError|assert status == "Succeeded", (
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.kms#TrentService
Issue-Commit: a01a31933ed0f24a3db36d7de2f0276c720d8416

# codepipeline__kms: a job's artifactCredentials cannot decrypt the input artifact when the artifactStore encryptionKey is an alias ARN — AccessDenied on kms:Decrypt fails the Invoke/AWS/Lambda action

> _Note: this issue was identified against the code base at commit `a01a31933ed0f24a3db36d7de2f0276c720d8416`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobDetails

## Description
Cause 1 of 1 — the temporary session CodePipeline hands a job worker in JobData.artifactCredentials is not authorized to decrypt the artifact it is handed, when the pipeline's artifactStore encryptionKey is declared as a KMS **alias ARN**.

Failing check: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key.

AWS: Smithy (com.amazonaws.codepipeline): ArtifactStore.encryptionKey : EncryptionKey { id (required, @length 1..400), type (required, EncryptionKeyType) }; EncryptionKey.id documentation — "The ID used to identify the key. For an Amazon Web Services KMS key, you can use the key ID, the key ARN, or the alias ARN" (note: "Aliases are recognized only in the account that created the KMS key"). JobData.artifactCredentials : AWSSessionCredentials {accessKeyId, secretAccessKey, sessionToken} — "temporary credentials that are issued by Amazon Web Services Secure Token Service (STS). They can be used to access input and output artifacts in the S3 bucket used to store artifacts". So on AWS the artifact-store key may be named by alias ARN; the alias is resolved to its target key, the artifact is written SSE-KMS under that target key, and the session minted for the job worker is scoped so that the worker's GetObject on the input artifact succeeds — i.e. the scoped-down session policy permits kms:Decrypt on the alias's TARGET key ARN, not on the alias ARN as written. The pipeline's service role in this scenario already allows kms:Decrypt/GenerateDataKey/DescribeKey on the target key ARN.

Emulator: recorded behavior only — the artifact store's encryptionKey is stored and read back correctly as the alias ARN (that assertion passes), the Source/AWS/S3 action 'Fetch' succeeds, and the Invoke/AWS/Lambda action 'Inspect' is dispatched with artifactCredentials. The worker's GetObject with those credentials is then refused and the action ends Failed with errorDetails {code: 'JobFailed'} carrying the worker's relay of the S3 refusal, so the whole execution ends 'Failed' instead of 'Succeeded'. The refusal text the worker relayed is: "An error occurred (AccessDenied) when calling the GetObject operation: User: arn:aws:sts::<account-id>:federated-user/<session-name> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account-id>:key/<key-id> because no session policy allows the kms:Decrypt action". Fixed text of that message: "User: ", " is not authorized to perform: kms:Decrypt on resource: ", " because no session policy allows the kms:Decrypt action"; the variable parts are the federated-user ARN of the minted session and the artifact key's ARN (both per-run values, not requirements). The salient fact is the clause "no session policy allows the kms:Decrypt action": the scoped session the emulator mints for artifactCredentials carries no kms:Decrypt allow for the key the artifact is actually encrypted under. Hypothesis: the session policy is built from the declared encryptionKey.id verbatim (the alias ARN) rather than from the key the alias resolves to, so the authorization check against the resolved key ARN (arn:...:key/<uuid>) finds no matching allow.

Why: a client that encrypts its artifact store with a customer-managed key named by alias ARN (the form AWS's own documentation offers, and the form that lets a key be rotated behind a stable name) cannot run ANY job-worker action: every Invoke/Lambda and custom action that reads its input artifact with the credentials CodePipeline gave it is denied, so the execution fails on the first worker action. The failure is not attributable from the client side — the service role's own kms:Decrypt grant on the key is present and correct.

Fix: the job-dispatch path that mints JobData.artifactCredentials (GetJobDetails / PollForJobs and the Lambda-invoke dispatcher) and the scoped-down session policy it attaches: the artifact store's encryptionKey.id must be resolved through KMS alias lookup to the target key ARN before the session's kms:Decrypt/kms:GenerateDataKey grant is written, so the grant names the key the artifact is actually encrypted under.

Traces: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key.

## Evidence
AssertionError: expected the execution to succeed, got 'Failed'; actions: [('Inspect', 'Failed', {'externalExecutionId': '<fn-name>', 'externalExecutionSummary': "ClientError: An error occurred (AccessDenied) when calling the GetObject operation: User: arn:aws:sts::<account-id>:federated-user/<session-name> is not authorized to perform: kms:Decrypt on resource: arn:aws:kms:<region>:<account-id>:key/<key-id> because no session policy allows the kms:Decrypt action", 'errorDetails': {'code': 'JobFailed', 'message': '<the same text>'}}), ('Fetch', 'Succeeded', {'externalExecutionId': '<s3-version-id>', 'externalExecutionSummary': 'Amazon S3 version id: <s3-version-id>'})]

Expected: the execution reaches 'Succeeded'; the Inspect action's outputVariables report digest == sha256 of the source object's bytes, keyType 'KMS' and keyId equal to the alias ARN as declared; HeadObject on the artifact reports ServerSideEncryption 'aws:kms' with SSEKMSKeyId equal to the ARN of the key the alias targets.

Actual: the Lambda worker's GetObject through JobData.artifactCredentials is refused with AccessDenied / kms:Decrypt "because no session policy allows the kms:Decrypt action", the Inspect action ends Failed (errorDetails.code 'JobFailed'), and the execution ends 'Failed'. GetPipeline's read-back of encryptionKey == {'id': <alias ARN>, 'type': 'KMS'} is correct, and the source stage succeeded, so the divergence is confined to the authorization of the minted artifact session against an alias-named artifact key. Account ids, region, key uuid, session name, bucket/function/pipeline names and the S3 version id above are per-run values.

## Steps to Reproduce
1. kms:CreateKey, then CreateAlias(AliasName='alias/<name>', TargetKeyId=<key id>); form the alias ARN arn:aws:kms:<region>:<account>:alias/<name>.
2. Create a versioned S3 bucket and PutObject a zip at 'in/source.zip'.
3. Create an IAM role for lambda.amazonaws.com allowing codepipeline:PutJobSuccessResult/PutJobFailureResult, and a python3.13 function whose handler reads event['CodePipeline.job'], builds a boto3 session from data['artifactCredentials'] and calls GetObject on data['inputArtifacts'][0]['location']['s3Location'], reporting success with the body's sha256 or failure with the exception.
4. Create an IAM role for codepipeline.amazonaws.com allowing the bucket's s3 reads/writes, lambda:InvokeFunction on that function, and kms:Decrypt/GenerateDataKey/DescribeKey on the KEY ARN.
5. CreatePipeline (pipelineType V2, executionMode QUEUED) with artifactStore {type 'S3', location <bucket>, encryptionKey {id: <ALIAS ARN>, type: 'KMS'}}, stage 'Fetch' = one Source/AWS/S3 action (PollForSourceChanges 'false') producing artifact 'Fetched', stage 'Inspect' = one Invoke/AWS/Lambda action with configuration {'FunctionName': <fn>} and inputArtifacts [{'name': 'Fetched'}].
6. Poll GetPipelineExecution for the execution CreatePipeline starts until it is terminal, then ListActionExecutions for it — the Inspect action is 'Failed' with the AccessDenied/kms:Decrypt text above instead of 'Succeeded', and the execution is 'Failed' instead of 'Succeeded'.
