Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify|run#5|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps|run#15|AssertionError|assert body["fromString"] == {"name": "RangeError", "message": _STRING_REFUSAL}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 46b57964f8e6e86703eea7f5efc82212ec6615c5

# lambda managed Node.js runtimes: 2 net-new causes — require('http').METHODS is undefined on nodejs22.x/24.x, and nodejs26.x Temporal.PlainDate.from reports an impossible calendar day as a parse failure

> _Note: this issue was identified against the code base at commit `46b57964f8e6e86703eea7f5efc82212ec6615c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two independent defects in the Node.js execution environments the emulator serves for Lambda. Both are observed through Invoke of a handler the emulator actually ran, so they are the emulator's runtime, not the runner's.

Cause 1 of 2: the core `http` module exposes no METHODS array on nodejs22.x (and the same source is graded on nodejs24.x).
AWS: recorded behavior only — Node.js's built-in `http` module exports `http.METHODS`, the array of HTTP methods the parser recognises; on the managed nodejs22.x and nodejs24.x runtimes `require('http').METHODS.includes('GET')` and `.includes('PATCH')` both evaluate to true and the handler returns normally with no FunctionError.
Emulator: the handler faults. Invoke returns FunctionError 'Unhandled' with payload {"errorType":"TypeError","errorMessage":"Cannot read properties of undefined (reading 'includes')","trace":["TypeError: Cannot read properties of undefined (reading 'includes')","    at exports.handler (/var/task/index.js:27:35)","    at callHandler (file:///var/runtime/index.mjs:3822:46)"]} — i.e. `require('http').METHODS` is `undefined` in the emulator's nodejs22.x environment, so the property read throws. The surrounding core-module work in the same handler (crypto.generateKeyPairSync/sign/verify for RSA and ed25519, Buffer.writeInt32BE/readInt32BE, process.version, process.cpuUsage) reaches line 27, so only the `http` module's surface is short.
Why: any handler or library that reads `http.METHODS` — method allow-lists, routers and HTTP frameworks that build their verb tables from it — crashes with an unhandled TypeError on the emulator where it runs to completion on AWS. The caller sees a FunctionError instead of its result.
Fix: the Lambda nodejs22.x/nodejs24.x managed-runtime execution environment — the Node build or core-module surface it serves under /var/runtime must expose the complete `http` module, `METHODS` included.
Traces: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify (mismatch).

Cause 2 of 2: on nodejs26.x, Temporal.PlainDate.from of an impossible calendar day throws the wrong RangeError message.
AWS: recorded behavior only — on the managed nodejs26.x runtime, `Temporal.PlainDate.from("2026-02-30")` throws a RangeError whose message is "Temporal error: Parsed day value not in a valid range." (fixed text; the offending input does not appear in it), distinct from the from-fields refusal "Temporal error: day value is not in a valid range." used with overflow:"reject".
Emulator: it throws RangeError with message "cannot parse: 2026-02-30" — an emulator-authored string that reports an out-of-range calendar day as a parse failure and interpolates the input string into the message.
Why: a handler that tells an unparseable date string apart from a syntactically valid but non-existent calendar day by the RangeError message mis-classifies 30 February as malformed input, and anything asserting on the runtime's Temporal wording sees text Node never produces.
Fix: the nodejs26.x runtime's Temporal implementation in the Lambda execution environment — the string parse path must validate the day field against the month after parsing and raise the day-range RangeError, not a parse-failure RangeError.
Traces: lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps (mismatch).

## Evidence
Cause 1 — expected (AWS): Invoke of the nodejs22.x function returns 200 with no FunctionError and a payload carrying methods_has_get: true and methods_has_patch: true.
Cause 1 — actual (emulator): `AssertionError: nodejs22.x: FunctionError 'Unhandled': b'{"errorType":"TypeError","errorMessage":"Cannot read properties of undefined (reading \'includes\')","trace":["TypeError: Cannot read properties of undefined (reading \'includes\')","    at exports.handler (/var/task/index.js:27:35)","    at callHandler (file:///var/runtime/index.mjs:3822:46)"]}'` (check_lambda_nodejs22_and_24_commonjs_core_modules_sign_and_verify.py line 228). index.js:27 is `methods_has_get: http.METHODS.includes('GET')`.

Cause 2 — expected (AWS): body["fromString"] == {"name": "RangeError", "message": "Temporal error: Parsed day value not in a valid range."}.
Cause 2 — actual (emulator): `AssertionError: parsing the string for 30 February gave {'name': 'RangeError', 'message': 'cannot parse: 2026-02-30'}` (check_lambda_nodejs26_temporal_plain_date_impossible_day_rejected_constrain_clamps.py line 196).

## Steps to Reproduce
Cause 1:
1. Create a Lambda function on runtime nodejs22.x with a CommonJS index.js that does `const http = require('http');` and returns `{ methods_has_get: http.METHODS.includes('GET'), methods_has_patch: http.METHODS.includes('PATCH') }` alongside crypto sign/verify and Buffer work.
2. Invoke it (RequestResponse) with a payload carrying a `message` field.
3. AWS returns 200 with no FunctionError and both flags true; the emulator returns FunctionError 'Unhandled' with TypeError "Cannot read properties of undefined (reading 'includes')" because require('http').METHODS is undefined.
4. Repeat on runtime nodejs24.x with the same package.

Cause 2:
1. Create a Lambda function on runtime nodejs26.x with an ESM handler that returns `attempt(() => Temporal.PlainDate.from("2026-02-30"))`, where attempt captures `{name: err.constructor.name, message: err.message}`.
2. Invoke it and read the `fromString` entry.
3. AWS reports {name: "RangeError", message: "Temporal error: Parsed day value not in a valid range."}; the emulator reports {name: "RangeError", message: "cannot parse: 2026-02-30"}.
