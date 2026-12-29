Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-lls-malformed-layer-name-vs-absent-name
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-lls-malformed-layer-name-vs-absent-name
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetLayerVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 828ec297093f83c93e4c484249a94c6234ea0655

# lambda GetLayerVersion layerName refusal quotes the model's quantified pattern instead of the pattern AWS reports

> _Note: this issue was identified against the code base at commit `828ec297093f83c93e4c484249a94c6234ea0655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLayerVersion

## Description
ONE net-new cause (Cause 1 of 1) from the wire replay of trace set simparity-wire-aws-v1, under the `lambda` service token, not marked ALREADY FILED (empty stub_path) and not OWNED (empty owned_by) by the replay report.

Cause 1 of 1: the ValidationException message for a malformed layerName path label quotes a regular expression that is not the one AWS reports.
AWS:      Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json): GetLayerVersion is GET /2018-10-31/layers/{LayerName}/versions/{VersionNumber}; LayerName targets LayerNameOrArn with @length min 1 max 2048 and @pattern ^(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$; the modeled error for a malformed label is a 400. Recorded behavior (the requirement, because the message AWS serves is NOT the model's pattern verbatim): HTTP 400 whose $.message is "<n> validation error detected: Value '<layerName>' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+". FIXED text: the whole sentence, including the regular expression AWS publishes for this member — unanchored, with `+` quantifiers, the ARN alternative parenthesized and the bare-name alternative NOT parenthesized. VARIABLE parts: the error count <n>, the rejected label echoed from the request path ('bad layer!' in this recording) and the member name 'layerName'.
Emulator: also HTTP 400 with the same status and the same leading sentence, but it renders the pattern from the Smithy trait with the anchors stripped instead of AWS's published form: "... Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})" — the `{1,140}` quantifiers in place of `+` on both alternatives, and the grouping shifted (one outer group over both alternatives rather than a group over the ARN alternative alone). $.message is the only diverging key; the status, error type and every other member match, and the same divergence occurs for both malformed-name probes in the fixture (task#1 and task#3).
Why:      the validation sentence is the contract a client or an operator matches on to tell a malformed layer name from a missing one. A caller that compares the emulator's message against AWS's — a recorded assertion, a log-scraping runbook, or a test that pins the refusal text — sees prose AWS never emits, and a caller that extracts the quoted pattern to re-validate input locally gets a pattern with a 140-character cap that AWS does not report, so it refuses or accepts labels differently from AWS. It also tells a reader the model's quantified trait is leaking into the wire wherever a pattern is echoed.
Fix:      the GetLayerVersion input validation for the layerName path label (the component that renders the ValidationException message for a @pattern failure): the constraint clause must carry the pattern AWS publishes for LayerNameOrArn rather than the Smithy @pattern string with its anchors removed, with the error count, member name and rejected label filled in from the request.
Traces:   lambda-lls-malformed-layer-name-vs-absent-name#task#1 and #task#3 (one cluster, affected_count 2).

Related: the open issue 20261224T064208Z-lambda-4-net-new-wire-causes-deletefunction-answers.md names an OVER-LENGTH layerName refusal in a different fixture (lambda-get-layer-version-name-length-edge) as its cause 4; this cluster is a different fixture and a different input class (a label with characters outside the pattern, well under the length bound) and the replay report leaves its owned_by empty, so it is not covered by that issue — but the two are the same message renderer and should be fixed together. The analogous resourceArn pattern divergence on PutResourcePolicy is already owned by 20261029T233239Z-lambda-resource-policy-documents-are-re-serialized-with.md and is NOT filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 342 fixtures, 3501 steps, 3453 passed, 48 mismatched, 0 errored, 0 blocked, score 98.6%, emulator_up=true, bootstrap_signal=false, 24 divergence clusters. lambda is reported bootstrapped (get_bootstrap_status pending list is empty).

Fixture lambda-lls-malformed-layer-name-vs-absent-name, step task#1, operation GetLayerVersion, verdict mismatch, affected_count 2 (task#1, task#3):
  divergence_key service=lambda|GetLayerVersion|status=400->400|keys=$.message
  expected_status 400, actual_status 400 — status matches; $.message is the only compared key that differs.
  detail: "$.message: value_mismatch (expected \"1 validation error detected: Value 'bad layer!' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+\", got \"1 validation error detected: Value 'bad layer!' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})\")"

The two strings differ only in the quoted regular expression: AWS publishes `...:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+` (group closed after the ARN alternative, `+` quantifiers), the emulator serves `...:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})` (the model's quantifiers, one group spanning both alternatives). 'bad layer!' is the label this fixture sends and is a variable part of the message, echoed from the request path; '1' is the error count and 'layerName' the member name.

Model consulted: GetLayerVersion input LayerName -> LayerNameOrArn, @length {min 1, max 2048}, @pattern ^(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$ — i.e. the model's own pattern is what the emulator echoes, and AWS's published sentence differs from it.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Issue GET /2018-10-31/layers/bad%20layer%21/versions/1 against the emulator (fixture lambda-lls-malformed-layer-name-vs-absent-name, step task#1; step task#3 repeats the same probe).
3. Observe HTTP 400 — correct — whose $.message quotes the regular expression with `{1,140}` quantifiers and a single outer group, instead of AWS's "Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+".
4. Re-replay lambda-lls-malformed-layer-name-vs-absent-name#task#1 and #task#3; both must pass.
