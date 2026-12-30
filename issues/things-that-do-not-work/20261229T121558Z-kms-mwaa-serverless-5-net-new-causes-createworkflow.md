Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__mwaa-serverless.create-workflow-caller-without-kms-create-grant-rejected kms__mwaa-serverless.create-workflow-key-policy-without-logs-statement-rejected kms__mwaa-serverless.create-workflow-kms-alias-arn-as-key-id-rejected kms__mwaa-serverless.customer-managed-key-workflow-grants-scoped-to-workflow-arn-and-retired-on-delete kms__mwaa-serverless.workflow-task-reads-variable-from-secret-encrypted-with-customer-managed-key
Issue-Key: kms__mwaa-serverless.create-workflow-caller-without-kms-create-grant-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kms__mwaa-serverless.create-workflow-key-policy-without-logs-statement-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kms__mwaa-serverless.create-workflow-kms-alias-arn-as-key-id-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: kms__mwaa-serverless.customer-managed-key-workflow-grants-scoped-to-workflow-arn-and-retired-on-delete|_until#38|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {got!r}")
Issue-Key: kms__mwaa-serverless.workflow-task-reads-variable-from-secret-encrypted-with-customer-managed-key|run#26|AssertionError|assert detail["RunState"] == "SUCCESS", (
Issue-Finder-Service: com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# kms__mwaa-serverless: 5 net-new causes — CreateWorkflow accepts every refused customer-managed-key configuration (no kms:CreateGrant, Logs-less key policy, alias ARN as KmsKeyId), mints no KMS grant for a CMK workflow, and a task reading a CMK-encrypted secret fails its run

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow

## Description
Five net-new root causes in the mwaa-serverless customer-managed-key (CMK) path, all observed under the kms__mwaa-serverless group (0/5).

Shared AWS model reference for causes 1-3 (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): CreateWorkflow models AccessDeniedException (403) and ValidationException (400) among its errors; EncryptionConfiguration.Type is a required enum of AWS_MANAGED_KEY | CUSTOMER_MANAGED_KEY and KmsKeyId is documented as "The ID or ARN of the Amazon Web Services KMS key to use for encryption. Required when Type is CUSTOMER_MANAGED_KEY". The specific refusal wording is recorded behavior only and is reproduced per cause below.

Cause 1 of 5: CreateWorkflow with EncryptionConfiguration {Type: CUSTOMER_MANAGED_KEY, KmsKeyId: <key ARN>} succeeds for a caller whose identity policy does NOT allow kms:CreateGrant on that key, instead of refusing it.
Failing check: kms__mwaa-serverless.create-workflow-caller-without-kms-create-grant-rejected
AWS: the call is refused HTTP 403 AccessDeniedException. Fixed text: "User: <caller principal ARN> is not authorized to perform: kms:CreateGrant on resource: <key ARN> because no identity-based policy allows the kms:CreateGrant action." followed by " Go to <...authorization id: <id> ...>". The variable parts are the caller's assumed-role session ARN (arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>, taken from the signing identity), the key ARN from the request's KmsKeyId, and a per-request authorization id and request id in the trailing "Go to" clause (those two are per-run values, not part of the template). Once kms:CreateGrant is allowed the same request must succeed and GetWorkflow must report EncryptionConfiguration {Type: CUSTOMER_MANAGED_KEY, KmsKeyId: <key ARN>}.
Emulator: HTTP 200 with a WorkflowArn, CreatedAt, RevisionId, WorkflowStatus 'READY', WorkflowVersion, IsLatestVersion — the caller's kms:CreateGrant authorization is never evaluated.

Cause 2 of 5: CreateWorkflow with a CMK whose key policy carries no statement permitting CloudWatch Logs to use the key succeeds instead of being refused.
Failing check: kms__mwaa-serverless.create-workflow-key-policy-without-logs-statement-rejected
AWS: refused HTTP 403 AccessDeniedException with the fixed message "Access denied to logGroup or KmsKey" (no variable parts). The refused workflow must not appear in ListWorkflows, while the control workflow created with a Logs-enabled key policy must.
Emulator: HTTP 200 with WorkflowStatus 'READY'; the key policy is never read, so a key CloudWatch Logs cannot use is accepted.

