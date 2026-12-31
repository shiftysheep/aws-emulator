Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update
Issue-Key: mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected|_listed_names#29|AssertionError|raise AssertionError("ListWorkflows paging did not finish within the budget")
Issue-Key: mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected|_listed_names#37|AssertionError|raise AssertionError("ListWorkflows paging did not finish within the budget")
Issue-Key: mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update|run#29|AssertionError|assert seen == first, f"after the first run the task copied {seen!r}, expected the stored value {first!r}"
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.mwaaserverless#AmazonMWAAServerless com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: a8e8c5a527d1f53059923b300777609f9b4ecf95

# mwaa-serverless__secretsmanager: 2 net-new causes — ListWorkflows never ends its pagination (a NextToken is returned on every page), and a workflow run reports SUCCESS without resolving its Secrets Manager backend variable or executing its task

> _Note: this issue was identified against the code base at commit `a8e8c5a527d1f53059923b300777609f9b4ecf95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkflows

## Description
Two net-new root causes under the mwaa-serverless__secretsmanager group (1/4 passing). Neither is covered by an existing issue: the open issue 20261229T121558Z-mwaa-serverless-s3-3-net-new-causes-a.md reports the same family of run-execution gap for the mwaa-serverless__s3 group (S3 side effects of a run), and 20261202T183718Z-logs-mwaa-serverless-a-started-workflow-run-is.md reports runs that never LEAVE 'STARTING'; neither carries the replay keys of these checks, and cause 2 here is observed through the Secrets Manager backend path (Airflow variable lookup + PutSecretValue), which neither covers. Cause 1 is unrelated to both.

Cause 1 of 2: ListWorkflows returns a NextToken on every response, so paging never terminates.
Failing checks: mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected, mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected
AWS: Smithy (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): ListWorkflows is @paginated(inputToken: "NextToken", outputToken: "NextToken", pageSize: "MaxResults", items: "Workflows"); output member Workflows is required, NextToken is OPTIONAL. AWS omits NextToken from the response that carries the last page, which is the only signal a paging client has that the listing is complete; a NextToken handed back in the next request returns the FOLLOWING page, never the same page again. With a handful of workflows in the account the first response already carries no NextToken.
Emulator: every ListWorkflows response carries a NextToken, including the response that returns the final (or only) page, so a client that loops "while NextToken" never exits. Both checks list workflows by a name stem after a refused CreateWorkflow; the loop ran until the check's ~900 s budget was exhausted and failed with 'ListWorkflows paging did not finish within the budget'. The refusal assertions that precede the listing in both checks passed, so the control-plane validation is correct and only the listing diverges.
Why: boto3's standard paginator (client.get_paginator('list_workflows')) and any hand-written "page until NextToken is absent" loop become infinite loops against the emulator — the caller issues requests forever and can never obtain the complete workflow list, nor assert that a workflow is absent. Code that merely takes the first page is unaffected, which is why single-service mwaa-serverless checks pass.
Fix: the ListWorkflows handler's pagination in the mwaa-serverless service crate — emit NextToken only when workflows remain beyond the page returned (i.e. when the cursor has not reached the end of the ordered workflow set), and resolve an inbound NextToken to the position AFTER the last item already returned.
Traces: the two failing check ids above.

Cause 2 of 2: a workflow run reaches RunState 'SUCCESS' without executing its task, so the Secrets Manager backend variable is never resolved and the task's PutSecretValue never happens.
Failing check: mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update
AWS: recorded behavior only (the model states WorkflowRunDetail.RunState is "The current execution state of the workflow run" and ErrorMessage "is null if the workflow run completed successfully"; nothing in the model describes task execution). The recording shows: a workflow whose Environment.Variables set AIRFLOW__WORKERS__SECRETS_BACKEND to the Secrets Manager backend class resolves Variable.get("release_tag") out of the secret <variables_prefix>/release_tag at each lookup under the execution role, and the task's own boto3 PutSecretValue lands on the sink secret — so after the first run the sink holds the value stored in the variable secret, and after PutSecretValue changes that variable secret the NEXT run of the same, unchanged workflow version (same WorkflowVersion, no UpdateWorkflow) copies the NEW value.
Emulator: the run is reported terminal with RunState 'SUCCESS' (GetWorkflowRun, HTTP 200), but no task ran: the sink secret still holds its initial 'unset' after the run finished — AssertionError "after the first run the task copied 'unset', expected the stored value 'first-<hex>'". Because the task never executes, neither the per-lookup Secrets Manager resolution nor the "new secret value reaches the next run without a workflow update" behavior is observable at all.
Why: a client gets a green run with none of its work done — the Airflow variable is never read from Secrets Manager and the task's writes never land. A pipeline that gates a downstream step on RunState == 'SUCCESS' proceeds on data that was never produced, and the documented operational contract "rotate the secret, the next run picks it up" cannot be exercised or verified against the emulator.
Fix: the workflow-run execution path and run-state derivation in the mwaa-serverless service crate — a run must execute the tasks of the definition snapshot under the execution role (resolving Airflow variables through the configured secrets backend at each lookup, so a PutSecretValue between runs is visible to the next run) and derive the terminal RunState from the task outcomes, instead of reporting SUCCESS unconditionally with no execution.
Traces: the failing check id above.

## Evidence
Cause 1 — ListWorkflows paging never terminates (2 checks, all calls HTTP 200):
  File "check_mwaa_serverless__secretsmanager_second_secrets_backend_setting_reserved_rejected.py", line 90, in run
    assert _listed_names(ctx, flows, stem) == {f"{stem}-a"}, "the refused workflow appears in ListWorkflows"
  File "check_mwaa_serverless__secretsmanager_second_secrets_backend_setting_reserved_rejected.py", line 119, in _listed_names
    raise AssertionError("ListWorkflows paging did not finish within the budget")
  AssertionError: ListWorkflows paging did not finish within the budget

  File "check_mwaa_serverless__secretsmanager_secrets_backend_variables_count_toward_fifty_variable_limit_rejected.py", line 98, in run
    assert _listed_names(ctx, flows, stem) == {f"{stem}-a"}, "the refused workflow appears in ListWorkflows"
  File "check_mwaa_serverless__secretsmanager_secrets_backend_variables_count_toward_fifty_variable_limit_rejected.py", line 127, in _listed_names
    raise AssertionError("ListWorkflows paging did not finish within the budget")
  AssertionError: ListWorkflows paging did not finish within the budget

The loop the checks run is exactly the documented paging contract:
    names, token = set(), None
    while budget_left:
        page = flows.list_workflows(**({"NextToken": token} if token else {}))
        names |= {w["Name"] for w in page.get("Workflows", [])}
        token = page.get("NextToken")
        if not token:
            return names
Expected (AWS): the loop ends on the first (or at most second) iteration because the response carrying the last page has no NextToken, and the returned set contains only the accepted workflow '<stem>-a' (the refused '<stem>-b' was never created).
Actual (emulator): a NextToken is present on every response, so the loop never reaches 'if not token'.
Note both checks reached this listing only AFTER their refusal assertions passed, i.e. CreateWorkflow correctly refused the reserved second backend key and the 51-variable Environment with ValidationException and the expected message — the only divergence in those two checks is the listing.

Cause 2 — a SUCCESS run that executed nothing:
  File "check_mwaa_serverless__secretsmanager_updated_backend_secret_reaches_next_run_without_workflow_update.py", line 101, in run
    assert seen == first, f"after the first run the task copied {seen!r}, expected the stored value {first!r}"
  AssertionError: after the first run the task copied 'unset', expected the stored value 'first-dd779c6d669b4b068d7e5c75f13c9f3a'
(the 'first-<hex>' value is this run's generated secret value; the requirement is that the sink holds whatever value the variable secret held when the run executed, not that literal string)
StartWorkflowRun returned a RunId and GetWorkflowRun reported RunDetail.RunState 'SUCCESS' (HTTP 200) before this assertion, so the run was reported complete while the sink secret read back its pre-run value 'unset' for the whole 60 s read window.
Expected (AWS): GetSecretValue on the sink secret returns the value the task copied out of the backend-resolved Airflow variable, and after PutSecretValue on the variable secret the next run of the same WorkflowVersion copies the new value.

Suite context: mwaa-serverless__secretsmanager 1/4 (25%).

## Steps to Reproduce
Cause 1 (ListWorkflows pagination):
1. Create one workflow: s3.CreateBucket(<bucket>); PutObject a one-task YAML definition; iam.CreateRole trusting airflow-serverless.amazonaws.com; logs.CreateLogGroup(<group>); mwaa-serverless.CreateWorkflow(Name='<stem>-a', DefinitionS3Location={Bucket,ObjectKey}, RoleArn, LoggingConfiguration={LogGroupName}).
2. Page the listing the documented way: token=None; loop { page = ListWorkflows(NextToken=token if token else omitted); token = page.get('NextToken'); break when token is absent }.
3. Observe the loop never breaks: every response carries a NextToken. Equivalent one-liner: list(client.get_paginator('list_workflows').paginate()) never returns.
Expected: the response carrying the last page omits NextToken and the loop ends with exactly the created workflows.

Cause 2 (run executes nothing yet reports SUCCESS):
1. secretsmanager.CreateSecret(Name='<stem>/variables/release_tag', SecretString='<v1>') and CreateSecret(Name='<stem>/observed', SecretString='unset').
2. PutObject a code zip whose module calls Variable.get('release_tag') and then PutSecretValue(SecretId='<stem>/observed', SecretString=<that value>); PutObject a one-task YAML whose PythonOperator calls it.
3. iam.CreateRole trusting airflow-serverless.amazonaws.com with secretsmanager:GetSecretValue on the variable secret and secretsmanager:PutSecretValue on the sink secret.
4. CreateWorkflow(..., Environment={'Variables': {'AIRFLOW__WORKERS__SECRETS_BACKEND': 'airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend', 'AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS': '{"variables_prefix":"<stem>/variables", ...}'}}).
5. StartWorkflowRun; poll GetWorkflowRun until RunState is terminal -> 'SUCCESS'.
6. GetSecretValue(SecretId='<stem>/observed') -> still 'unset' instead of the variable secret's value.
7. PutSecretValue on the variable secret with <v2>; StartWorkflowRun again; GetSecretValue on the sink -> still 'unset' instead of <v2>.
