Issue-Source: trace-sweep-divergence
Issue-Trace: polly-speech-synthesis-task-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-speech-synthesis-task-lifecycle
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|StartSpeechSynthesisTask|2xx->2xx|$.SynthesisTask.OutputUri
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: a85e12c11530ec709746b28412e942f769a2da19

# Polly StartSpeechSynthesisTask announces SynthesisTask.OutputUri at an unreachable process-local address instead of the object-store endpoint serving the task output

> _Note: this issue was identified against the code base at commit `a85e12c11530ec709746b28412e942f769a2da19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisTask

## Description
StartSpeechSynthesisTask answers 200 with a well-formed SynthesisTask whose every other member matches, but the one member whose whole purpose is to let the caller FETCH the rendered audio - SynthesisTask$OutputUri - is rooted at an address the answering process publishes for itself rather than at the object-store endpoint the caller is actually talking to, so the replay could not identify the output object at the announced pathway at all (verdict: resource_not_identified).

Cause 1 of 1 (fixture polly-speech-synthesis-task-lifecycle, step task#2 - StartSpeechSynthesisTask, $.SynthesisTask.OutputUri):

AWS: Smithy (services/service-com-amazonaws-polly-parrot-v1/smithy-model/com-amazonaws-polly-parrot-v1.json) models StartSpeechSynthesisTask as POST /v1/synthesisTasks -> 200 returning SynthesisTask, with OutputS3BucketName (required, pattern ^[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9]$) and the optional OutputS3KeyPrefix naming WHERE the output is written; smithy_query(query="doc", shape="SynthesisTask", member="OutputUri") documents OutputUri only as "Pathway for the output speech file", so the URI's FORM is recorded behavior only. The recording shows the rule: the pathway is an address served by the OBJECT STORE that holds the task's output, addressing the object the start call named - the bucket from OutputS3BucketName and the key <OutputS3KeyPrefix><TaskId>.<extension for OutputFormat> - and that address is one the caller, configured with the endpoint it issued the start call against, can follow and GET the object from. In the recording that is the regional S3 endpoint for the task's Region with the object path-style beneath it; the regional hostname itself is the recording's environment and is NOT the requirement.

Emulator: for the same request it answers 200 and reports OutputUri rooted at a bare loopback authority that the answering process publishes for ITSELF - a scheme://127.0.0.1:<process-local port> base - with the correct path-style /<bucket>/<key> beneath it. That base is not the endpoint the request arrived on (the replay reached the emulator's data listener on a DIFFERENT port than the one announced) and is not an object-store endpoint, so nothing serves the announced object there and the replay's resolution of the pathway fails with resource_not_identified rather than with a value mismatch. The bucket, key, TaskId and OutputFormat extension in the path are all correct; only the authority the object is rooted at is wrong. Note that services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs documents exactly the intended rule ("rooted at ... the address the ANSWERING request arrived on") and its unit table asserts it, so the defect is in WHICH address the live composition selects for a request whose Host names an AWS endpoint, not in the documented intent: the fallback hands back this process's own served base instead of the front-door address the caller reached.

Why: OutputUri is the ONLY handle a client gets on an asynchronous synthesis result. A client that polls GetSpeechSynthesisTask until COMPLETED and then follows OutputUri - to download the audio, to hand the URL to a player, or to split it back into bucket + key for a GetObject call against its configured endpoint - gets an authority it cannot reach from where it issued the request, so the audio the task really did write is unretrievable and the whole async path appears to succeed while delivering nothing. SnsTopicArn consumers that forward the pathway to another process are broken the same way, since the announced authority is private to the answering process.

Fix: the output-location composition this operation's handler serializes through - the announced base selection in services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs (announced_output_base) and the shared service_common::data_plane_addressing::announced_emulator_base reading it delegates to - must root the pathway at the endpoint the answering request actually arrived on (the emulator's object-store front door the caller is configured with), not at the port this process happens to be served on internally; the object identity (bucket + key) already assembled by start_speech_synthesis_task.rs is correct and must be kept.

Traces: polly-speech-synthesis-task-lifecycle#task#2.

Related open issue: 20261022T175007Z-polly-startspeechsynthesistask-stub.md ("Implement polly StartSpeechSynthesisTask: unimplemented scaffold stub") is stale for this - the operation IS implemented and this replay reported no stub for it, so that issue does not cover this divergence.

## Evidence
Fixture polly-speech-synthesis-task-lifecycle, step task#2, operation StartSpeechSynthesisTask: expected HTTP 200, actual HTTP 200; divergence at $.SynthesisTask.OutputUri with verdict mismatch / detail "resource_not_identified".

Expected pathway (recording): https://s3.us-west-2.amazonaws.com/<OutputS3BucketName>/<TaskId>.mp3 - fixed text is the scheme + an object-store endpoint host + path-style /<bucket>/<key>; the variable parts are the bucket from the request's OutputS3BucketName, the key <OutputS3KeyPrefix><TaskId>.<ext>, and the Region. The recorded literal (bucket sim2real-probe-polly-synthbucket-602f3eac, TaskId ffb4619c-db31-4696-9ca7-de10defc06c2, host s3.us-west-2.amazonaws.com) is that one run's values filling the template and is NOT the requirement.

Actual pathway: https://127.0.0.1:33385/<OutputS3BucketName>/<TaskId>.mp3 - correct path-style object path under an authority that is the answering process's own served base, which is not the address the request arrived on (the emulator's data listener accepted on :43379 for this replay) and not an object-store endpoint; the output object therefore cannot be resolved at the announced pathway.

Model facts used: smithy_query(operation="StartSpeechSynthesisTask") -> POST /v1/synthesisTasks, 200, output SynthesisTask; OutputS3BucketName required with bucket-name pattern, OutputS3KeyPrefix optional; smithy_query(query="doc", shape="SynthesisTask", member="OutputUri") -> "Pathway for the output speech file" (no form stated, hence recorded behavior only for the authority).

Code read: services/service-com-amazonaws-polly-parrot-v1/src/ops/start_speech_synthesis_task.rs lines ~498-513 (task id minted, output_key built from prefix + task id + format, stored as bucket+key identity); services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs lines 51-79 (announced_output_base / announced_object_uri) and its test table at lines 116-289, which asserts the intended "address the answering request arrived on" rule.

## Steps to Reproduce
1. Boot the emulator from this checkout and note the address/port its data listener is reached on.
2. Replay fixture polly-speech-synthesis-task-lifecycle step task#2: POST /v1/synthesisTasks with the fixture's Text/VoiceId/OutputFormat and OutputS3BucketName (plus OutputS3KeyPrefix if present).
3. Read $.SynthesisTask.OutputUri from the 200 response: its path is /<bucket>/<TaskId>.<ext> as expected, but its authority is the answering process's own loopback base rather than the endpoint the request was issued against.
4. Follow that URI (or re-derive bucket+key from it and GET the object through the endpoint the client is configured with) after the task reaches COMPLETED: the announced authority does not serve the object, which is what the replay reports as resource_not_identified.
5. The requirement: the pathway must be rooted at the object-store endpoint reachable from the caller that received the task (the emulator address the answering request arrived on), with the bucket and key path-style beneath it. Re-replay this step to confirm.

## Resolution

The selection this report names — "the fallback hands back this process's own served base instead of
the front-door address the caller reached", for a request whose `Host` names an AWS endpoint — is
fixed, in the one composition every announcing service reads it from
(`service_common::data_plane_addressing`), and the residual difference from the recording (the
regional object-store hostname) is declined as the per-environment value this report itself states is
not the requirement.

What changed. The announced-address composition read two things: the whole authority of a stated
endpoint of this emulator, else the authority this process is SERVED at. A request that addressed one
of AWS's own endpoint hostnames fell to the served base, discarding the one thing such a request does
state about where it arrived — the PORT. AWS answers every endpoint of its own at the default port of
the scheme it is dialled over, so such a host carrying any other port names no endpoint of AWS's: the
client's own resolution maps that name onto this deployment and the port it dialled is this
emulator's front door. The composition now reads that port (`dialled_emulator_port`) between its two
legs and announces it under the host this process answers on — never the AWS host itself, which a
client resolving it elsewhere would follow out of the emulated environment. The object's identity
(the bucket, and the key built from the prefix, the `TaskId` the same response reports and the
format's suffix) is unchanged, and every report of a task still composes its pathway per response.

Why the replay key stays mismatched. The replayed wire client states one of AWS's own endpoint
hostnames and no port, and no forwarding front end states one either, so that request carries nothing
at all about the front door it was dialled at and the announcement is the address this process is
served at. The recorded authority (`s3.<region>.amazonaws.com`) is one this emulator must not
announce — a client sent there leaves the emulated environment, which is the defect an earlier sweep
filed as `host_not_own` on this same member — and this report states the recorded hostname is the
recording's environment rather than the requirement. What a client handed the announced pathway
reaches IS the object: the suites below follow it with an object-store client whose endpoint is the
announced base, path-style, and read the bytes the completion wrote.

Evidence added: rows in `services/common/src/data_plane_addressing.rs` (the announced-authority, the
announced-base, the stored-authority and the host-and-port tables) for a caller that dialled one of
AWS's own hostnames at this emulator's front door, at the port its own scheme serves, and on an
emulator served at no address; the same row in
`services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs`'s addressing table; and
the end-to-end rows in `tests/all/speech_synthesis_task_creation.rs` and
`tests/all/speech_synthesis_task_creation/announced_output_location_per_reader.rs`, which start and
read a task through such an address and follow the announced pathway to the written object.
