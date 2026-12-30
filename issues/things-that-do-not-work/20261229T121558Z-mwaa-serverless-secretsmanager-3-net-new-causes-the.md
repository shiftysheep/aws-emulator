Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa-serverless__secretsmanager.get-workflow-shows-environment-in-plain-text-but-not-backend-secret mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected
Issue-Key: mwaa-serverless__secretsmanager.get-workflow-shows-environment-in-plain-text-but-not-backend-secret|run#33|AssertionError|assert detail["RunState"] == "SUCCESS", (
Issue-Key: mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update|run#29|AssertionError|assert seen == first, f"after the first run the task copied {seen!r}, expected the stored value {first!r}"
Issue-Key: mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected|_refusal#26|AssertionError|raise AssertionError(f"CreateWorkflow with a second backend setting was accepted: {made.get('WorkflowArn')!r}")
Issue-Key: mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected|run#32|AssertionError|assert message.startswith(lead) and message.endswith(tail), f"refusal message {message!r}"
Issue-Finder-Service: com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Trace-Services: com.amazonaws.mwaaserverless#AmazonMWAAServerless com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# mwaa-serverless__secretsmanager: 3 net-new causes — the Secrets Manager secrets backend never reaches a run's tasks, a second AIRFLOW__SECRETS__BACKEND key is accepted instead of refused, and the 50-variable ValidationException renders the value as a count instead of the map

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow

## Description
Three net-new root causes under the mwaa-serverless__secretsmanager group (0/4).

Shared AWS model reference (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): Environment.Variables is a map with @length min 0 max 50 whose documentation states "You can specify up to 50 environment variables", that "Names that start with AWS_ or AIRFLOW__ are reserved", and that the ONLY exceptions are AIRFLOW__WORKERS__SECRETS_BACKEND, AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS and the AIRFLOW__WORKERS__SECRETS_BACKEND_KWARG__* prefix; CreateWorkflow models ValidationException (400). WorkflowRunDetail.RunState is "The current execution state of the workflow run".

Cause 1 of 3: the Secrets Manager secrets backend configured through Environment.Variables is never applied to a run, so a task that reads an Airflow variable served by the backend sees no value.
Failing checks: mwaa-serverless__secretsmanager.get-workflow-shows-environment-in-plain-text-but-not-backend-secret, mwaa-serverless__secretsmanager.updated-backend-secret-reaches-next-run-without-workflow-update
AWS: recorded behavior only — with AIRFLOW__WORKERS__SECRETS_BACKEND set to airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend and KWARGS naming the variables prefix, a task reading {{ var.value.<name> }} receives the SecretString stored under <prefix>/variables/<name>, so a task that only succeeds when the variable equals the stored secret ends the run at RunState 'SUCCESS'; and because the backend is read per run, a PutSecretValue that changes the secret reaches the NEXT run with no UpdateWorkflow.
Emulator: the first run's task reads 'unset' (the literal fallback) rather than the stored value — 'after the first run the task copied \'unset\', expected the stored value \'first-<hex>\'' — and the companion check's run ends RunState 'FAILED' with ErrorMessage 'Task "check_tag" of this workflow definition did not complete successfully.' No GetSecretValue is served for the backend prefix, so the stored secret never reaches the task and the propagation of an updated secret to the next run is unobservable.

