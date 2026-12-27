Issue-Source: trace-sweep-divergence
Issue-Trace: list-action-executions-latest-execution-id-pattern
Issue-Step: setup#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-action-executions-latest-execution-id-pattern list-deploy-action-execution-targets-pipeline-name-pattern list-pipeline-executions-succeeded-in-stage-name-length manual-stage-rollback-to-earlier-run pipeline-untag-removes-only-named-keys put-action-revision-action-name-length put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval codepipeline-gpn-traj-creation-run-failed-at-source-read-path
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].entityUrl
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 86acb4c4614224367d455d8d2600eeaa0670e431

# codepipeline GetPipelineState emits action entityUrl on the real AWS console host instead of its own announced endpoint (2 causes)

> _Note: this issue was identified against the code base at commit `86acb4c4614224367d455d8d2600eeaa0670e431`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
GetPipelineState renders each ActionState.entityUrl by expanding the action type's entityUrlTemplate ({Console}/..., {Region}, {Config:...}) against the real AWS console origin, so every entityUrl the emulator serves names a host it is not reachable on. Two causes, one per action family exercised by the corpus.

Cause 1 of 2 — S3-source action state (fixture list-action-executions-latest-execution-id-pattern, step setup#7; 9 affected steps across 9 fixtures).
AWS: Smithy codepipeline-2015-07-09, GetPipelineState -> GetPipelineStateOutput.stageStates[].actionStates[].entityUrl, documented as "A URL link for more information about the state of the action, such as a deployment group details page." The model constrains neither host nor shape, so this is recorded behavior only: on AWS the value is the action type's settings.entityUrlTemplate expanded for that action, and it resolves to an origin the caller can actually reach for the account under test.
Emulator: answers HTTP 200 and serves stageStates[0].actionStates[0].entityUrl expanded to the fixed public console origin (the S3 source action renders the console S3 home URL with the request's region appended). Replay verdict host_not_own: the emulator announced an address other than the one it is reached on, so the string matches the recording's text while pointing off the emulator entirely.
Why: a client that follows entityUrl — a console, a CI dashboard link, or any test that fetches the URL to assert on action state — is sent to the public AWS console origin rather than to the emulator, so the link resolves against something outside the emulated account (or not at all in an isolated environment) instead of the emulated action.
Fix: the GetPipelineState handler's entityUrl/externalExecutionUrl rendering — the template expansion that substitutes {Console} must resolve to the emulator's own announced endpoint (the same origin the request arrived on) rather than a hard-coded console origin; the same substitution feeds the action-type catalog's settings templates.
Traces: list-action-executions-latest-execution-id-pattern#setup#7, plus the other 8 cluster members list-deploy-action-execution-targets-pipeline-name-pattern#setup#7, list-pipeline-executions-succeeded-in-stage-name-length#setup#7, manual-stage-rollback-to-earlier-run#setup#8, manual-stage-rollback-to-earlier-run#setup#14, pipeline-untag-removes-only-named-keys#setup#8, put-action-revision-action-name-length#setup#7, put-action-revision-starts-run-on-new-object-version#setup#8, stop-execution-abandons-pending-approval#setup#8.

Cause 2 of 2 — CodeCommit-source and Lambda-invoke action states (fixture codepipeline-gpn-traj-creation-run-failed-at-source-read-path, step task#10).
AWS: same modeled member as above; the recording does not pin the literal value (it is recorded as shaped-not-asserted), so this is recorded behavior only — AWS returns an entityUrl whose origin is reachable for the caller.
Emulator: answers HTTP 200 and serves stageStates[0].actionStates[0].entityUrl as a public-console CodeCommit repository browse URL for the pipeline's source repository, and stageStates[1].actionStates[0].entityUrl as a public-console Lambda function URL for the invoke action's function. The second is flagged host_not_own on the same ground as Cause 1; the first diverges from the asserted shape for the same reason. In both the only request/state-derived parts are the repository name, branch, function name and region — the fixed part is the hard-coded console origin and path, which is what is wrong.
Why: identical to Cause 1 but for CodeCommit-source and Lambda-invoke actions, i.e. the defect is in the shared renderer and not specific to one provider's template, so every action type in a pipeline's state response leaks an unreachable origin.
Fix: same component — GetPipelineState's entityUrl rendering/template substitution, applied to every provider template rather than patched per action type.
Traces: codepipeline-gpn-traj-creation-run-failed-at-source-read-path#task#10.

No open issue owns these steps: the replay report lists owned_by empty for both clusters. The nearest open issues — 20261223T114515Z-codepipeline-listactiontypes-built-in-action-type-catalog-diverges.md and 20261225T050638Z-codepipeline-listruletypes-publishes-field-display-text-instead-of.md — concern the action-type/rule-type catalog contents, not the entityUrl a pipeline state response renders, and do not carry these replay keys.

## Evidence
Cause 1 — GetPipelineState, expected HTTP 200 / actual HTTP 200, key $.stageStates[0].actionStates[0].entityUrl, verdict host_not_own: expected 'https://console.aws.amazon.com/s3/home?region=us-west-2#', got 'https://console.aws.amazon.com/s3/home?region=us-west-2#' — the text matches but the announced host is not the one the emulator is reached on. Cluster of 9 steps (list-action-executions-latest-execution-id-pattern#setup#7 representative).

Cause 2 — GetPipelineState, expected HTTP 200 / actual HTTP 200: $.stageStates[0].actionStates[0].entityUrl value_mismatch (expected '<shaped-not-asserted>', got 'https://console.aws.amazon.com/codesuite/codecommit/repositories/<repo-name>/browse/<branch>?region=<region>'), and $.stageStates[1].actionStates[0].entityUrl host_not_own (expected '<shaped-not-asserted>', got 'https://console.aws.amazon.com/lambda/home?region=<region>#/functions/<function-name>'). In the recorded run the variable parts were the generated repository name, branch 'main', the generated Lambda function name and region us-west-2; the fixed console origin and path template are the defect, not those values.

In both causes the status (200) and the response shape are correct; only the origin the entityUrl announces diverges.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. Replay fixture 'list-action-executions-latest-execution-id-pattern' and stop at step setup#7: the S3-source pipeline is created and GetPipelineState is called. Inspect $.stageStates[0].actionStates[0].entityUrl — it is a public console origin, not the emulator's own endpoint (replay flags host_not_own). The same step recurs in list-deploy-action-execution-targets-pipeline-name-pattern#setup#7, list-pipeline-executions-succeeded-in-stage-name-length#setup#7, manual-stage-rollback-to-earlier-run#setup#8 and #setup#14, pipeline-untag-removes-only-named-keys#setup#8, put-action-revision-action-name-length#setup#7, put-action-revision-starts-run-on-new-object-version#setup#8, stop-execution-abandons-pending-approval#setup#8.
3. Replay fixture 'codepipeline-gpn-traj-creation-run-failed-at-source-read-path' to step task#10: GetPipelineState on a CodeCommit-source + Lambda-invoke pipeline returns both action states with entityUrl on the public console origin ($.stageStates[0] and $.stageStates[1]).
4. Confirm the fix by re-replaying both fixtures: every entityUrl must resolve against the endpoint the request arrived on, with repository/branch/function/region still taken from the pipeline declaration and the request.
