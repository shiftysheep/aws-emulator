Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-lls-malformed-layer-name-vs-absent-name
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-lls-malformed-layer-name-vs-absent-name
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetLayerVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 49ff730c72ffea7905532e411e5c1b1c4093decd

# GetLayerVersion layerName refusal quotes a different regular-expression pattern than AWS

> _Note: this issue was identified against the code base at commit `49ff730c72ffea7905532e411e5c1b1c4093decd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLayerVersion

## Description
Cause 1 of 1: the InvalidParameterValueException message for a malformed layerName renders the wrong pattern text.
  AWS: Smithy: GetLayerVersionRequest.LayerName targets LayerNameOrArn with @length 1..2048 and @pattern ^(arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$; error InvalidParameterValueException (400). The recorded AWS refusal is 400 with message "1 validation error detected: Value '<layerName>' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+" — i.e. AWS quotes its own unbounded-repetition, differently-parenthesised pattern, not the model's {1,140} form. Fixed text of this error class: "1 validation error detected: Value '", "' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the pattern string itself; the only variable part is the rejected layerName taken from the request URI label.
  Emulator: the same 400 and the same template, but it renders the Smithy model's pattern instead: "... Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})".
  Why: clients and test suites that assert on, log or display Lambda's validation text see a pattern AWS never emits, and anything that feeds the quoted pattern back to a user documents a bound (140 characters) differently from the service.
  Fix: the GetLayerVersion layerName validation's message formatter — the pattern literal it embeds must be AWS's message text, not the model's @pattern value.
  Traces: lambda-lls-malformed-layer-name-vs-absent-name#task#1 (same cluster: task#3 of that fixture).

## Evidence
lambda-lls-malformed-layer-name-vs-absent-name#task#1 (GetLayerVersion, 400 vs 400): $.message expected "1 validation error detected: Value 'bad layer!' at 'layerName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]+)|[a-zA-Z0-9-_]+", got "... Member must satisfy regular expression pattern: (arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})". Cluster also covers task#3 of the same fixture. Model citation: smithy_query operation=GetLayerVersion on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json.

## Steps to Reproduce
1. Replay fixture lambda-lls-malformed-layer-name-vs-absent-name.
2. Step task#1: GET /2018-10-31/layers/bad%20layer%21/versions/1 (a layerName that fails the pattern).
3. Compare the 400 body's message with the recorded one — the quoted regular expression differs ({1,140} bounds and parenthesisation instead of AWS's '+' form).