Cause 2 of 3: CreateWorkflow accepts Environment.Variables carrying AIRFLOW__SECRETS__BACKEND beside the supported worker backend keys, instead of refusing it as a reserved key.
Failing check: mwaa-serverless__secretsmanager.second-secrets-backend-setting-reserved-rejected
AWS: refused HTTP 400 ValidationException. Fixed text: "Environment contains reserved keys: [<keys>]. Keys starting with 'AWS_' or 'AIRFLOW__' are reserved, except for secrets backend configuration. The following keys are also reserved: [PYTHONPATH, PATH, HOME, TMPDIR, AIRFLOW_HOME, PYTHONUNBUFFERED, LC_CTYPE, OVERDRIVE__CMK__CUSTOMER_KMS_KEY_ARN, OVERDRIVE__CMK__WORKFLOW_ARN, OVERDRIVE__CMK__CUSTOMER_ACCOUNT]." — the only variable part is the bracketed list of offending key names taken from the request (here AIRFLOW__SECRETS__BACKEND); the second bracketed list is fixed text. Nothing is created: the refused name must not appear in ListWorkflows, while the control workflow carrying only the two supported AIRFLOW__WORKERS__SECRETS_BACKEND* keys must.
Emulator: HTTP 200 — the workflow is created ('CreateWorkflow with a second backend setting was accepted: \'arn:aws:airflow-serverless:...:workflow/...-b-...\''), so the reserved-prefix rule and its narrow secrets-backend exception are not enforced.

Cause 3 of 3: the ValidationException for exceeding the 50-entry Environment.Variables limit renders the offending value as an entry count instead of echoing the map.
Failing check: mwaa-serverless__secretsmanager.secrets-backend-variables-count-toward-fifty-variable-limit-rejected
AWS: Smithy @length max 50 on Environment.Variables; the refusal is ValidationException 400 with AWS's standard constraint sentence "1 validation error detected: Value '<value>' at 'environment.variables' failed to satisfy constraint: Member must have length less than or equal to 50", where <value> is the rejected map rendered as the sent entries — '{' + 'name=value' joined by ', ' + '}' (the service echoes the map in its own order; the entry set and total length are the requirement, not the sequence). The fixed text is everything outside the quoted value and the limit 50 comes from the model; the entries come from the request. Note that the secrets-backend keys count toward the 50.
Emulator: HTTP 400 ValidationException with the message "1 validation error detected: Value '51 entries' at 'environment.variables' failed to satisfy constraint: Member must have length less than or equal to 50" — the quoted value is a synthesized count ('51 entries') rather than the map itself, so the message does not match AWS's template and a client parsing it cannot recover which entries were sent.

Why: cause 1 makes the documented Secrets Manager secrets backend non-functional — every workflow that resolves Airflow variables or connections from Secrets Manager runs with unresolved values, and secret rotation has no observable effect, so a client cannot build or test the central integration this feature exists for. Cause 2 lets a configuration AWS rejects deploy cleanly, and the emulator then stores two conflicting backend settings a real deployment would never hold. Cause 3 gives tooling that surfaces or parses constraint failures a message AWS never emits.

Fix: in the mwaa-serverless service crate — the run-execution path that must materialise the configured secrets backend and resolve variable lookups through Secrets Manager per run (cause 1); CreateWorkflow's Environment.Variables validation, which must refuse any AWS_/AIRFLOW__-prefixed or otherwise reserved key outside the three documented AIRFLOW__WORKERS__SECRETS_BACKEND* exceptions and create nothing (cause 2); and the constraint-violation message serializer for map-valued members, which must echo the rejected map rather than a count (cause 3).

Traces: the four failing check ids listed per cause above.

