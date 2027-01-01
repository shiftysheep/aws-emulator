Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-delete-job-never-started-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-delete-job-never-started-rejected mgn-describe-job-log-items-never-started-job-rejected mgn-describe-jobs-filters mgn-disconnect-from-service-absent-source-server-rejected mgn-finalize-cutover-absent-source-server-rejected mgn-retry-data-replication-absent-source-server-rejected mgn-source-servers-of-new-application-none mgn-remote-source-action-reserved-parameter-and-job-filter mgn-replication-configuration-template-describe-id-count-bound mgn-inventory-export-to-own-bucket mgn-inventory-import-of-own-application-succeeds mgn-remote-source-action-parameter-name-length
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|DescribeJobs|2xx->4xx|$.items
Issue-Key: mgn|DescribeJobs|2xx->4xx|status
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|$.items
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|status
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|$.items
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|status
Issue-Key: mgn|DescribeReplicationConfigurationTemplates|2xx->4xx|$.items
Issue-Key: mgn|DescribeReplicationConfigurationTemplates|2xx->4xx|status
Issue-Key: mgn|StartExport|2xx->4xx|$.exportTask
Issue-Key: mgn|StartExport|2xx->4xx|status
Issue-Key: mgn|StartImport|2xx->4xx|$.importTask
Issue-Key: mgn|StartImport|2xx->4xx|status
Issue-Related: 20261231T152433Z-mgn-create-operations-are-refused-with-400-account.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: afb21ae2ab6e3568058a7cbaaf5c51f18edc8656

# mgn read, export and remaining create calls refused with account gate

> _Note: this issue was identified against the code base at commit `afb21ae2ab6e3568058a7cbaaf5c51f18edc8656`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobs

## Description
Seven net-new root causes in the mgn (ApplicationMigrationService) crate: list/describe operations that AWS answers 200 with an empty `items` list, the two inventory transfer starts that AWS answers 202, and one further create — all refused with the account-initialization gate. Each must be closed separately.

Common shape: HTTP 400, `__type` com.amazon.mgn#UninitializedAccountException, header x-amzn-errortype UninitializedAccountException, message fixed text 'Account not initialized', emitted by the gate `if !store.is_initialized(&account)` that opens every gated handler (pattern at services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191, keyed by `crate::state::account_key(input.account_id.as_deref())`), while initialize_service.rs:216 records initialization only for `crate::state::account_key(None)`.

