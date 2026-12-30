Issue-Source: trace-sweep-divergence
Issue-Trace: polly-speech-synthesis-task-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-speech-synthesis-task-lifecycle
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|StartSpeechSynthesisTask|2xx->2xx|$.SynthesisTask.OutputUri
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: 53b21ab171623d29cafae6c58a97f70795fa201e

# Polly StartSpeechSynthesisTask announces OutputUri at an address the caller never reached, so the task's output object is unfetchable

> _Note: this issue was identified against the code base at commit `53b21ab171623d29cafae6c58a97f70795fa201e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisTask

## Description
1 cause.

Cause 1 of 1: StartSpeechSynthesisTask returns 200 with a well-formed SynthesisTask, but the task's `OutputUri` is rooted at a socket the answering request did not arrive on, so the pathway it hands the client identifies no object.

AWS: Smithy: StartSpeechSynthesisTask (POST /v1/synthesisTasks, 200) -> StartSpeechSynthesisTaskOutput.SynthesisTask; member SynthesisTask$OutputUri is documented as the "Pathway for the output speech file", i.e. the URL of the object the completed task writes into the bucket named by the required input member OutputS3BucketName (pattern ^[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9]$) at the key formed from OutputS3KeyPrefix plus the minted task id plus the extension of OutputFormat. The recorded response shows the general form: an S3 object URL for the request's own Region addressing the request's bucket and the task's key path-style -- host `s3.<region>.amazonaws.com`, path `/<OutputS3BucketName>/<OutputS3KeyPrefix><taskId>.<ext>`. The requirement is the *addressability*: the URI must be an address at which the caller that received it can GET the object the task wrote. The literal host, port, region label and the task-id component of the key in the recording are per-run/per-environment values filling that template, not part of it.

Emulator: the OutputUri is announced as `https://<loopback>:<some-port>/<bucket>/<key>.mp3`, rooted at the socket this process is internally served on rather than at the endpoint the answering request arrived on. In the replayed step the emulator answers the corpus on one data listener but announces the output pathway on a different port, and the replay harness reports `$.SynthesisTask.OutputUri: resource_not_identified` -- following the announced pathway reaches no object at all. The bucket and the path-style `/<bucket>/<key>` shape beneath the base are correct; only the base is wrong.

The emulator's own stated rule agrees that this is a defect: services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs documents that the pathway "has to lead back to the object storage of THIS emulator, reached at the address the ANSWERING request arrived on" and that "[a] location frozen at creation time would hand the client that reads the task an address only the client that started it could reach". Its own unit table asserts that a request a front end re-addressed to this process is announced at the address the client dialled. On the replayed path that reading does not hold: the announcement falls back to this process's internal serving socket.

Hypothesis: the request reaches the handler re-addressed to the process's internal socket with no statement of the address the client dialled (no x-forwarded-host / x-forwarded-port), so announced_emulator_base takes the upstream socket as if it were the client's endpoint.

Why: the entire point of the asynchronous synthesis API is that a client polls to a terminal status (or waits on the SnsTopicArn notification) and then fetches the object OutputUri names. A client that does exactly that against the emulator gets a connection failure or a 404 against an address nothing serves, so the synthesized audio can never be retrieved even though the task reports completion and the object was in fact written into the bucket. Any SDK/CLI workflow of the shape start -> wait -> download is broken, and so is anything that stores the returned OutputUri and hands it to another reader.

Fix: the output-location announcement, not the task record or the delivery. `announced_output_base` in services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs (and the shared `service_common::data_plane_addressing::announced_emulator_base` it delegates to) must root the pathway at the endpoint the answering request arrived on -- the address stated by the forwarding front end where there is one, otherwise the Host the client dialled, and only as a last resort the base this process is served at -- so the base announced is an address the receiving caller can reach. The call site to re-check is the `announced_output_base(ctx)` / `synthesis_task(&stored, &announced_base)` pair in services/service-com-amazonaws-polly-parrot-v1/src/ops/start_speech_synthesis_task.rs, and the same composition is used by the GetSpeechSynthesisTask / ListSpeechSynthesisTasks reads, which must stay consistent with it.

