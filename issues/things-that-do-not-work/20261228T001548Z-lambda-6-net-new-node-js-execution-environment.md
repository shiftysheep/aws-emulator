Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify lambda.nodejs-currency-format-without-currency-code-rejected lambda.nodejs22-and-24-format-japanese-locale-with-full-icu lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients lambda.nodejs22-structured-stack-trace-and-util-inherits-readable
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host|run#5|AssertionError|assert got.get("connected") is True, f"the socket to the function URL did not connect: {got!r}"
Issue-Key: lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound|run#5|AssertionError|assert control.get("connected") is True, f"the control socket did not connect: {control!r}"
Issue-Key: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify|run#5|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-currency-format-without-currency-code-rejected|run#9|AssertionError|assert json.loads(ok_body) == {"text": "\uffe51,234"}, f"control returned {ok_body!r}"
Issue-Key: lambda.nodejs22-and-24-format-japanese-locale-with-full-icu|run#7|AssertionError|assert got == expected, f"{runtime}: handler returned {got!r}, expected {expected!r}"
Issue-Key: lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month|run#14|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps|run#13|AssertionError|assert body["lastDayPlusOne"] == {"value": "2026-03-01"}, (
Issue-Key: lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients|run#7|AssertionError|assert body[pkg] == want, f"{runtime}: {pkg} export kinds {body[pkg]!r}, expected {want!r}"
Issue-Key: lambda.nodejs22-structured-stack-trace-and-util-inherits-readable|run#16|AssertionError|assert "FunctionError" not in resp, f"FunctionError {resp.get('FunctionError')!r}: {raw[:400]!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57318fe78fea6e983b8f294b2d13bcb3c458b32a

# lambda: 6 net-new Node.js execution-environment causes — no outbound TCP (ENOSYS), node:crypto key generation missing, no full ICU, no Temporal on nodejs26, mis-cased bundled SDK client exports, and a host-time guard that aborts an invoke with a non-AWS envelope