Cause 3 of 5: CreateWorkflow accepts a KMS *alias* ARN (arn:aws:kms:<region>:<account>:alias/<name>) as EncryptionConfiguration.KmsKeyId instead of refusing it.
Failing check: kms__mwaa-serverless.create-workflow-kms-alias-arn-as-key-id-rejected
AWS: refused HTTP 400 ValidationException with the fixed message "Invalid logGroupName or KmsKeyId" (no variable parts). The refused workflow must not appear in ListWorkflows.
Emulator: HTTP 200 with WorkflowStatus 'READY'; KmsKeyId is accepted without being constrained to a key id or key ARN.

Cause 4 of 5: a workflow created with a CMK mints no KMS grant on that key, so kms.ListGrants(KeyId) stays empty and nothing is there to be retired when the workflow is deleted.
Failing check: kms__mwaa-serverless.customer-managed-key-workflow-grants-scoped-to-workflow-arn-and-retired-on-delete
AWS: recorded behavior only — creating a CMK-encrypted workflow creates one or more KMS grants on the key whose GrantConstraints are scoped to the workflow ARN (the kms:EncryptionContext constraint naming the workflow), and DeleteWorkflow retires them. ListGrants on the key therefore returns a grant constrained to the workflow ARN while the workflow lives and none after it is deleted.
Emulator: kms.ListGrants(KeyId=<CMK>) returns [] for the whole polling window after a CMK-encrypted workflow is created ('a grant constrained to the workflow ARN not reached in 5s; last read []'), so neither the grant's scoping nor its retirement on delete is observable.

Cause 5 of 5: a workflow run whose task compares an Airflow variable backed by a Secrets Manager secret encrypted with a CMK ends FAILED instead of SUCCESS.
Failing check: kms__mwaa-serverless.workflow-task-reads-variable-from-secret-encrypted-with-customer-managed-key
AWS: recorded behavior only — the run reaches RunDetail.RunState 'SUCCESS' (WorkflowRunDetail.ErrorMessage "is null if the workflow run completed successfully"), because the worker decrypts the secret through the CMK and the comparison task succeeds.
Emulator: RunDetail.RunState 'FAILED' with ErrorMessage 'Task "compare" of this workflow definition did not complete successfully.'

Why: a client cannot tell a valid CMK configuration from an invalid one — three distinct configurations AWS rejects at create time (an unauthorised caller, a key CloudWatch Logs may not use, an alias ARN) all come back READY, so a workflow that could never run on AWS looks healthy, and a least-privilege rollout gets no feedback that kms:CreateGrant is missing. Because no grant is minted, a security reviewer auditing which principals may use the key sees nothing, and a key-deletion safety check that looks for live grants wrongly reports the key unused. Finally, any workflow that actually reads a CMK-encrypted secret fails, so the whole CMK data path is unusable.

Fix: CreateWorkflow's validation and authorization in the mwaa-serverless service crate (the EncryptionConfiguration admission check: KmsKeyId must be a key id or key ARN, the key's policy must permit CloudWatch Logs, and the caller must be authorized for kms:CreateGrant on it), the CMK grant lifecycle in that crate's state (mint grants constrained to the workflow ARN on create, retire them on DeleteWorkflow), and the run-execution path that must decrypt a CMK-encrypted Secrets Manager value for a task.

Traces: the five failing check ids listed per cause above.