Not covered by an existing issue: the open issue 20261022T175007Z-polly-startspeechsynthesistask-stub.md declares StartSpeechSynthesisTask an unimplemented scaffold answering 501; the operation now answers 200 and persists a task, and this divergence is about the address it announces, which that issue does not describe. The divergence carries no `owned_by` and no `stub_path`.

Traces: polly-speech-synthesis-task-lifecycle#task#2 (StartSpeechSynthesisTask, expected 200 / got 200, diverging only on $.SynthesisTask.OutputUri).

## Evidence
Fixture polly-speech-synthesis-task-lifecycle, step task#2, operation StartSpeechSynthesisTask, verdict mismatch (expected status 200, actual status 200).

Replay detail, verbatim:
  $.SynthesisTask.OutputUri: resource_not_identified (expected 'https://s3.us-west-2.amazonaws.com/sim2real-probe-polly-synthbucket-b579c014/ffb4619c-db31-4696-9ca7-de10defc06c2.mp3', got 'https://127.0.0.1:36085/sim2real-probe-polly-synthbucket-b579c014/132a6190-578d-4a32-892f-7b41f4ccb8da.mp3')

Reading of that pair:
  - fixed text / structure that IS the requirement: the URI is an object address of the form <base>/<OutputS3BucketName>/<key>, where <base> is an endpoint the receiving caller can reach and <key> is the key the task's completion actually wrote the object at.
  - values taken from the request and from state: the bucket `sim2real-probe-polly-synthbucket-b579c014` comes from the request's OutputS3BucketName (it matches), and the key's leading component is the minted task id, so the differing UUIDs (ffb4619c-... vs 132a6190-...) and the `.mp3` suffix from OutputFormat are per-run values, NOT a divergence.
  - the divergence: the announced base. The emulator announced `https://127.0.0.1:36085`, a socket other than the data listener the replay reached it on (the run's health probe reports the accepting data listener on a different port), and the harness classified the field `resource_not_identified` -- nothing is served behind the announced pathway. The specific host and port numbers are environment values; what is filed is that the announced base is not an address the answering request arrived on.

Emulator-side code the behavior comes from:
  - services/service-com-amazonaws-polly-parrot-v1/src/ops/start_speech_synthesis_task.rs:546-547 -- `let announced_base = crate::state::announced_output_base(ctx); let reported = crate::state::synthesis_task(&stored, &announced_base);`
  - services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs:66-85 -- `announced_output_base` delegating to `service_common::data_plane_addressing::announced_emulator_base(parts, served_base)`; the module header (lines 8-47) states the rule the replayed response violates.

Other polly steps in the same corpus that exercise the task record (status, creation time, billed characters, bucket, format) pass, so the task record itself is right and the defect is isolated to the announced base of OutputUri.

## Steps to Reproduce
1. Boot the polly emulator from this checkout and reach it on its data listener (i.e. the endpoint a client is configured with).
2. Create the output bucket, then call StartSpeechSynthesisTask with OutputFormat=mp3, a valid VoiceId, Text, and OutputS3BucketName set to that bucket.
3. Read SynthesisTask.OutputUri from the 200 response. Observe its base is this process's internal serving socket, not the endpoint the call was made to.
4. Poll GetSpeechSynthesisTask until the task reaches a terminal status, then issue an HTTP GET for the returned OutputUri exactly as a client would. Observe the fetch does not reach the object (nothing is served at the announced address), although the object was written into the named bucket at the announced key.
5. Replay fixture polly-speech-synthesis-task-lifecycle, step task#2, and observe `$.SynthesisTask.OutputUri: resource_not_identified`.