> _Note: this issue was identified against the code base at commit `57318fe78fea6e983b8f294b2d13bcb3c458b32a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Six independent defects in the Node.js managed-runtime execution environment the emulator serves for Invoke. Each cause below is a separate root cause and must be closed separately; all six are reported here because they all belong to the lambda service's Node.js runtime. Nothing in the Smithy model describes runtime-internal behaviour, so each cause cites the documented AWS runtime contract plus the recorded replay output.

Cause 1 of 6: a function cannot open an outbound TCP connection — every connect() fails with ENOSYS.
AWS: a Lambda function without VPC configuration has outbound network access; net.Socket#connect to a reachable host emits 'connect' (the handler observes connected=true), and a connect to a name that does not resolve fails with the Node error code ENOTFOUND (https://docs.aws.amazon.com/lambda/latest/dg/foundation-networking.html). Recorded behaviour only for the exact payloads; the distinguishing value is the error CODE on the socket.
Emulator: every connect fails with code 'ENOSYS' — reported both for the socket aimed at a published, reachable host ({'connected': False, 'code': 'ENOSYS'}) and for the control socket of the unresolvable-host check ({'connected': False, 'code': 'ENOSYS'}), so the ENOTFOUND leg can never be reached either.
Why: a client whose handler talks to any TCP endpoint (a database, a cache, an HTTP service, another emulated AWS endpoint) sees an error code that does not exist in AWS, and no code path that distinguishes 'host unknown' from 'cannot connect' can be exercised at all.
Fix: the Lambda invoke sandbox / runtime host that backs the Node.js execution environment — the syscall surface it exposes to the handler process must support outbound stream sockets, and resolution failures must surface as ENOTFOUND.
Traces: lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host, lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound.

Cause 2 of 6: node:crypto is incomplete — crypto.generateKeyPairSync is not a function.
AWS: the managed nodejs22.x/nodejs24.x runtimes are stock Node builds whose node:crypto module exposes generateKeyPairSync, so a handler can generate a key pair and sign/verify with the core modules alone.
Emulator: the invoke answers FunctionError 'Unhandled' with {"errorType":"TypeError","errorMessage":"crypto.generateKeyPairSync is not a function"} raised at the first line of the handler.
Why: any handler doing signing, JWT verification or key generation with the core crypto module fails outright instead of running.
Fix: the Node.js runtime's core-module surface (node:crypto) in the Lambda runtime component.
Traces: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify.

Cause 3 of 6: the Node.js runtime is not built with full ICU, so every Intl result collapses to English/no-symbol output.
AWS: the managed Node.js runtimes ship full ICU, so Intl.NumberFormat with style 'currency' and currency 'JPY' renders the yen sign before the grouped digits, Intl.supportedValuesOf/supportedLocalesOf report the requested non-English locales, a formatter asked for ja-JP resolves to ja-JP, and a date formatted for Asia/Tokyo in the ja-JP locale is rendered year/month/day.
Emulator: the currency formatter returns {"text":"1,234"} — the currency symbol is dropped entirely; the locale handler returns {'supported': [], 'resolved': 'en-US', 'tokyoDate': '1/2/2026', 'yen': '1,234'} where AWS returns {'supported': ['ja-JP', 'de-DE'], 'resolved': 'ja-JP', 'tokyoDate': '2026/1/2', 'yen': '\uffe51,234'}. The fixed part of the requirement is 'the requested locale is supported and resolves to itself, and currency/date rendering follows that locale'; the particular locales, amounts and dates come from the request.
Why: every handler that formats money, dates or numbers for a non-English locale silently produces different output in the emulator than in AWS — a wrong amount or an unlocalised date reaches the customer rather than an error.
Fix: the Node.js runtime build/packaging in the Lambda runtime component (it must carry full ICU data, not small-icu).
Traces: lambda.nodejs-currency-format-without-currency-code-rejected, lambda.nodejs22-and-24-format-japanese-locale-with-full-icu.

Cause 4 of 6: the nodejs26 runtime has no Temporal global.
AWS: the nodejs26 managed runtime is Node 26, where Temporal is a standard global: Temporal.PlainDate arithmetic adds days across a month boundary, and Temporal.PlainDate.from with an impossible day rejects under overflow:'reject' while overflow:'constrain' clamps it.
Emulator: both invokes fail with {'errorType': 'ReferenceError', 'errorMessage': 'Temporal is not defined'} raised at the first use in the handler, so neither the arithmetic nor the reject/constrain contract can be observed.
Why: a handler written for the nodejs26 runtime that uses the Temporal API cannot run at all.
Fix: the JavaScript engine/runtime the lambda component serves for the nodejs26 identifier.
Traces: lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month, lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps.

Cause 5 of 6: the bundled AWS SDK v3 clients are exported under naively capitalised names, so the real client class names are undefined.
AWS: the SDK bundled with the Node.js runtime exports each service client under its published name — '@aws-sdk/client-codebuild' exports CodeBuildClient (a function), and no 'CodebuildClient'; the same holds for CodePipelineClient and CloudFormationClient.
Emulator: the handler reports codebuild export kinds {'CodeBuildClient': 'undefined', 'CodebuildClient': 'function'} — the camel-cased published name is missing and a single-capital variant is exported instead.
Why: `new CodeBuildClient({})` — the form every AWS example and every real handler uses — throws 'is not a constructor' inside the emulator while working in AWS. This is the same family as open issue 20261216T210933Z-cloudformation-codepipeline-lambda-the-node-js-lambda-runtime.md (no CodePipelineClient export), which does not cover this check; the export-name derivation for every client in the bundled SDK is the one place to fix.
Fix: the bundled-SDK export table of the Node.js runtime in the lambda component.
Traces: lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients.

Cause 6 of 6: an invoke is aborted by a host-time guard and reported with an invented error envelope.
AWS: an invoke that completes inside the function's configured timeout returns the handler's result with no FunctionError; when a function does exceed its timeout AWS answers the documented 'Task timed out after N.NN seconds' error, and Runtime.ExitError is reserved for the runtime process exiting.
Emulator: a plain nodejs22.x invoke (Error.prepareStackTrace structured stack frames plus util.inherits over a Readable) is answered FunctionError 'Unhandled' with {"errorType":"Runtime.ExitError","errorMessage":"the invocation took more host time than one run may take"} — an errorMessage that exists in no AWS runtime, and which is emitted while the function's own timeout has not elapsed.
Why: a client sees a failed invocation, with an error type and message it cannot match against any documented Lambda error, for a handler AWS runs successfully.
Fix: the invoke path's host-time accounting in the lambda runtime component (no AWS-invisible budget may terminate an invocation, and an abort must be reported with Lambda's own envelope).
Traces: lambda.nodejs22-structured-stack-trace-and-util-inherits-readable.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1), all under service heading `### lambda`:

1) lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host [mismatch]: AssertionError: the socket to the function URL did not connect: {'connected': False, 'code': 'ENOSYS'} — expected connected=True.
   lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound [mismatch]: AssertionError: the control socket did not connect: {'connected': False, 'code': 'ENOSYS'} — expected connected=True, with the unresolvable host failing ENOTFOUND.
2) lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify [mismatch]: AssertionError: nodejs22.x: FunctionError 'Unhandled': b'{"errorType":"TypeError","errorMessage":"crypto.generateKeyPairSync is not a function","trace":["TypeError: crypto.generateKeyPairSync is not a function","    at exports.handler (/var/task/index.js:8:22)"]}' — expected no FunctionError.
3) lambda.nodejs-currency-format-without-currency-code-rejected [mismatch]: AssertionError: control returned '{"text":"1,234"}' — expected {"text": "\uffe51,234"}.
   lambda.nodejs22-and-24-format-japanese-locale-with-full-icu [mismatch]: AssertionError: nodejs22.x: handler returned {'supported': [], 'resolved': 'en-US', 'tokyoDate': '1/2/2026', 'yen': '1,234'}, expected {'supported': ['ja-JP', 'de-DE'], 'resolved': 'ja-JP', 'tokyoDate': '2026/1/2', 'yen': '\uffe51,234'}.
4) lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month [mismatch]: AssertionError: the invocation failed with 'Unhandled': {'errorType': 'ReferenceError', 'errorMessage': 'Temporal is not defined'}.
   lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps [mismatch]: AssertionError: the last day of February plus one day gave {'name': 'ReferenceError', 'message': 'Temporal is not defined'} — expected {'value': '2026-03-01'}.
5) lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients [mismatch]: AssertionError: nodejs22.x: codebuild export kinds {'CodeBuildClient': 'undefined', 'CodebuildClient': 'function'}, expected {'CodeBuildClient': 'function', 'CodebuildClient': 'undefined'}.
6) lambda.nodejs22-structured-stack-trace-and-util-inherits-readable [mismatch]: AssertionError: FunctionError 'Unhandled': b'{"errorType":"Runtime.ExitError","errorMessage":"the invocation took more host time than one run may take"}' — expected the handler's result and no FunctionError.

## Steps to Reproduce
For each cause, create an execution role trusting lambda.amazonaws.com, then CreateFunction with the named runtime and a small inline zip, then Invoke:
1) nodejs22.x handler that does `net.connect(port, host)` to a reachable published address and reports whether 'connect' fired, then the same to a host that does not resolve; expect connected=true for the first and error code ENOTFOUND for the second — observe code 'ENOSYS' for both.
2) nodejs22.x/nodejs24.x handler that calls `require('crypto').generateKeyPairSync('ed25519')` and signs/verifies a buffer; expect a result, observe TypeError 'crypto.generateKeyPairSync is not a function'.
3) nodejs22.x/nodejs24.x handler returning `new Intl.NumberFormat('ja-JP',{style:'currency',currency:'JPY'}).format(1234)`, `Intl.NumberFormat.supportedLocalesOf(['ja-JP','de-DE'])`, the resolved locale, and a date formatted for Asia/Tokyo under ja-JP.
4) nodejs26 handler using `Temporal.PlainDate.from('2026-01-31').add({days:1})` and `Temporal.PlainDate.from({year:2026,month:2,day:30},{overflow:'constrain'})`.
5) nodejs22.x ESM handler doing `import * as build from '@aws-sdk/client-codebuild'` and reporting `typeof build.CodeBuildClient` / `typeof build.CodebuildClient` with no node_modules of its own.
6) nodejs22.x handler installing Error.prepareStackTrace, throwing and inspecting the structured frames, plus util.inherits over a stream.Readable; invoke with the function's default timeout.