Cause 1 of 7: DescribeJobs on an account with no jobs.
AWS: Smithy (com.amazonaws.mgn#DescribeJobs) POST /DescribeJobs, success 200, readonly, paginated (items/nextToken/maxResults @range 1..1000); errors UninitializedAccountException(400) and ValidationException(400). Recorded response: HTTP 200 with `items` present and EMPTY — an account with no jobs is an empty page, not an error.
Emulator: HTTP 400 'Account not initialized'; `items` absent.
Why: a paginator that reads `items`/`nextToken` cannot even establish an empty baseline, so every job-listing client fails on its first page.
Fix: the DescribeJobs handler — its initialization gate must be satisfiable for the account the request addresses, and an empty store must serialize `items: []`.
Traces: mgn-delete-job-never-started-rejected#task#1 (cluster also covers mgn-describe-job-log-items-never-started-job-rejected#task#1, mgn-describe-jobs-filters#task#1 and #task#2).

Cause 2 of 7: DescribeSourceServers on an account with no source servers.
AWS: Smithy com.amazonaws.mgn#DescribeSourceServers, success 200, paginated; recorded response is HTTP 200 with an empty `items` list.
Emulator: HTTP 400 'Account not initialized'; `items` absent.
Why: source-server discovery is the first call of nearly every MGN workflow; it cannot report 'none registered'.
Fix: the DescribeSourceServers handler.
Traces: mgn-disconnect-from-service-absent-source-server-rejected#task#1 (cluster also covers mgn-finalize-cutover-absent-source-server-rejected#task#1, mgn-retry-data-replication-absent-source-server-rejected#task#1, mgn-source-servers-of-new-application-none#task#3).

Cause 3 of 7: ListRemoteSourceActionJobs with a filter that matches nothing.
AWS: success 200 with an empty `items` list.
Emulator: HTTP 400 'Account not initialized'; `items` absent.
Why: a filtered job query cannot distinguish 'no match' from a service fault.
Fix: the ListRemoteSourceActionJobs handler.
Traces: mgn-remote-source-action-reserved-parameter-and-job-filter#task#5.

Cause 4 of 7: DescribeReplicationConfigurationTemplates on an account with no templates.
AWS: success 200 with an empty `items` list.
Emulator: HTTP 400 'Account not initialized'; `items` absent.
Why: replication-template discovery fails before any template work can start.
Fix: the DescribeReplicationConfigurationTemplates handler.
Traces: mgn-replication-configuration-template-describe-id-count-bound#task#1.

Cause 5 of 7: StartExport does not start an inventory export.
AWS: Smithy com.amazonaws.mgn#StartExport, success 202; recorded response carries `exportTask` with exportID, arn, the echoed s3Bucket/s3Key/s3BucketOwner from the request, status, progressPercentage and the echoed tags.
Emulator: HTTP 400 'Account not initialized'; `exportTask` absent.
Why: inventory export is how a caller gets its migration plan out; no task is ever created, so nothing can be polled.
Fix: the StartExport handler.
Traces: mgn-inventory-export-to-own-bucket#task#2.

Cause 6 of 7: StartImport does not start an inventory import.
AWS: Smithy com.amazonaws.mgn#StartImport, success 202; recorded response carries `importTask` with importID, arn, s3BucketSource echoing the request's s3Bucket/s3Key/s3BucketOwner, creationDateTime, status, progressPercentage and tags.
Emulator: HTTP 400 'Account not initialized'; `importTask` absent.
Why: as cause 5, on the ingest side — bulk application/wave import is unusable.
Fix: the StartImport handler.
Traces: mgn-inventory-import-of-own-application-succeeds#task#4.

Cause 7 of 7: CreateRemoteSourceAction with a maximum-length ssmParameterName.
AWS: success 201 with remoteSourceActionID, arn, the echoed name, the full ssmParameterName (the 'ManagedByAWSApplicationMigrationService-' prefix plus the caller's suffix, at the member's maximum length), timeoutSeconds and the echoed tags.
Emulator: HTTP 400 'Account not initialized'; no body members.
Why: the upper bound of ssmParameterName is never exercised, so a caller cannot tell an accepted long name from a rejected one.
Fix: the CreateRemoteSourceAction handler.
Traces: mgn-remote-source-action-parameter-name-length#task#3.

Related open issue (does not cover these clusters; the replay marks them unowned): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md.

## Evidence
Wire corpus simparity-wire-aws-v1, service mgn.

[mismatch] mgn-delete-job-never-started-rejected#task#1 DescribeJobs
  status: expected 200, got 400
  $.items: expected [], got None
  affects mgn-describe-job-log-items-never-started-job-rejected#task#1, mgn-describe-jobs-filters#task#1, mgn-describe-jobs-filters#task#2

[mismatch] mgn-disconnect-from-service-absent-source-server-rejected#task#1 DescribeSourceServers
  status: expected 200, got 400; $.items: expected [], got None (4 steps in cluster)

[mismatch] mgn-remote-source-action-reserved-parameter-and-job-filter#task#5 ListRemoteSourceActionJobs
  status: expected 200, got 400; $.items: expected [], got None

[mismatch] mgn-replication-configuration-template-describe-id-count-bound#task#1 DescribeReplicationConfigurationTemplates
  status: expected 200, got 400; $.items: expected [], got None

[mismatch] mgn-inventory-export-to-own-bucket#task#2 StartExport
  status: expected 202, got 400
  $.exportTask: expected {'exportID': <generated>, 'arn': <generated>, 's3Bucket': <from request>, 's3Key': 'inventory/plan.csv', 's3BucketOwner': <account>, 'status': <generated>, 'progressPercentage': <generated>, 'tags': {'sim2real': 'probe'}}, got None

[mismatch] mgn-inventory-import-of-own-application-succeeds#task#4 StartImport
  status: expected 202, got 400
  $.importTask: expected {'importID': <generated>, 'arn': <generated>, 's3BucketSource': {'s3Bucket': <from request>, 's3Key': 'inventory/apps.csv', 's3BucketOwner': <account>}, 'creationDateTime': <generated>, 'status': <generated>, 'progressPercentage': <generated>, 'tags': {}}, got None

[mismatch] mgn-remote-source-action-parameter-name-length#task#3 CreateRemoteSourceAction
  status: expected 201, got 400; remoteSourceActionID, arn, name, ssmParameterName (max-length), timeoutSeconds, tags all missing

In every one of the seven, the served body is the gate refusal: HTTP 400, __type com.amazon.mgn#UninitializedAccountException, x-amzn-errortype UninitializedAccountException, message 'Account not initialized'.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): DescribeJobs POST /DescribeJobs success 200, readonly, paginated (inputToken/outputToken nextToken, pageSize maxResults, items items); errors UninitializedAccountException(400), ValidationException(400).
Code: the gate pattern at src/ops/create_application.rs:191; src/ops/initialize_service.rs:216 initializes account_key(None) only.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay mgn-delete-job-never-started-rejected and inspect task#1: DescribeJobs on an account with no jobs. The emulator answers 400 UninitializedAccountException / 'Account not initialized'; AWS answers 200 with items: [].
3. Repeat for the bundled causes: mgn-disconnect-from-service-absent-source-server-rejected#task#1 (DescribeSourceServers), mgn-remote-source-action-reserved-parameter-and-job-filter#task#5 (ListRemoteSourceActionJobs), mgn-replication-configuration-template-describe-id-count-bound#task#1 (DescribeReplicationConfigurationTemplates), mgn-inventory-export-to-own-bucket#task#2 (StartExport, 202 exportTask), mgn-inventory-import-of-own-application-succeeds#task#4 (StartImport, 202 importTask), mgn-remote-source-action-parameter-name-length#task#3 (CreateRemoteSourceAction, 201).
4. Re-replay all seven steps after the fix; ALL must pass before closing.