## Evidence
Cause 1 — expected AccessDeniedException 403, got 200:
  File "check_kms__mwaa_serverless_create_workflow_caller_without_kms_create_grant_rejected.py", line 334, in run
    code, message = _refusal(lambda: author.create_workflow(**request))
  AssertionError: expected a refusal, but the call succeeded: {'WorkflowArn': 'arn:aws:airflow-serverless:us-west-2:000000000000:workflow/...', 'WorkflowStatus': 'READY', 'IsLatestVersion': True, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Check assertion: got == ("AccessDeniedException", f"User: {session_arn} is not authorized to perform: kms:CreateGrant on resource: {key_arn} because no identity-based policy allows the kms:CreateGrant action.") with a trailing " Go to ... authorization id: <id> ..." clause.

Cause 2 — expected AccessDeniedException 403 'Access denied to logGroup or KmsKey', got 200:
  File "check_kms__mwaa_serverless_create_workflow_key_policy_without_logs_statement_rejected.py", line 290, in run
  AssertionError: expected a refusal, but the call succeeded: {'WorkflowArn': 'arn:aws:airflow-serverless:us-west-2:000000000000:workflow/...-bare-...', 'WorkflowStatus': 'READY', ... 'HTTPStatusCode': 200}
  Check assertion: got == ("AccessDeniedException", "Access denied to logGroup or KmsKey").

Cause 3 — expected ValidationException 400 'Invalid logGroupName or KmsKeyId', got 200:
  File "check_kms__mwaa_serverless_create_workflow_kms_alias_arn_as_key_id_rejected.py", line 297, in run
  Check assertion: got == ("ValidationException", "Invalid logGroupName or KmsKeyId"); the emulator accepted the alias-ARN workflow with WorkflowStatus 'READY'.

Cause 4 — no grant on the CMK:
  File "check_kms__mwaa_serverless_customer_managed_key_workflow_grants_scoped_to_workflow_arn_and_retired_on_delete.py", line 280, in run
    grants = _until(...)
  AssertionError: a grant constrained to the workflow ARN not reached in 5s; last read []

Cause 5 — CMK-encrypted secret read fails the run:
  File "check_kms__mwaa_serverless_workflow_task_reads_variable_from_secret_encrypted_with_customer_managed_key.py", line 336, in run
    assert detail["RunState"] == "SUCCESS", (
  AssertionError: run state 'FAILED', error 'Task "compare" of this workflow definition did not complete successfully.'; expected SUCCESS

Suite context: kms__mwaa-serverless 0/5 (0%).

## Steps to Reproduce
Common setup: s3.CreateBucket(<bucket>) + PutObject a one-BashOperator YAML definition; logs.CreateLogGroup(<group>); iam.CreateRole trusting airflow-serverless.amazonaws.com with s3:GetObject and logs:PutLogEvents; kms.CreateKey with a policy granting the account root and (where stated) logs.<region>.amazonaws.com use of the key.

Cause 1: create an IAM role 'workflow-author' whose identity policy allows airflow-serverless:CreateWorkflow, iam:PassRole and s3 reads but NOT kms:CreateGrant; assume it and call mwaa-serverless.CreateWorkflow(..., EncryptionConfiguration={'Type':'CUSTOMER_MANAGED_KEY','KmsKeyId':<key ARN>}) -> observe HTTP 200 READY instead of AccessDeniedException 403. Then attach kms:CreateGrant and repeat: the call must now succeed and GetWorkflow must report the CMK configuration.

Cause 2: kms.CreateKey with a key policy containing NO statement for logs.<region>.amazonaws.com; CreateWorkflow(..., LoggingConfiguration={'LogGroupName':<group>}, EncryptionConfiguration={'Type':'CUSTOMER_MANAGED_KEY','KmsKeyId':<that key>}) -> observe HTTP 200 READY instead of AccessDeniedException 403 'Access denied to logGroup or KmsKey'; the refused name then appears in ListWorkflows.

Cause 3: kms.CreateAlias(AliasName='alias/<n>', TargetKeyId=<key>); CreateWorkflow(..., EncryptionConfiguration={'Type':'CUSTOMER_MANAGED_KEY','KmsKeyId':'arn:aws:kms:<region>:<account>:alias/<n>'}) -> observe HTTP 200 READY instead of ValidationException 400 'Invalid logGroupName or KmsKeyId'.

Cause 4: CreateWorkflow with a valid CMK; poll kms.ListGrants(KeyId=<key ARN>) -> empty, where AWS lists a grant whose GrantConstraints scope it to the WorkflowArn. Then DeleteWorkflow and re-list: nothing to observe being retired.

Cause 5: secretsmanager.CreateSecret(..., KmsKeyId=<CMK>) holding the expected value; CreateWorkflow with the Secrets Manager worker backend and that CMK; StartWorkflowRun; poll GetWorkflowRun -> RunState 'FAILED' with ErrorMessage 'Task "compare" of this workflow definition did not complete successfully.' instead of 'SUCCESS'.
