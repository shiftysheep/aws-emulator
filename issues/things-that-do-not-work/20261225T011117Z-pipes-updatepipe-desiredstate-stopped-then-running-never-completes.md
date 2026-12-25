Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-desired-state-halts-then-resumes-delivery
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-desired-state-halts-then-resumes-delivery|_receive_all#19|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 244fdb08f9ebc7931bb1ae10b9308c2e2b180c07

# pipes: UpdatePipe DesiredState=STOPPED then RUNNING never completes a halt-and-resume of delivery on a live pipe

> _Note: this issue was identified against the code base at commit `244fdb08f9ebc7931bb1ae10b9308c2e2b180c07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Related open issues, named because a reader will find them and neither claimed this replay key: 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md covers UpdatePipe REPLACING FilterCriteria on a running pipe (the admitted-set swap), not the DesiredState toggle; 20261224T155621Z-pipes-updatepipe-desiredstate-enum-refusal-carries-generic-constraint.md covers only the ValidationException TEXT for an out-of-enum DesiredState value, a control-plane refusal, not what a legal STOPPED/RUNNING toggle does to delivery; 20261221T025526Z-pipes-updatepipe-resets-the-source-parameter-members-a.md covers SourceParameters merge semantics. The suite reports pipes.update-pipe-desired-state-halts-then-resumes-delivery as an UNOWNED failure, so it is filed here.

Cause 1 of 1: UpdatePipe toggling a live pipe's DesiredState (RUNNING -> STOPPED -> RUNNING) does not produce the observable halt-and-resume of delivery the service guarantees: the check that drives that sequence against the emulator never completes, so none of its decisive observations (no leak to the target while STOPPED, the withheld record still counted on the source, the record delivered after the resume) can be made. Failing check: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#UpdatePipe, PUT /v1/pipes/{Name}, success 200, idempotent; input Name (PipeName, httpLabel, required, @length 1..64, @pattern ^[\.\-_A-Za-z0-9]+$), RoleArn (required) and DesiredState (RequestedPipeState, documented "The state the pipe should be in", values RUNNING | STOPPED); output and DescribePipe both report DesiredState (RequestedPipeState) and CurrentState (PipeState: CREATING, STARTING, RUNNING, STOPPING, STOPPED, UPDATING, UPDATE_FAILED, ...), which is how a client observes the toggle settling; modeled errors ConflictException 409, NotFoundException 404, ValidationException 400, ThrottlingException 429, InternalException 500. The operation's documentation states EventBridge updates only the fields specified, so an UpdatePipe naming DesiredState alone (plus the required RoleArn) changes the pipe's requested state and nothing else — UpdatePipe is the toggle IaC tools use instead of StopPipe/StartPipe, which model the same two states. The data-plane consequence is recorded behavior only (the model covers the control plane) and is also what this repository's own data-plane documentation states: a pipe that is no longer RUNNING consumes nothing, its backlog stays visible and undeleted on the source, and the next call that makes it RUNNING again resumes consumption of everything that accumulated while it was stopped. Concretely: after UpdatePipe(DesiredState=STOPPED) has settled (CurrentState STOPPED), a record published to the source must NOT appear at the target and must remain counted in the source queue's ApproximateNumberOfMessages; after UpdatePipe(DesiredState=RUNNING) settles, that same withheld record must be delivered to the target. No error is expected anywhere in the sequence — every call answers 200.

Emulator: the check never completes. Replay reports `[mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery / Error: Check timed out after 60.0s`, with no frame captured, so the sequence stalls somewhere between the positive control (a RUNNING pipe delivering one message through InputTemplate "<$.body>") and the resumed delivery, and none of the three graded observations is produced: (a) "a message sent after UpdatePipe(DesiredState=STOPPED) settled was delivered" is never evaluated, (b) "source queue should still hold the withheld message, ApproximateNumberOfMessages=" is never evaluated, (c) the resumed delivery body check is never evaluated. The control plane itself does accept the toggle — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs stores `pipe.desired_state`, calls `begin_transition(UPDATING, &settled)`, and returns DesiredState/CurrentState — and it deliberately makes NO data-plane call when the settled state is not RUNNING (`let runnable = settled == requested_state::RUNNING && unservable.is_none();`, under the comment "an update that stopped it needs no call, because the poller ends itself as soon as the pipe is no longer RUNNING"), so whether the running poller actually observes the STOPPED record, releases its checkout and is stood up again on the resume is exactly what goes unverified. Hypothesis (the replay produced no frame, so this is not confirmed by it): either the UPDATING->STOPPED/->RUNNING settle does not land in time for the poller gate to be re-read, or the poller ended on STOPPED is not re-claimed by the resume (`claim_poller`), so the withheld record is never delivered after DesiredState returns to RUNNING.

Why: toggling DesiredState with UpdatePipe is how CloudFormation/CDK and other IaC tools pause and resume a pipe. A client that stops a pipe this way needs two guarantees: nothing further reaches the target (a pipe left draining is a correctness and cost problem — duplicate or unwanted deliveries after a deliberate pause), and nothing is lost (the records produced while stopped must still be on the source and must flow on resume). An emulator in which the toggle cannot be observed to halt and then resume delivery lets a client ship a pause/resume workflow that either keeps delivering after the pause or silently drops everything published during it.

Fix: the UpdatePipe handler's hand-off to the data plane and the poller's run gate — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs (the branch that skips `crate::state::data_plane::drive_pipe` whenever the settled state is not RUNNING, and the UPDATING->STOPPED / UPDATING->RUNNING settle it leaves to the clock) together with services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (the per-read gate `LiveRecord::runs_now` and `claim_poller`: a poll in flight must take nothing more from the source the moment the record says the pipe no longer runs, the records it did not take must be left visible and undeleted on the queue, and a later update back to RUNNING must stand a poller up again and consume the backlog).

Traces: pipes.update-pipe-desired-state-halts-then-resumes-delivery.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 232/243 passed (95.5%); Mismatched 11, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving: pipes passed 126/130 (97%), and SQS CreateQueue/SendMessage/ReceiveMessage/GetQueueAttributes/DeleteMessage, IAM CreateRole/PutRolePolicy and pipes CreatePipe/DescribePipe/UpdatePipe/DeletePipe all answer in this suite. Ten of the eleven failures are owned by open issues; this is the only unowned one.

Failing check:
  [mismatch] pipes.update-pipe-desired-state-halts-then-resumes-delivery
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; generated names, markers, ARNs, hosts and timestamps are per-run examples):
  1. CreatePipe(SQS source -> SQS target, RoleArn trusting pipes.amazonaws.com, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}, DesiredState=RUNNING) -> DescribePipe CurrentState==RUNNING, and one message sent to the source arrives at the target with its body unchanged (positive control).
  2. UpdatePipe(Name, RoleArn, DesiredState="STOPPED") -> 200 with DesiredState=="STOPPED"; DescribePipe settles at CurrentState=="STOPPED" and HOLDS that state across the long-poll drain window.
  3. A message sent after the stop settled must NOT appear at the target in a drain window, and the source's ApproximateNumberOfMessages must read 1 — the record is withheld, not consumed.
  4. UpdatePipe(Name, RoleArn, DesiredState="RUNNING") -> 200 with DesiredState=="RUNNING"; DescribePipe returns to CurrentState=="RUNNING" and the withheld message is then delivered to the target with its body unchanged.
  5. DeletePipe, then DescribePipe raises NotFoundException (404).

Actual: the check times out after 60.0 s with no frame, so no delivered/withheld set exists for either phase. No modeled error is returned anywhere — the divergence is not an error code or message but the absence of the observable halt-and-resume: steps 3 and 4 are never graded.

Code corroboration: services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs assigns `pipe.desired_state`, computes `let settled = pipe.desired_state.clone();`, runs `pipe.begin_transition(crate::state::pipe_state::UPDATING, &settled)`, then `let runnable = settled == crate::state::requested_state::RUNNING && unservable.is_none();` and only in that case calls `crate::state::data_plane::drive_pipe(ctx, &self.engine, &input.name)` — the STOPPED direction makes no data-plane call at all and relies entirely on the poller re-reading the record. services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs documents that gate ("re-read before EVERY read of the source (LiveRecord::runs_now)", "At most one poller runs per pipe (claim_poller)") — that is where the halt and the resume must actually be enforced.

Caveat recorded for the fixer, not a requirement: this check's own protocol contains unconditional waits — a 40 s hold re-checking that CurrentState stays STOPPED across the SQS long-poll drain, plus a 45 s target drain window — that together exceed the 60.0 s harness cap, so the cap is reached inside the check's own waiting. Confirm with the cap raised, or by driving the sequence by hand as in Steps to Reproduce, whether the halt and the resume happen at all.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe pipes.update-pipe-desired-state-halts-then-resumes-delivery failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's own multi-minute budget): create two SQS queues (source, target) and an IAM role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.
3. CreatePipe(Name, RoleArn, Source=<source arn>, Target=<target arn>, DesiredState=RUNNING, SourceParameters={SqsQueueParameters:{BatchSize:1}}, TargetParameters={InputTemplate:"<$.body>"}); poll DescribePipe until CurrentState==RUNNING. SendMessage a control body to the source and confirm it reaches the target unchanged (positive control).
4. UpdatePipe(Name=<name>, RoleArn=<role arn>, DesiredState="STOPPED"); confirm the response carries DesiredState=="STOPPED" and poll DescribePipe until CurrentState=="STOPPED". Keep polling for ~40 s and confirm CurrentState never leaves "STOPPED".
5. SendMessage a second body to the source. Drain the target for ~45 s: that body must NOT appear. Then poll GetQueueAttributes(ApproximateNumberOfMessages) on the SOURCE until it reads 1 — the message must still be sitting there, withheld and undeleted. Either a delivery to the target or a source count that never reaches 1 is the defect.
6. UpdatePipe(Name, RoleArn, DesiredState="RUNNING"); poll DescribePipe until CurrentState=="RUNNING", then poll the target for the withheld body. If it never arrives, the resume does not stand the poller back up / does not consume the backlog — this is the defect.
7. DeletePipe(Name) and poll DescribePipe until it raises NotFoundException (404).
8. Re-replay pipes.update-pipe-desired-state-halts-then-resumes-delivery to confirm the fix.
