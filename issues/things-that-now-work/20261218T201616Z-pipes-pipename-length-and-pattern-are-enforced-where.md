Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-delete-pipe-name-length-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-delete-pipe-name-length-edge pipes-delete-pipe-name-outside-pattern-answers-not-found pipes-delete-pipe-name-pattern-edge pipes-describe-pipe-name-length-edge pipes-describe-pipe-name-pattern-edge pipes-start-pipe-name-length-and-pattern-edges pipes-stop-pipe-name-length-and-pattern-edges pipes-update-pipe-name-and-description-length-edges pipes-update-pipe-name-and-description-pattern-edges pipes-list-pipes-name-prefix-length-bound pipes-list-pipes-name-prefix-outside-name-pattern-matches-literally pipes-list-pipes-name-prefix-pattern-edge pipes-list-pipes-prefix-length-edge pipes-list-pipes-state-enum-edge pipes-list-pipes-state-filter-accepts-unlisted-values
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DeletePipe|4xx->4xx|$.__type
Issue-Key: pipes|DeletePipe|4xx->4xx|$.message
Issue-Key: pipes|DeletePipe|4xx->4xx|status
Issue-Key: pipes|DescribePipe|4xx->4xx|$.__type
Issue-Key: pipes|DescribePipe|4xx->4xx|$.message
Issue-Key: pipes|DescribePipe|4xx->4xx|status
Issue-Key: pipes|StartPipe|4xx->4xx|$.__type
Issue-Key: pipes|StartPipe|4xx->4xx|$.message
Issue-Key: pipes|StartPipe|4xx->4xx|status
Issue-Key: pipes|StopPipe|4xx->4xx|$.__type
Issue-Key: pipes|StopPipe|4xx->4xx|$.message
Issue-Key: pipes|StopPipe|4xx->4xx|status
Issue-Key: pipes|UpdatePipe|4xx->4xx|$.__type
Issue-Key: pipes|UpdatePipe|4xx->4xx|$.message
Issue-Key: pipes|UpdatePipe|4xx->4xx|status
Issue-Key: pipes|ListPipes|2xx->4xx|$.Pipes
Issue-Key: pipes|ListPipes|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: a86e571a9ea25d6399787c00390cb1b93ed40e62

# pipes: PipeName length and pattern are enforced where AWS resolves the pipe first

