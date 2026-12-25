Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-job-parameters-storage-profile-and-batch-updates
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-job-parameters-storage-profile-and-batch-updates
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].lifecycleStatusMessage
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 37045f7d673de6811d35b608f1e1c3922e4a583d

# deadline ListJobs serves the no-fleet scheduling prose as a batch-updated job's lifecycleStatusMessage

> _Note: this issue was identified against the code base at commit `37045f7d673de6811d35b608f1e1c3922e4a583d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListJobs

## Description
One failing cluster on the deadline ListJobs read path (HTTP GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs, modeled success 200). The job summary the list projects carries the emulator's own scheduling prose in `lifecycleStatusMessage` instead of the message AWS writes when a job's tasks are batch-updated to a target run status. 1 cause.

Cause 1 of 1: ListJobs reports the wrong `lifecycleStatusMessage` for a job whose tasks have just been batch-updated to CANCELED.

AWS: Smithy com.amazonaws.deadline#ListJobs -> ListJobsResponse.jobs (JobSummaries, @required) of com.amazonaws.deadline#JobSummary, whose member `lifecycleStatusMessage` targets String and is @required with doc "The life cycle status message." The model does not state the message text, so for the text itself: recorded behavior only. The recorded AWS reply, after the job's tasks are batch-updated to a target task run status, words that member as the batch-update tally: fixed text "Tasks updated to ", ": ", ". Tasks failed to update: ", ". Tasks skipped: ", and the closing "." — with the variable parts taken from the request and the emulator's state: the target task run status name from the batch update (recording: CANCELED) and the three counts from the job's own task tally (how many tasks were updated, how many failed to update, how many were skipped). The concrete counts in any one recording fill that template; they are not part of it. The job's lifecycle message therefore reflects the LAST lifecycle transition the job underwent, not a standing scheduling condition, and the same rule holds on ListJobs as on GetJob — AWS projects the identical stored message into both.

Emulator: ListJobs answers 200 with the correct status and every other asserted member matching, but serves $.jobs[0].lifecycleStatusMessage as "The job can't be scheduled because no fleet associated with its queue can run it." — the emulator's no-fleet scheduling prose, which AWS never produces for a job whose tasks have just been batch-updated. The batch update is simply not reflected in the stored lifecycle message, so the earlier scheduling text is never replaced.

Why: a client that batch-cancels a job's tasks and then lists the queue's jobs to confirm the outcome reads a message about fleet association instead of the per-task tally, so it cannot tell how many tasks were updated, how many failed and how many were skipped — the only place AWS reports that breakdown. Operators and consoles that surface `lifecycleStatusMessage` show a misleading "cannot be scheduled" condition for a job that was in fact cancelled on request, and automation that parses the tally to decide whether to retry the skipped tasks finds nothing to parse.

Fix: the deadline service crate's job state — the batch task-update path must write the batch-update tally into the job record's lifecycle status message when it transitions the job's tasks, and the ListJobs handler's JobSummary projection must serve that stored message rather than recomputing scheduling prose at read time. The same stored message feeds GetJob, so one fix in the state transition closes both projections.

Traces: deadline-queue-job-parameters-storage-profile-and-batch-updates#task#7 (ListJobs, expected 200, got 200).

Related open issues that do NOT cover this cluster (the replay reports it unowned, so it is filed here): '20261211T143827Z-deadline-getjob-replies-omit-modeled-members-and-never.md' carries the replay key deadline|GetJob|2xx->2xx|$.lifecycleStatusMessage for the GetJob projection of the same fault (its Cause 3, fixture deadline-job-step-listing#task#4) but carries no ListJobs key; '20261212T082448Z-deadline-list-replies-omit-modeled-members-and-serve.md' owns other deadline list-reply omissions and the metered-product catalog; '20261217T160925Z-deadline-queue-status-never-leaves-idle-invalid-nexttoken.md' covers UpdateJob/UpdateTask request validation, not the projected message. None of them gates this fixture/step, so it must be re-replayed against the binding named above.

## Evidence
Cause 1 — deadline-queue-job-parameters-storage-profile-and-batch-updates#task#7, operation ListJobs, expected HTTP 200, got HTTP 200 (status matched; the divergence is entirely in the response body):

  $.jobs[0].lifecycleStatusMessage: value_mismatch
    expected: 'Tasks updated to CANCELED: 0. Tasks failed to update: 0. Tasks skipped: 1.'
    actual:   "The job can't be scheduled because no fleet associated with its queue can run it."

Message anatomy of the expected value — fixed text: "Tasks updated to ", ": ", ". Tasks failed to update: ", ". Tasks skipped: ", ".". Variable parts taken from the request and the emulator's state: the target task run status name ("CANCELED", from the batch update request) and the three counts (0 / 0 / 1 in this recording, from the job's own task tally). The concrete counts and the concrete status name of this one recording are NOT requirements; the template and the rule that fills it are.

The actual value is not a variant of that template at all — it is unrelated scheduling prose, so no part of the required member matches.

Divergence key reported by the replay: service=deadline|ListJobs|status=200->200|keys=$.jobs[0].lifecycleStatusMessage. Cluster size 1 (affected: deadline-queue-job-parameters-storage-profile-and-batch-updates#task#7). stub_path empty and owned_by empty — no unimplemented operation blocks it and no open issue carries its replay key.

Smithy evidence used: ListJobs http GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs, code 200, output ListJobsResponse{jobs: JobSummaries @required, nextToken}; JobSummary.lifecycleStatusMessage -> String, @required.

## Steps to Reproduce
Boot the emulator and replay the fixture deadline-queue-job-parameters-storage-profile-and-batch-updates, observing step task#7.

Equivalent by hand:
1. CreateFarm, then CreateQueue on that farm.
2. CreateJob on the queue from a job template with at least one step/task (the recording's job has one task), on a queue with no compatible fleet so the emulator first stores its no-fleet scheduling message.
3. Batch-update that job's tasks to the target task run status CANCELED (the batch task/job update path).
4. GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs (ListJobs) for that queue.

Expected: jobs[0].lifecycleStatusMessage is the batch-update tally 'Tasks updated to <TARGET_STATUS>: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' with the status name from step 3 and the three counts from the job's task tally.
Actual: jobs[0].lifecycleStatusMessage is "The job can't be scheduled because no fleet associated with its queue can run it." — the pre-update scheduling prose, unchanged by the batch update.

GetJob on the same job shows the identical wrong message (covered for GetJob by 20261211T143827Z-deadline-getjob-replies-omit-modeled-members-and-never.md), which confirms the fault is in the stored lifecycle message rather than in the ListJobs serializer alone.
