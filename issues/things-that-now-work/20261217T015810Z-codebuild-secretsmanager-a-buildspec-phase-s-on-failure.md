Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__secretsmanager.codebuild-on-failure-retry-count-reruns-the-build-phase-until-a-secret-resolved-target codebuild__secretsmanager.codebuild-on-failure-retry-count-of-100-rejected-while-99-runs codebuild__secretsmanager.codebuild-unrecognised-on-failure-value-runs-the-phase-once-like-no-value
Issue-Key: codebuild__secretsmanager.codebuild-on-failure-retry-count-reruns-the-build-phase-until-a-secret-resolved-target|run#10|AssertionError|assert passed["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild__secretsmanager.codebuild-on-failure-retry-count-of-100-rejected-while-99-runs|run#10|AssertionError|assert control["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild__secretsmanager.codebuild-unrecognised-on-failure-value-runs-the-phase-once-like-no-value|run#11|AssertionError|assert control["buildStatus"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__secretsmanager: a buildspec phase's on-failure RETRY and retry-count never re-run the failing phase, so the build fails on its first attempt

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
1 cause.

Cause 1 of 1: a phase declared with a retry on failure is run exactly once.
AWS: recorded behavior (the buildspec reference documents phases.<phase>.on-failure and its retry form) — a BUILD phase whose on-failure declares a retry is re-run after a failing attempt, up to the declared count: with RETRY-2 the phase may run three times, so a command that only meets its target on the third attempt (here, once a Secrets Manager-resolved value is in place) ends the build SUCCEEDED; with RETRY-99 the first attempt already meets the target and the build ends SUCCEEDED, while a retry count of 100 is refused as out of range; and a bare RETRY with no count re-runs the failing phase once, so its second run meets the target.
Emulator: in all three scenarios the phase is run once and the build ends FAILED with phases {SUBMITTED SUCCEEDED, QUEUED SUCCEEDED, PROVISIONING SUCCEEDED, DOWNLOAD_SOURCE SUCCEEDED, INSTALL SUCCEEDED, PRE_BUILD SUCCEEDED, BUILD FAILED, POST_BUILD SUCCEEDED, UPLOAD_ARTIFACTS SUCCEEDED, FINALIZING SUCCEEDED, COMPLETED None} — the retry directive is parsed (no buildspec error is reported) but never acted on, and the accepted/refused retry-count boundary is therefore unobservable too.
Why: every buildspec that tolerates a flaky step by retrying it fails on the emulator where it succeeds on AWS, and a build that AWS reports SUCCEEDED is reported FAILED — the most consequential possible difference for a CI client.
Fix: the build runtime's phase executor — honour on-failure RETRY and its count by re-running the failing phase before moving on, and enforce the count's bounds.
Traces: codebuild__secretsmanager.codebuild-on-failure-retry-count-reruns-the-build-phase-until-a-secret-resolved-target, codebuild__secretsmanager.codebuild-on-failure-retry-count-of-100-rejected-while-99-runs, codebuild__secretsmanager.codebuild-unrecognised-on-failure-value-runs-the-phase-once-like-no-value.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__secretsmanager, 2/5 passed — all three failures report the same single-attempt phase list:
- "AssertionError: RETRY-2 allows three runs, enough for the third to meet the target; build was 'FAILED' with phases {... 'BUILD': 'FAILED', 'POST_BUILD': 'SUCCEEDED', 'UPLOAD_ARTIFACTS': 'SUCCEEDED', 'FINALIZING': 'SUCCEEDED', 'COMPLETED': None}".
- "AssertionError: RETRY-99 is an accepted count and the first run meets the target; build was 'FAILED' with phases {...}" (same list).
- "AssertionError: bare RETRY reruns the failing phase, so its second run meets the target; build was 'FAILED' with phases {...}" (same list).
The open issue 20261209T154136Z-codebuild-build-runtime-diverges-on-8-causes-buildspec.md covers on-failure ABORT/CONTINUE semantics for other checks; it carries none of these replay keys and does not cover the retry form.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a project whose buildspec BUILD phase fails on its first attempt (for example, it succeeds only once a Secrets Manager value is present) and declares on-failure with a retry count of 2.
3. StartBuild and poll BatchGetBuilds — the BUILD phase runs once and the build ends FAILED; on AWS the phase is re-run and the build ends SUCCEEDED.
4. Repeat with a retry count of 99 (accepted) and 100 (refused), and with a bare RETRY value.
5. Re-replay the three check ids in trace_ids.
