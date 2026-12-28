Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.weighted-alias-on-latest-primary-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.weighted-alias-on-latest-primary-rejected|run#28|AssertionError|assert {r[0] for r in runs} == {v1, v2}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96

# A weighted alias accepted with AdditionalVersionWeights routes every invoke to the primary version, so the configured traffic split never happens

> _Note: this issue was identified against the code base at commit `dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### lambda` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it owned by no open issue.

Cause 1 of 1: CreateAlias accepts and echoes an AliasRoutingConfiguration, but the invoke path ignores AdditionalVersionWeights and always executes the alias's primary FunctionVersion.

AWS: Smithy (com.amazonaws.lambda#AWSGirApiService) models CreateAlias(POST /2015-03-31/functions/{FunctionName}/aliases, 201) and UpdateAlias with member RoutingConfig -> AliasRoutingConfiguration, whose only member AdditionalVersionWeights is a map of AdditionalVersion (@pattern ^[0-9]+$) to Weight (double, @range 0.0-1.0), documented as "The second version, and the percentage of traffic that's routed to it" and pointing at the traffic-shifting guide (https://docs.aws.amazon.com/lambda/latest/dg/configuring-alias-routing.html). Invoke (POST /2015-03-31/functions/{FunctionName}/invocations) reports which version actually ran in the X-Amz-Executed-Version response header (output member ExecutedVersion, @pattern ^(\$LATEST|[0-9]+)$). On AWS, invoking an alias whose primary is published version <vB> with AdditionalVersionWeights {<vA>: 0.5} runs <vA> for roughly half of the requests and <vB> for the rest: over a dozen invocations both versions are reached, each returning its OWN code, and each response's ExecutedVersion names the version that ran. The weight is a routing instruction, not metadata.

Emulator: the control-plane half is right — CreateAlias is accepted and the response's RoutingConfig.AdditionalVersionWeights echoes the requested {<vA>: 0.5} (the check asserts that and it passes) — but the data plane never honours it. Twelve consecutive synchronous Invokes of `<function>:<alias>` all returned ExecutedVersion = the alias's primary version and that version's payload; the additional weighted version was never executed once. The check failed on `assert {r[0] for r in runs} == {v1, v2}` with "the accepted 50/50 split must reach both 1 and 2 over 12 invokes, got ['2']". Any single run can legitimately be lopsided, but 12/12 on the primary with zero hits on a 0.5-weighted sibling is the configuration being ignored, not sampling noise. The preceding legs of the same check pass, so the refusal of a weighted alias on $LATEST and the alias's own ExecutedVersion reporting are already correct.

Why: a client relying on AWS's behavior uses alias traffic shifting to run canary/linear deployments — send 10% of production traffic to a new version, watch it, then shift the rest. Against this emulator the new version receives no traffic at all while both the API response and GetAlias claim the split is in effect, so a canary rollout silently validates nothing, a rollback test exercises nothing, and any test that asserts both versions are reached (or that a bad canary version produces errors) passes or fails for the wrong reason.

Fix: the Invoke handler's version-resolution step for alias qualifiers — the point where an alias is resolved to a function version must consult the alias's RoutingConfig.AdditionalVersionWeights and pick between the primary FunctionVersion and the weighted additional version per request, then report the chosen version in ExecutedVersion. The alias state already stores the weights (they read back), so this is the invoke-path resolver, not CreateAlias/UpdateAlias validation or the alias store.

Not covered by the open issue 20261217T065200Z-lambda-control-plane-10-causes-oversize-requests-answer.md, which carries the sibling weighted-alias checks (dead-letter-queue validation on weighted alias create/update/repoint) and none of this check's replay key: those are control-plane validations, this is invoke-time routing.

Traces: lambda.weighted-alias-on-latest-primary-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3553/4305 passed (82.5%), 546 mismatched, 206 errored, 0 skipped, bootstrap_signal false.

[mismatch] lambda.weighted-alias-on-latest-primary-rejected
  check_lambda_weighted_alias_on_latest_primary_rejected.py:193
    assert {r[0] for r in runs} == {v1, v2}, (
  AssertionError: the accepted 50/50 split must reach both 1 and 2 over 12 invokes, got ['2']

What passed first, and therefore is not at issue:
  - CreateAlias(FunctionVersion="$LATEST", RoutingConfig={AdditionalVersionWeights:{<vA>:0.5}}) is refused with InvalidParameterValueException / HTTP 400 / "$LATEST is not supported for an alias pointing to more than 1 version", and GetAlias then answers ResourceNotFoundException / 404 "Cannot find alias arn: <function-arn>:<alias>".
  - UpdateAlias adding the same weight to an alias on $LATEST is refused identically.
  - Twelve invokes of the $LATEST alias all report ExecutedVersion '$LATEST' with $LATEST's code.
  - CreateAlias(FunctionVersion=<vB>, RoutingConfig={AdditionalVersionWeights:{<vA>:0.5}}) is ACCEPTED and its response RoutingConfig.AdditionalVersionWeights equals {<vA>: 0.5}.

EXPECTED (AWS): over 12 synchronous Invokes of the weighted alias, the set of X-Amz-Executed-Version values is {<vA>, <vB>} and each response body is the code of the version that ran.
ACTUAL (emulator): the set is {<vB>} — every one of the 12 invokes ran the primary version and returned its payload; no stray version or mismatched payload appeared, so the weighted version is simply never selected.
The literal version numbers in this run ('1' and '2') and the generated function name are per-run values filling the template, not part of the requirement; the requirement is that both the primary and the weighted additional version are reached and that ExecutedVersion names the one that ran.

Model grounding — smithy_query query="operation" operation="CreateAlias,UpdateAlias,Invoke" and query="shape" shape="AliasRoutingConfiguration,AdditionalVersionWeights" on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json: CreateAlias/UpdateAlias input RoutingConfig -> AliasRoutingConfiguration{AdditionalVersionWeights: map<AdditionalVersion(^[0-9]+$), Weight(double 0.0-1.0)>}, doc "The second version, and the percentage of traffic that's routed to it"; Invoke output ExecutedVersion is httpHeader X-Amz-Executed-Version. The split RATIO itself is not modelled and is recorded behavior only — the requirement asserted here is only that both versions are reached over 12 invokes, not an exact proportion.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check lambda.weighted-alias-on-latest-primary-rejected).
2. iam CreateRole with a lambda.amazonaws.com trust policy; lambda CreateFunction(Runtime="python3.12", Handler="index.handler", ZipFile=<index.py returning {"marker": "published"}>, Timeout=10).
3. lambda PublishVersion -> keep Version as <vA> (code marker "published").
4. lambda UpdateFunctionCode with a package whose marker is "second"; wait until State=Active/LastUpdateStatus=Successful; PublishVersion -> keep Version as <vB>.
5. lambda CreateAlias(Name="split", FunctionVersion=<vB>, RoutingConfig={"AdditionalVersionWeights": {<vA>: 0.5}}). Confirm the response echoes AdditionalVersionWeights {<vA>: 0.5} (it does).
6. Invoke `<function>:split` synchronously 12 times, recording X-Amz-Executed-Version (ExecutedVersion) and the decoded body each time.
7. Expect: both <vA> (body marker "published") and <vB> (body marker "second") appear across the 12 invokes. Observed: ExecutedVersion is <vB> and the body marker "second" on all 12; <vA> is never executed.
8. Re-replay lambda.weighted-alias-on-latest-primary-rejected and confirm it passes, including its earlier legs (the $LATEST weighted-alias refusals and the 12 $LATEST invokes), which must keep passing.
