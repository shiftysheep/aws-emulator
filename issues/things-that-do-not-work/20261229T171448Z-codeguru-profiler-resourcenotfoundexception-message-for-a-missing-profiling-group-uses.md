Issue-Source: trace-sweep-divergence
Issue-Trace: codeguruprofiler-findings-reports-page-size-and-missing-group
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeguruprofiler-findings-reports-page-size-and-missing-group
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguru-profiler|ListFindingsReports|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: 0b542a42fea809b6018f3ab1f3b9926eef536a96

# ResourceNotFoundException message for a missing profiling group uses non-AWS wording

> _Note: this issue was identified against the code base at commit `0b542a42fea809b6018f3ab1f3b9926eef536a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFindingsReports

## Description
Cause 1 of 1: ListFindingsReports against a profiling group that does not exist returns the right HTTP status (404) and the right error type (ResourceNotFoundException), but the `message` member carries emulator-invented wording instead of the message CodeGuru Profiler actually serves for a missing profiling group.

AWS: Smithy model `com-amazonaws-codeguruprofiler-codeguruprofiler` — ListFindingsReports (GET /internal/profilingGroups/{profilingGroupName}/findingsReports) models `ResourceNotFoundException` with httpError 404, errorKind client, whose only member is `message`. The model does not fix the message text, so the requirement is recorded behavior only: the recording shows AWS answering 404 with `__type` ResourceNotFoundException and message of the form `Profiling group for <accountId>/<profilingGroupName> does not exist!`. Fixed text: the literal prefix `Profiling group for `, the literal separator `/`, and the literal suffix ` does not exist!` (note the trailing exclamation mark and no trailing period). Variable parts: `<accountId>` is the caller's 12-digit AWS account id from the request's signing credentials, and `<profilingGroupName>` is the `profilingGroupName` httpLabel taken verbatim from the request URI. In the recorded step those variables happened to be the account `000000000000` and the group name `sim2real-probe-cgp-frghost-295f159e`; those values are the fixture's, not part of the requirement.

Emulator: replay of fixture `codeguruprofiler-findings-reports-page-size-and-missing-group` step `task#5` returned 404 (correct) but with message `CodeGuru Profiler can’t complete the operation because sim2real-probe-cgp-frghost-295f159e was not found.` — different fixed text entirely, no account-id qualification of the group, a typographic apostrophe, and a terminating period instead of `!`. Only `$.message` diverged; status and error type matched.

Why: clients and test suites that assert on, log, or parse the ResourceNotFoundException message to distinguish "profiling group missing" from other not-found conditions (and that extract the account/group pair from the message for diagnostics) see text that never appears in AWS. Anything matching the documented/recorded phrasing fails against the emulator, and the account-scoped identity of the missing resource is lost.

Fix: belongs in the codeguru-profiler ResourceNotFoundException construction for profiling-group lookups — the shared not-found error builder used by the ListFindingsReports handler must format `Profiling group for {accountId}/{profilingGroupName} does not exist!` from the request's account id and the `profilingGroupName` label, rather than the generic "CodeGuru Profiler can’t complete the operation because <name> was not found." template. Any other profiling-group-scoped operation sharing that builder should be checked for the same wording.

Traces: codeguruprofiler-findings-reports-page-size-and-missing-group#task#5.

Note: the other replayed codeguru-profiler divergence (PostAgentProfile accepting an invalid agent profile with 204) is already owned by open issue 20261022T213013Z-codeguru-profiler-postagentprofile-accepts-an-invalid-agent-profile-with-204.md and is not re-filed here. No other open codeguru-profiler issue covers this message defect.

## Evidence
Replay divergence (verdict=mismatch, divergence_key `service=codeguru-profiler|ListFindingsReports|status=404->404|keys=$.message`):
- Expected status 404, actual status 404 (match).
- $.message: value_mismatch — expected `Profiling group for 000000000000/sim2real-probe-cgp-frghost-295f159e does not exist!`, got `CodeGuru Profiler can’t complete the operation because sim2real-probe-cgp-frghost-295f159e was not found.`
- Fixture: codeguruprofiler-findings-reports-page-size-and-missing-group, step task#5, affected_count 1.
- Smithy: ListFindingsReports errors include ResourceNotFoundException (client, httpError 404); message is the sole member and its text is unconstrained by the model, so the recorded AWS wording is the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create no profiling group with the chosen name, then call ListFindingsReports: GET /internal/profilingGroups/<nonexistent-group>/findingsReports?startTime=<iso8601>&endTime=<iso8601> (as recorded in fixture codeguruprofiler-findings-reports-page-size-and-missing-group, step task#5).
3. Observe the 404 ResourceNotFoundException body: `message` reads `CodeGuru Profiler can’t complete the operation because <group> was not found.` instead of `Profiling group for <accountId>/<group> does not exist!`.