## Evidence
Cause 1 (2 checks, all calls HTTP 200):
  File "check_mwaa_serverless__secretsmanager_updated_backend_secret_reaches_next_run_without_workflow_update.py", line 101, in run
    assert seen == first, f"after the first run the task copied {seen!r}, expected the stored value {first!r}"
  AssertionError: after the first run the task copied 'unset', expected the stored value 'first-e5e24567aa8e40348bd6f2e2ad46325f'

  File "check_mwaa_serverless__secretsmanager_get_workflow_shows_environment_in_plain_text_but_not_backend_secret.py", line 96, in run
    assert detail["RunState"] == "SUCCESS", (
  AssertionError: run ended 'FAILED' with 'Task "check_tag" of this workflow definition did not complete successfully.'; expected SUCCESS from a task whose command succeeds only when the backend variable equals the stored secret

Cause 2 — expected ValidationException 400, got 200:
  File "check_mwaa_serverless__secretsmanager_second_secrets_backend_setting_reserved_rejected.py", line 82, in run
    code, message = _refusal(ctx, flows, Name=refused_name, Environment={"Variables": two_backends}, **base)
  AssertionError: CreateWorkflow with a second backend setting was accepted: 'arn:aws:airflow-serverless:us-west-2:000000000000:workflow/...-b-...'
  Check assertion: (code, message) == ("ValidationException", "Environment contains reserved keys: [AIRFLOW__SECRETS__BACKEND]. Keys starting with 'AWS_' or 'AIRFLOW__' are reserved, except for secrets backend configuration. The following keys are also reserved: [PYTHONPATH, PATH, HOME, TMPDIR, AIRFLOW_HOME, PYTHONUNBUFFERED, LC_CTYPE, OVERDRIVE__CMK__CUSTOMER_KMS_KEY_ARN, OVERDRIVE__CMK__WORKFLOW_ARN, OVERDRIVE__CMK__CUSTOMER_ACCOUNT]."), followed by ListWorkflows holding only the control workflow.

Cause 3 — right code, diverging message:
  File "check_mwaa_serverless__secretsmanager_secrets_backend_variables_count_toward_fifty_variable_limit_rejected.py", line 90, in run
    assert message.startswith(lead) and message.endswith(tail), f"refusal message {message!r}"
  AssertionError: refusal message "1 validation error detected: Value '51 entries' at 'environment.variables' failed to satisfy constraint: Member must have length less than or equal to 50"
  Expected lead "1 validation error detected: Value '{" and tail "}' at 'environment.variables' failed to satisfy constraint: Member must have length less than or equal to 50", with the quoted body being exactly the sent entries rendered as name=value pairs joined by ', '.

Suite context: mwaa-serverless__secretsmanager 0/4 (0%).

## Steps to Reproduce
Common setup: s3.CreateBucket(<bucket>) + PutObject a one-task YAML definition; logs.CreateLogGroup(<group>); iam.CreateRole trusting airflow-serverless.amazonaws.com with s3:GetObject, logs:PutLogEvents and secretsmanager:GetSecretValue on <stem>/*.

Cause 1: secretsmanager.CreateSecret(Name='<stem>/variables/<var>', SecretString=<value1>); CreateWorkflow(Name, DefinitionS3Location, RoleArn, LoggingConfiguration, Environment={'Variables': {'AIRFLOW__WORKERS__SECRETS_BACKEND': 'airflow.providers.amazon.aws.secrets.secrets_manager.SecretsManagerBackend', 'AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS': '{"variables_prefix":"<stem>/variables",...}'}}) whose task copies/compares {{ var.value.<var> }}; StartWorkflowRun; poll GetWorkflowRun -> the task sees 'unset' (or the run ends FAILED) instead of <value1>/SUCCESS. Then secretsmanager.PutSecretValue(<value2>) and StartWorkflowRun again: the next run still does not see <value2>.

Cause 2: CreateWorkflow with Environment={'Variables': {'AIRFLOW__WORKERS__SECRETS_BACKEND': <SM class>, 'AIRFLOW__WORKERS__SECRETS_BACKEND_KWARGS': <json>, 'AIRFLOW__SECRETS__BACKEND': 'airflow.providers.amazon.aws.secrets.systems_manager.SystemsManagerParameterStoreBackend'}} -> observe HTTP 200 and a WorkflowArn instead of ValidationException 400 with the reserved-keys message; ListWorkflows then shows the refused name.

Cause 3: CreateWorkflow with Environment={'Variables': <51 entries, including the two secrets-backend keys>} -> HTTP 400 ValidationException whose message quotes '51 entries' instead of the rendered map '{name=value, name=value, ...}'.
