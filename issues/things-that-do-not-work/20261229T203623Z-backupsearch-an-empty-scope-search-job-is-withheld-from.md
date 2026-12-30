Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backupsearch.search-job-encryption-key-reference-kept-in-given-form
Issue-Shape-Id: com.amazonaws.backupsearch#CryoBackupSearchService
Issue-Key: backupsearch.search-job-encryption-key-reference-kept-in-given-form|_settle#13|AssertionError|raise AssertionError(f"search job never reached a terminal status: {job['Status']!r}")
Issue-Finder-Service: com.amazonaws.backupsearch#CryoBackupSearchService
Issue-Trace-Services: com.amazonaws.backupsearch#CryoBackupSearchService
Issue-Commit: 2d5c68b8a36e471d8d335c7d7831338c7556e5fa

# An empty-scope search job is withheld from its terminal FAILED status for the full scan span, so a polling client never observes it settle

> _Note: this issue was identified against the code base at commit `2d5c68b8a36e471d8d335c7d7831338c7556e5fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSearchJob

## Description
One net-new root cause in BackupSearch (sdkId BackupSearch, restJson1), found by replaying the behavioral suite against the booted emulator.

Cause 1 of 1: a search job whose SearchScope resolved to no recovery point stays in the transient status RUNNING for the whole chosen scan span and is not observed reaching the terminal status its outcome was already decided to be.

AWS: Smithy GetSearchJob -> GetSearchJobOutput.Status (@required, enum SearchJobState) and StatusMessage (String, documented only as the text returned for jobs with issues), so the model states no wording and no timing. Recorded behavior only, and the emulator's own state module records it: a StartSearchJob whose SearchScope matches nothing is ACCEPTED (HTTP 200) and then settles to the terminal status FAILED carrying the fixed, request-independent StatusMessage "Search scope is empty. Revise search scope input and retry search job" (services/service-com-amazonaws-backupsearch-cryobackupsearchservice/src/state.rs, const SCOPE_EMPTY, and scan_outcome()). The requirement is that such a job REACHES a terminal status — the whole fixed text above is the service's template for it, with no variable part — within the window a client polling an asynchronous status waits (the emulator's own SCAN_DELAY doc cites "about a minute" as that window).

Emulator: the check starts four search jobs over one unbacked recovery-point ARN (an empty scope in every case), then polls GetSearchJob for each. Every poll answers HTTP 200 with Status "RUNNING" until the poll window runs out, and the check fails with "search job never reached a terminal status: 'RUNNING'". The schedule in StartSearchJob is the cause: owed_statuses is queued as (now + CREATING_DELAY, RUNNING) then (running_due + SCAN_DELAY, <terminal>), i.e. a terminal status falls due only ~30 s after the start call, and that full span is charged even though scan_outcome(&points) already decided at admission time — from a scope that resolved to zero recovery points — that the job can only end FAILED with the empty-scope message. There is no scan work to simulate for an empty scope, yet the record is held in RUNNING for the span reserved for getting through a scope.

Why: a client that starts a search job and polls for its terminal status to branch on success or failure gets no terminal status at all inside its wait and reports the job as stuck/timed out, instead of taking the failure path AWS's FAILED + "Search scope is empty..." message directs it to. Anything that starts several jobs and settles them in sequence (a cleanup, a test, a workflow step) compounds the stall, because each job's terminal status is withheld for the same span. A caller that gave up also leaves jobs behind in a transient status.

Fix: the owed-status schedule in the StartSearchJob handler (ops/start_search_job.rs, where running_due/terminal_due are chained into owed_statuses) together with the spans it uses in state.rs — an outcome that is already fully determined at admission (scan_outcome over an empty resolved scope) must not be deferred behind the span that stands for scanning work, so the terminal transition for a job with nothing in scope falls due promptly rather than after the full scan span.

Traces: behavioral check backupsearch.search-job-encryption-key-reference-kept-in-given-form (the EncryptionKeyArn representation assertions in that check all passed; only the settle-to-terminal assertions failed).

## Evidence
Behavioral suite replay against the booted emulator: 33/34 passed, 1 mismatch, all under service heading `### backupsearch`.

[mismatch] backupsearch.search-job-encryption-key-reference-kept-in-given-form:
  File "check_backupsearch_search_job_encryption_key_reference_kept_in_given_form.py", line 121, in run
    final = _settle(bs, job_id, _cap(ctx, 180, 90))
  File "...", line 32, in _settle
    raise AssertionError(f"search job never reached a terminal status: {job['Status']!r}")
  AssertionError: search job never reached a terminal status: 'RUNNING'

Expected (recorded AWS behavior, and what the check asserts): final["Status"] == "FAILED" and final["StatusMessage"] == "Search scope is empty. Revise search scope input and retry search job" — fixed text, no request- or state-derived part.
Actual: GetSearchJob kept answering Status "RUNNING" (StatusMessage absent) for the whole poll window; the job never left the transient status.

Emulator source backing the diagnosis (services/service-com-amazonaws-backupsearch-cryobackupsearchservice/src):
  state.rs: `pub const CREATING_DELAY: Duration = TRANSITION_DELAY;` (5 s) and `pub const SCAN_DELAY: Duration = Duration::from_secs(25);`
  state.rs: `scan_outcome(points)` returns `(FAILED, Some(SCOPE_EMPTY))` when `points.is_empty()` — the outcome is known at start time.
  ops/start_search_job.rs: `let running_due = due_at(now, CREATING_DELAY); let terminal_due = due_at(running_due, SCAN_DELAY);` pushed as `owed_statuses`, so the already-decided FAILED is withheld ~30 s.

## Steps to Reproduce
Boot the emulator and point a botocore backupsearch client (restJson1) and a kms client at it.
1. kms.create_key(...) and note KeyMetadata.Arn (the check also exercises key id, alias name and alias ARN forms; the status behavior is identical for all of them and does not depend on the key reference).
2. backupsearch.start_search_job(Name=<name>, SearchScope={"BackupResourceTypes": ["S3"], "BackupResourceArns": ["arn:aws:backup:<region>:<account>:recovery-point:<random uuid>"]}, EncryptionKeyArn=<key arn>) — an ARN no backup holds, so the scope resolves to nothing. The call is accepted (HTTP 200) and returns a SearchJobIdentifier.
3. Poll backupsearch.get_search_job(SearchJobIdentifier=<id>) until Status is one of COMPLETED/FAILED/STOPPED. Observe the job reports CREATING, then RUNNING, and stays RUNNING for the emulator's full chosen scan span; a client whose poll window is shorter than that span never sees a terminal status at all.
4. Expected: the job reaches FAILED with StatusMessage "Search scope is empty. Revise search scope input and retry search job" promptly, since the empty scope was already resolved by the start call.
5. Repeat with four jobs started back to back and settled in sequence (as the failing check does) to see the stall compound.