> _Note: this issue was identified against the code base at commit `a86e571a9ea25d6399787c00390cb1b93ed40e62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePipe

## Description
Six root causes, all one shared fault: the emulator grades name-shaped inputs against the Smithy constraints on com.amazonaws.pipes#PipeName (@length min 1 max 64, @pattern ^[\.\-_A-Za-z0-9]+$) and refuses the request with HTTP 400 ValidationException, where the real service does not grade them at all and instead resolves the named pipe (returning NotFoundException) or applies the name as an opaque filter (returning an empty page). All six must be closed before this issue is submitted.

Cause 1 of 6: DeletePipe refuses an out-of-range Name instead of reporting it absent.
AWS: Smithy DeletePipe.Name targets PipeName (@length max 64, @pattern ^[\.\-_A-Za-z0-9]+$) bound as an @httpLabel on DELETE /v1/pipes/{Name}; recorded behavior shows the service does NOT enforce either constraint on that label. A name longer than 64 characters, and a name containing characters outside the pattern, are both resolved as ordinary lookups and refused with HTTP 404 NotFoundException (modelled on DeletePipe) whose message is `Pipe <name> does not exist.` — fixed text `Pipe ` and ` does not exist.`, with <name> the Name from the request echoed verbatim, including the characters that put it outside the model's constraints.
Emulator: answers HTTP 400 with __type `ValidationException` and message `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64` (the pattern edge takes the analogous pattern-constraint form).
Why: a client deleting a pipe by a name it stored elsewhere cannot distinguish "no such pipe" from "malformed request"; it retries or aborts on a 400 where AWS gives it the idempotent 404 that means the delete has nothing left to do.
Fix: the DeletePipe handler's input validation — the @httpLabel Name must be passed to the state lookup unvalidated, and the not-found path must own the response.
Traces: pipes-delete-pipe-name-length-edge#task#1, pipes-delete-pipe-name-pattern-edge#task#1, pipes-delete-pipe-name-outside-pattern-answers-not-found#task#7.

Cause 2 of 6: DescribePipe refuses an out-of-range Name instead of reporting it absent.
AWS: Smithy DescribePipe.Name targets PipeName with the same constraints on GET /v1/pipes/{Name}; errors include NotFoundException (404). Recorded behavior: an over-long or off-pattern name is refused with HTTP 404 NotFoundException and the message `Pipe <name> does not exist.` (same fixed text, <name> from the request).
Emulator: answers HTTP 400 ValidationException with the `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64` text.
Why: existence probes — the standard way a client decides whether to create or update — report a client-side request error for every name the model would not mint, so the probe never reaches its "absent" branch.
Fix: the DescribePipe handler's input validation, same change as Cause 1.
Traces: pipes-describe-pipe-name-length-edge#task#1, pipes-describe-pipe-name-pattern-edge#task#1.

Cause 3 of 6: StartPipe refuses an out-of-range Name instead of reporting it absent.
AWS: Smithy StartPipe.Name targets PipeName on POST /v1/pipes/{Name}/start; errors include NotFoundException (404). Recorded behavior: the constraints are not enforced on the label, and both the over-long and the off-pattern name answer HTTP 404 NotFoundException with `Pipe <name> does not exist.`
Emulator: answers HTTP 400 ValidationException with the same constraint sentence.
Why: a caller starting a pipe cannot tell a vanished pipe from a bad request, so lifecycle automation that treats 404 as "recreate" and 400 as "fix my code" branches the wrong way.
Fix: the StartPipe handler's input validation, same change as Cause 1.
Traces: pipes-start-pipe-name-length-and-pattern-edges#task#1, #task#3, #task#5.

Cause 4 of 6: StopPipe refuses an out-of-range Name instead of reporting it absent.
AWS: Smithy StopPipe.Name targets PipeName on POST /v1/pipes/{Name}/stop; errors include NotFoundException (404). Recorded behavior: HTTP 404 NotFoundException with `Pipe <name> does not exist.` for both the length and the pattern edge.
Emulator: answers HTTP 400 ValidationException with the constraint sentence.
Why: same as Cause 3, on the stop half of the lifecycle.
Fix: the StopPipe handler's input validation, same change as Cause 1.
Traces: pipes-stop-pipe-name-length-and-pattern-edges#task#1, #task#3, #task#5.

Cause 5 of 6: UpdatePipe refuses an out-of-range Name instead of reporting it absent.
AWS: Smithy UpdatePipe.Name targets PipeName on PUT /v1/pipes/{Name}; errors include NotFoundException (404). Recorded behavior: an over-long name, and a name outside the pattern, are refused with HTTP 404 NotFoundException and `Pipe <name> does not exist.` — the name is resolved before any member of the body is graded.
Emulator: answers HTTP 400 ValidationException with the constraint sentence.
Why: an update against a name that no longer exists is reported as a malformed request, so a reconciler never learns the resource is gone and never recreates it.
Fix: the UpdatePipe handler's input validation, same change as Cause 1.
Traces: pipes-update-pipe-name-and-description-length-edges#task#1, pipes-update-pipe-name-and-description-pattern-edges#task#1.

Cause 6 of 6: ListPipes refuses filter arguments the service accepts, instead of answering an empty page.
AWS: Smithy ListPipes.NamePrefix targets PipeName (@length max 64, @pattern ^[\.\-_A-Za-z0-9]+$) as @httpQuery NamePrefix, and DesiredState/CurrentState target the RequestedPipeState/PipeState enums; ListPipes models only InternalException, ThrottlingException and ValidationException. Recorded behavior: the service treats these query arguments as opaque filters — a NamePrefix longer than 64 characters, a NamePrefix containing characters outside the pattern (matched literally), and a DesiredState/CurrentState value outside the modelled enum all answer HTTP 200 with `Pipes: []` (an empty list, because nothing matches), not a refusal.
Emulator: answers HTTP 400 for all of them and omits `Pipes` from the body entirely.
Why: a client listing with a user-supplied prefix or a state token from a newer API version gets a hard 400 instead of the empty result set that means "nothing matches"; paginating code that treats 400 as fatal stops the walk.
Fix: ListPipes' input validation and filter handling — NamePrefix and the state filters must be matched as literal values against stored pipes rather than graded against PipeName/the state enums, and the response must always carry `Pipes`.
Traces: pipes-list-pipes-name-prefix-length-bound#task#10, pipes-list-pipes-name-prefix-outside-name-pattern-matches-literally#task#8, pipes-list-pipes-name-prefix-pattern-edge#task#1, pipes-list-pipes-prefix-length-edge#task#1 and #task#3, pipes-list-pipes-state-enum-edge#task#1 and #task#3, pipes-list-pipes-state-filter-accepts-unlisted-values#task#2, #task#3 and #task#4.

No open issue covers these: the open pipes validation issue 20261217T085433Z-pipes-createpipe-updatepipe-listpipes-tagresource-validation-diverges-list.md is about list-length message text, target batch-size caps, Kinesis parameters, S3 log OutputFormat, NextToken binding and TagResource message encoding — it says nothing about name-identified lookups answering 400 instead of 404, nor about ListPipes refusing its filter arguments.

## Evidence
Cause 1 — DeletePipe with a 73-character name: expected HTTP 404, __type 'NotFoundException', message 'Pipe sim2real-probe-pipes-dl-bda0f87b33d44ac206ba18d3830c0cd838e464886 does not exist.'; got HTTP 400, __type 'ValidationException', message "1 validation error detected: Value 'sim2real-probe-pipes-dl-bda0f87b33d44ac206ba18d3830c0cd838e464886' at 'name' failed to satisfy constraint: Member must have length less than or equal to 64". Same divergence on the pattern edge and on the outside-pattern-answers-not-found fixture (3 steps in the cluster).
Cause 2 — DescribePipe: expected HTTP 404 'NotFoundException' / 'Pipe <name> does not exist.'; got HTTP 400 'ValidationException' with the same constraint sentence (2 steps).
Cause 3 — StartPipe: expected HTTP 404 'NotFoundException' / 'Pipe <name> does not exist.'; got HTTP 400 'ValidationException' (3 steps).
Cause 4 — StopPipe: expected HTTP 404 'NotFoundException' / 'Pipe <name> does not exist.'; got HTTP 400 'ValidationException' (3 steps).
Cause 5 — UpdatePipe: expected HTTP 404 'NotFoundException' / 'Pipe <name> does not exist.'; got HTTP 400 'ValidationException' (2 steps).
Cause 6 — ListPipes: expected HTTP 200 with $.Pipes == []; got HTTP 400 with $.Pipes absent, across 10 steps covering an over-long NamePrefix, an off-pattern NamePrefix, and DesiredState/CurrentState values outside the modelled enum.
In every case the status, the error code and the message text diverge together; only the <name> value inside the message is per-request.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: DELETE /v1/pipes/<65+ character name>, then DELETE with a name containing a character outside ^[\.\-_A-Za-z0-9]+$; read the status, __type and message.
3. Cause 2: GET /v1/pipes/<65+ character name> and GET with an off-pattern name.
4. Cause 3: POST /v1/pipes/<65+ character name>/start and the off-pattern variant.
5. Cause 4: POST /v1/pipes/<65+ character name>/stop and the off-pattern variant.
6. Cause 5: PUT /v1/pipes/<65+ character name> with a valid RoleArn body, and the off-pattern variant.
7. Cause 6: GET /v1/pipes?NamePrefix=<65+ characters>, with an off-pattern prefix, and with DesiredState set to a value outside [RUNNING, STOPPED]; each must answer 200 with Pipes: [].
8. Re-replay fixture pipes-delete-pipe-name-length-edge step task#1 plus every fixture#step in trace_ids.
