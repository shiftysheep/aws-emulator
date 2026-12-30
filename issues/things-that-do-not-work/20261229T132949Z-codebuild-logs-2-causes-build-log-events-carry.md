Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__logs.codebuild-default-log-group-stream-logs-each-phase-with-container-runner-lines codebuild__logs.codebuild-failed-build-command-logs-its-exit-status-and-post-build-still-runs
Issue-Key: codebuild__logs.codebuild-default-log-group-stream-logs-each-phase-with-container-runner-lines|run#10|AssertionError|assert f"{marker}\n" in unprefixed, (
Issue-Key: codebuild__logs.codebuild-failed-build-command-logs-its-exit-status-and-post-build-still-runs|_assert_in_order#12|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codebuild__logs: 2 causes — build log events carry no `[Container] <timestamp>` runner prefix and omit every phase-transition line, and the build command's stdout event is not newline-terminated

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Both failing checks in this service are about what a build writes into its default CloudWatch Logs stream (/aws/codebuild/<project>, stream = the build id's UUID suffix). The group, stream and the per-phase 'Phase complete:' results are correct; the runner framing is not. This is not the open issue 20261022T172625Z-codebuild-logs-codebuild-cloudwatch-logs-builds-fault-at-provisioning-so.md (builds now reach SUCCEEDED and events are delivered).

Cause 1 of 2: the log events are plain text with no CodeBuild runner prefix, and the phase-entry/phase-context lines are missing entirely.
AWS: recorded behavior only (documented at view-build-details#view-build-phases). Every line the CodeBuild agent itself writes is an event of the form `[Container] YYYY/MM/DD HH:MM:SS.ffffff <text>\n` — the fixed parts are the literal `[Container] ` marker, the `YYYY/MM/DD HH:MM:SS.ffffff` timestamp format and the text; the date/time values come from the build's clock. For a NO_SOURCE build these runner lines appear in order: `Phase is DOWNLOAD_SOURCE`, `Phase complete: DOWNLOAD_SOURCE State: SUCCEEDED`, `Phase context status code:  Message: `, then for each of INSTALL, PRE_BUILD, BUILD, POST_BUILD an `Entering phase <PHASE>` line, the phase's `Running command <command>` lines, `Phase complete: <PHASE> State: <STATE>` and a `Phase context status code: <code> Message: <message>` line (empty code/message when the phase had no context; `COMMAND_EXECUTION_ERROR` / `Error while executing command: <command>. Reason: exit status <n>` for a failed command — the fixed text around the command string and the exit status taken from the command that failed).
Emulator: the delivered events are bare strings with no `[Container] <date> <time>` prefix at all — the failed-build check reports `runner lines: []` after prefix-matching every event — and no `Entering phase <PHASE>`, `Phase is DOWNLOAD_SOURCE` or `Phase context status code: ... Message: ...` event is produced; only `Running command ...`, the command stdout, `Phase complete: ...` and a single phase-context line for the failed phase appear.
Why: a client that parses build logs (the console's phase view, log-tailing tools, anything that splits agent lines from command output by the `[Container]` prefix) cannot tell runner lines from command output, and cannot see when a phase was entered or what context a phase ended with.
Fix: the build runner's log emitter — the component that writes the build's events into the CloudWatch Logs stream — must prefix every agent-authored line with `[Container] <timestamp> ` and must emit the phase-entry and phase-context lines for every phase.
Traces: codebuild__logs.codebuild-default-log-group-stream-logs-each-phase-with-container-runner-lines, codebuild__logs.codebuild-failed-build-command-logs-its-exit-status-and-post-build-still-runs

Cause 2 of 2: the command's stdout is delivered as an event without its trailing newline.
AWS: recorded behavior only. A command's own output is delivered as an event of its own, unprefixed, terminated by `\n` (the check asserts `f"{marker}\n"` is among the unprefixed events).
Emulator: the event message is the bare output with no trailing newline — the delivered unprefixed event is 'sim2real-build-out-<id>' and the check reports it "is not a line of its own without the runner prefix".
Why: a consumer that reassembles a build log by concatenating event messages gets all output run together on one line.
Fix: the same log emitter must preserve the newline terminator on command-output events.
Traces: codebuild__logs.codebuild-default-log-group-stream-logs-each-phase-with-container-runner-lines

## Evidence
codebuild__logs.codebuild-default-log-group-stream-logs-each-phase-with-container-runner-lines — AssertionError: the command's output 'sim2real-build-out-<id>' is not a line of its own without the runner prefix: ['Running command echo sim2real-build-out-<id>', 'sim2real-build-out-<id>', 'Phase complete: SUBMITTED State: SUCCEEDED', 'Phase complete: QUEUED State: SUCCEEDED', 'Phase complete: PROVISIONING State: SUCCEEDED', 'Phase complete: DOWNLOAD_SOURCE State: SUCCEEDED', 'Phase complete: INSTALL State: SUCCEEDED', 'Phase complete: PRE_BUILD State: SUCCEEDED', 'Phase complete: BUILD State: SUCCEEDED', 'Phase complete: POST_BUILD State: SUCCEEDED'] — note every event is unprefixed, so the expected `[Container] <date> <time> <text>` runner lines are absent and `Phase is DOWNLOAD_SOURCE` / `Entering phase INSTALL|PRE_BUILD|BUILD|POST_BUILD` / `Phase context status code:  Message: ` never appear.

codebuild__logs.codebuild-failed-build-command-logs-its-exit-status-and-post-build-still-runs — AssertionError: 'Entering phase BUILD' missing or out of order in the build log; runner lines: []; events: ['Running command exit 3', 'Running command echo sim2real-post-out-<id>', 'sim2real-post-out-<id>', 'Phase complete: SUBMITTED State: SUCCEEDED', ..., 'Phase complete: BUILD State: FAILED', 'Phase context status code: COMMAND_EXECUTION_ERROR Message: Error while executing command: exit 3. Reason: exit status 3', 'Phase complete: POST_BUILD State: SUCCEEDED'] — `runner lines: []` is the prefix-matched subset, i.e. not one event carried the `[Container] <timestamp>` prefix.

## Steps to Reproduce
1) CreateProject with source NO_SOURCE, artifacts NO_ARTIFACTS and NO logsConfig, so the build logs to /aws/codebuild/<project>; buildspec `version: 0.2` with a build phase running `echo <marker>`.
2) StartBuild and poll BatchGetBuilds until buildComplete; take logs.groupName/logs.streamName from the build.
3) FilterLogEvents on that group/stream with startFromHead=true and read every event message: no message matches `^\[Container\] \d{4}/\d{2}/\d{2} \d{2}:\d{2}:\d{2}\.\d{6} (.*)\n$`, no `Entering phase <PHASE>` / `Phase is DOWNLOAD_SOURCE` / `Phase context status code: ... Message: ...` lines exist, and the `<marker>` event has no trailing newline.
4) Repeat with a build phase that runs `exit 3` and a post_build phase that echoes a marker to see the same missing framing around the FAILED BUILD phase.
