Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.solution-create-accepted-only-after-interactions-import-completes
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.solution-create-accepted-only-after-interactions-import-completes|run#33|AssertionError|assert running in _RUNNING, f"a just-created import job reads {running!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 925aed4558834c7c511d13dbd897005f0c8e382d

# Personalize CreateDatasetImportJob completes synchronously: a just-created import job already reads ACTIVE instead of CREATE PENDING

> _Note: this issue was identified against the code base at commit `925aed4558834c7c511d13dbd897005f0c8e382d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetImportJob

## Description
1 cause.

Cause 1 of 1: a dataset import job created by CreateDatasetImportJob is already terminal (ACTIVE) on the first DescribeDatasetImportJob, so the CREATE PENDING / CREATE IN_PROGRESS phase of the job's lifecycle never exists. Failing check: personalize.solution-create-accepted-only-after-interactions-import-completes.

AWS: Smithy com.amazonaws.personalize#AmazonPersonalize, CreateDatasetImportJob (input jobName/datasetArn/dataSource required, roleArn, importMode; output datasetImportJobArn) and DescribeDatasetImportJob (output datasetImportJob: DatasetImportJob). The DatasetImportJob.status member is documented in the model as: "The status of the dataset import job. A dataset import job can be in one of the following states: CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED". CreateDatasetImportJob is therefore an asynchronous, accepted-not-done operation: the call returns 200 with the job ARN while the import itself has not run, and a DescribeDatasetImportJob issued immediately after the create reads status "CREATE PENDING" (then "CREATE IN_PROGRESS") and only later "ACTIVE" (or "CREATE FAILED" with a failureReason). The status strings are fixed text from that enumeration; only the ARN, job name and timestamps are per-request values. Recorded behavior additionally shows the import-job state is what gates the dataset group's readiness: while the job is in CREATE PENDING / CREATE IN_PROGRESS, CreateSolution and CreateFilter on that dataset group are still refused with HTTP 400 InvalidInputException and the fixed message "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS", and they are accepted only once the job reads ACTIVE.

Emulator: the create is accepted and the very next DescribeDatasetImportJob on the returned datasetImportJobArn already reports status 'ACTIVE' — the replay asserts the just-created job is in one of ("CREATE PENDING", "CREATE IN_PROGRESS") and fails with AssertionError: a just-created import job reads 'ACTIVE'. The import is applied synchronously inside the create, so no non-terminal status is ever observable and there is no window in which the "while the import job runs" readiness refusal can be observed at all.

Why: a client that polls DescribeDatasetImportJob and branches on the documented progression gets a lifecycle it cannot observe — any code path that waits for, logs, or reacts to CREATE PENDING/CREATE IN_PROGRESS (progress reporting, timeout handling, cancel-on-stuck logic) is dead against the emulator, and a client that asserts a freshly created job is NOT yet ACTIVE sees an impossible state. More seriously, because the job is terminal at creation, the "import still running" arm of the dataset-group readiness gate (CreateSolution/CreateFilter refused with InvalidInputException while the import has not completed) can never fire: a client whose workflow depends on that refusal to hold off training is exercised against a collapsed state machine, and a mid-import regression in the gate cannot be detected.

Fix: the CreateDatasetImportJob handler and the dataset-import-job state. The create must admit the job in status "CREATE PENDING" and persist it, with the actual import performed as a separate transition (CREATE PENDING -> CREATE IN_PROGRESS -> ACTIVE, or CREATE FAILED with failureReason) that DescribeDatasetImportJob/ListDatasetImportJobs observe, rather than writing the terminal status from inside the create. The dataset-group readiness predicate consumed by CreateSolution/CreateFilter must key off the job reaching the completed state, so the pending/in-progress window stays refused.

Traces: personalize.solution-create-accepted-only-after-interactions-import-completes (the check now gets past the no-import-job refusal and fails at the just-created-job status assertion; the open issue 20261210T010103Z-personalize-createeventtracker-arn-uses-the-tracker-name-and.md carries this check id for a different, earlier failure point — the CreateSolution readiness gate with no import job at all — and does not cover the import-job lifecycle reported here).

## Evidence
Check personalize.solution-create-accepted-only-after-interactions-import-completes, at check_personalize_solution_create_accepted_only_after_interactions_import_completes.py line 330:
  running = pz.describe_dataset_import_job(datasetImportJobArn=job_arn)["datasetImportJob"]["status"]
  assert running in ("CREATE PENDING", "CREATE IN_PROGRESS")
Expected: the first read of a just-created import job is a non-terminal status from the modeled progression — "CREATE PENDING" (or "CREATE IN_PROGRESS"), per DatasetImportJob.status documentation "CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED".
Actual: 'ACTIVE' on the first read. AssertionError: a just-created import job reads 'ACTIVE'.
Consequence visible in the same check: the subsequent "both_refused('while the import job runs')" step — CreateSolution and CreateFilter expected to be refused HTTP 400 InvalidInputException "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS" while the job is non-terminal — is unreachable, because the job is terminal from the instant it is created.

## Steps to Reproduce
1. CreateDatasetGroup(name=<g>), poll DescribeDatasetGroup until status ACTIVE.
2. CreateSchema(name=<s>, schema=<Interactions avro schema with USER_ID/ITEM_ID/EVENT_TYPE/TIMESTAMP>).
3. CreateDataset(name=<d>, datasetGroupArn=<group arn>, schemaArn=<schema arn>, datasetType="Interactions"), poll DescribeDataset until status ACTIVE.
4. Upload an interactions CSV to S3 and create an IAM role Personalize can assume to read it.
5. CreateDatasetImportJob(jobName=<j>, datasetArn=<dataset arn>, dataSource={dataLocation: s3://<bucket>/interactions.csv}, roleArn=<role arn>, importMode="FULL").
6. Immediately call DescribeDatasetImportJob(datasetImportJobArn=<returned arn>) and read datasetImportJob.status: the emulator returns 'ACTIVE' where AWS returns 'CREATE PENDING' (later 'CREATE IN_PROGRESS', only then 'ACTIVE').
7. While the job should still be non-terminal, call CreateSolution(name=<n>, datasetGroupArn=<group arn>, recipeArn=arn:aws:personalize:::recipe/aws-user-personalization-v2, performAutoTraining=false, performHPO=false) and CreateFilter(name=<f>, datasetGroupArn=<group arn>, filterExpression=...): on AWS both are refused 400 InvalidInputException "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS"; against the emulator that window does not exist.
Replay: run the behavioral check personalize.solution-create-accepted-only-after-interactions-import-completes.
