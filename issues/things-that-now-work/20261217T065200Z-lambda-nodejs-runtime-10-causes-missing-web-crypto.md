Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.nodejs-abort-signal-timeout-aborts-with-timeout-error-reason lambda.nodejs22-and-24-expose-process-usage-and-web-streams lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps lambda.nodejs22-arm64-uname-machine-is-aarch64-and-node-major-is-22 lambda.nodejs22-x86-64-uname-machine-is-x86-64-and-node-major-is-22 lambda.nodejs-esm-await-import-of-builtins-and-fetch-classes-on-22-and-24 lambda.nodejs-esm-fs-streams-round-trip-one-mebibyte-through-tmp lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected lambda.nodejs-esm-static-named-import-from-bundled-commonjs-dependency-loads lambda.nodejs-package-json-dependency-tree-imports lambda.nodejs-package-json-esm-dependency-with-exports lambda.nodejs-package-json-lodash-and-dayjs lambda.nodejs-native-addon-from-npm-loads lambda.nodejs22-and-24-format-japanese-locale-with-full-icu lambda.nodejs-currency-format-without-currency-code-rejected lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics lambda.nodejs-awslambda-global-stays-extensible-under-strict-mode lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound lambda.nodejs24-callback-handler-rejected-until-rewritten-async lambda.nodejs24-context-succeed-and-done-removed-rejected lambda.nodejs24-esm-syntax-in-js-file-served-only-with-detect-module-flag lambda.nodejs24-require-of-es-module-refused-without-require-module-flag lambda.unhandled-error-payload-orders-members-per-runtime lambda.nodejs-text-encoder-encode-into-counts-utf16-read-and-utf8-written lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients lambda.nodejs22-structured-stack-trace-and-util-inherits-readable
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.nodejs-abort-signal-timeout-aborts-with-timeout-error-reason|_invoke#3|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs22-and-24-expose-process-usage-and-web-streams|run#6|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify|run#5|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month|run#14|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps|run#13|AssertionError|assert body["lastDayPlusOne"] == {"value": "2026-03-01"}, (
Issue-Key: lambda.nodejs22-arm64-uname-machine-is-aarch64-and-node-major-is-22|run#14|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Key: lambda.nodejs22-x86-64-uname-machine-is-x86-64-and-node-major-is-22|run#14|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-esm-await-import-of-builtins-and-fetch-classes-on-22-and-24|run#7|AssertionError|assert {"node", "v8", "uv", "openssl"} <= set(keys), (
Issue-Key: lambda.nodejs-esm-fs-streams-round-trip-one-mebibyte-through-tmp|_invoke#4|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected|_invoke#3|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-esm-static-named-import-from-bundled-commonjs-dependency-loads|_invoke#3|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-package-json-dependency-tree-imports|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-package-json-esm-dependency-with-exports|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-package-json-lodash-and-dayjs|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-native-addon-from-npm-loads|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs22-and-24-format-japanese-locale-with-full-icu|run#7|AssertionError|assert got == expected, f"{runtime}: handler returned {got!r}, expected {expected!r}"
Issue-Key: lambda.nodejs-currency-format-without-currency-code-rejected|run#9|AssertionError|assert json.loads(ok_body) == {"text": "\uffe51,234"}, f"control returned {ok_body!r}"
Issue-Key: lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics|run#4|AssertionError|assert (resp["StatusCode"], resp.get("FunctionError")) == (200, None), (
Issue-Key: lambda.nodejs-awslambda-global-stays-extensible-under-strict-mode|run#4|AssertionError|assert shape == want, f"{runtime}: awslambda global looked like {shape!r}, expected {want!r}"
Issue-Key: lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host|run#5|AssertionError|assert got.get("connected") is True, f"the socket to the function URL did not connect: {got!r}"
Issue-Key: lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound|run#5|AssertionError|assert control.get("connected") is True, f"the control socket did not connect: {control!r}"
Issue-Key: lambda.nodejs24-callback-handler-rejected-until-rewritten-async|run#10|AssertionError|assert (status, error) == (200, "Unhandled"), (
Issue-Key: lambda.nodejs24-context-succeed-and-done-removed-rejected|run#8|AssertionError|assert got == (200, None, {"square": 81, "via": "return"}), (
Issue-Key: lambda.nodejs24-esm-syntax-in-js-file-served-only-with-detect-module-flag|run#7|AssertionError|assert got == served, f"with detection on the handler answered {got!r}, expected {served!r}"
Issue-Key: lambda.nodejs24-require-of-es-module-refused-without-require-module-flag|run#6|AssertionError|assert got == served, f"with the flag set the handler answered {got!r}, expected {served!r}"
Issue-Key: lambda.unhandled-error-payload-orders-members-per-runtime|run#14|AssertionError|assert node_raw.startswith(prefix), f"Node.js error payload begins {node_raw[:120]!r}"
Issue-Key: lambda.nodejs-text-encoder-encode-into-counts-utf16-read-and-utf8-written|_invoke#6|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients|run#7|AssertionError|assert "FunctionError" not in resp, f"{runtime}: the import failed: {raw[:400]!r}"
Issue-Key: lambda.nodejs22-structured-stack-trace-and-util-inherits-readable|run#16|AssertionError|assert "FunctionError" not in resp, f"FunctionError {resp.get('FunctionError')!r}: {raw[:400]!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda nodejs runtime: 10 causes — missing web/crypto globals, no os.machine, no ESM named-export resolution, node_modules packages never load, no full ICU

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Ten net-new causes in the managed Node.js execution environment. The emulator's Node runtime is not a real Node.js: it answers 200 with FunctionError 'Unhandled' for code that runs on AWS. All of these are the emulator's own reply, not a runner problem.

Cause 1 of 10: standard globals and crypto APIs are missing.
AWS: recorded behavior only — on nodejs22.x/24.x `AbortSignal.timeout`, `TransformStream`, `crypto.generateKeyPairSync` and (on nodejs26.x) the `Temporal` global are present.
Emulator: TypeError 'AbortSignal.timeout is not a function', ReferenceError 'TransformStream is not defined', TypeError 'crypto.generateKeyPairSync is not a function', ReferenceError 'Temporal is not defined'.
Fix: the Node execution environment's JS global/stdlib surface.
Traces: lambda.nodejs-abort-signal-timeout-aborts-with-timeout-error-reason; lambda.nodejs22-and-24-expose-process-usage-and-web-streams; lambda.nodejs22-and-24-commonjs-core-modules-sign-and-verify; lambda.nodejs26-handler-sees-temporal-global-and-adds-days-across-a-month; lambda.nodejs26-temporal-plain-date-impossible-day-rejected-constrain-clamps

Cause 2 of 10: node:os and process surfaces are incomplete.
AWS: `os.machine()` returns 'aarch64' on arm64 and 'x86_64' on x86_64, and `process.versions` carries at least node, v8, uv and openssl.
Emulator: TypeError 'os.machine is not a function'; process.versions keys are only ['node'].
Fix: the Node runtime's node:os and process bindings.
Traces: lambda.nodejs22-arm64-uname-machine-is-aarch64-and-node-major-is-22; lambda.nodejs22-x86-64-uname-machine-is-x86-64-and-node-major-is-22; lambda.nodejs-esm-await-import-of-builtins-and-fetch-classes-on-22-and-24

Cause 3 of 10: ESM named exports are not resolved from builtins or from bundled CommonJS dependencies.
AWS: `import { createWriteStream } from 'node:fs'` resolves; a static named import from a bundled CommonJS dependency whose exports are detectable resolves; only an undetectable CJS export is refused with SyntaxError.
Emulator: Runtime.UserCodeSyntaxError "SyntaxError: Could not find export 'createWriteStream' in module 'node:fs'" and "Could not find export 'greet' in module 'file:///var/task/node_modules/cjs-dep/index.js'" — including for the case AWS resolves, and with the wrong errorType for the case AWS refuses.
Fix: the Node runtime's ESM loader (builtin named exports and cjs-module-lexer export detection).
Traces: lambda.nodejs-esm-fs-streams-round-trip-one-mebibyte-through-tmp; lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected; lambda.nodejs-esm-static-named-import-from-bundled-commonjs-dependency-loads

Cause 4 of 10: packages shipped in node_modules never load — the invocation hangs.
AWS: a function packaging a dependency tree (lodash, dayjs, an ESM package with an exports map, a native addon from npm) imports and runs it.
Emulator: each of these checks ran to its 60 s budget with no answer.
Fix: module resolution/loading for /var/task/node_modules in the Node execution environment.
Traces: lambda.nodejs-package-json-dependency-tree-imports; lambda.nodejs-package-json-esm-dependency-with-exports; lambda.nodejs-package-json-lodash-and-dayjs; lambda.nodejs-native-addon-from-npm-loads

Cause 5 of 10: Intl has no full ICU data.
AWS: the managed Node runtimes ship full ICU — supportedValuesOf/ja-JP resolve, a Tokyo date formats as '2026/1/2' and yen as '￥1,234'; and Intl.NumberFormat with style 'currency' and no currency code throws a TypeError the handler must report.
Emulator: handler returned {'supported': [], 'resolved': 'en-US', 'tokyoDate': '1/2/2026', 'yen': '1,234'} and the no-currency-code control returned '{"text":"1,234"}' instead of the refusal.
Fix: ICU data in the Node execution environment.
Traces: lambda.nodejs22-and-24-format-japanese-locale-with-full-icu; lambda.nodejs-currency-format-without-currency-code-rejected

Cause 6 of 10: the legacy url module does not match Node semantics.
AWS: url.resolve/url.parse follow Node's legacy semantics for the recorded inputs.
Emulator: TypeError 'Invalid URL' thrown from node:internal/url for an input Node accepts.
Fix: the node:url implementation.
Traces: lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics

Cause 7 of 10: the awslambda global is frozen and responseStream is not a function.
AWS: the awslambda global is extensible and not frozen under strict mode, and awslambda.responseStream is a function.
Emulator: {'kind': 'object', 'extensible': False, 'frozen': True, 'streamify': 'function', 'responseStream': 'object'}.
Fix: how the runtime installs the awslambda global.
Traces: lambda.nodejs-awslambda-global-stays-extensible-under-strict-mode

Cause 8 of 10: outbound sockets fail with ENOSYS.
AWS: a function may open an outbound TCP connection to a published host, and an unresolvable host fails with ENOTFOUND.
Emulator: {'connected': False, 'code': 'ENOSYS'} for both — the syscall is not implemented, so even the negative case reports the wrong code.
Fix: the sandbox's socket/DNS support for the Node runtime.
Traces: lambda.nodejs-function-opens-an-outbound-tcp-connection-to-a-published-host; lambda.nodejs-function-socket-to-an-unresolvable-host-rejected-with-enotfound

Cause 9 of 10: nodejs24 handler forms and module flags behave wrongly.
AWS: on nodejs24.x a callback-style handler is refused until rewritten async, context.succeed/done are removed (so using them is Unhandled), ESM syntax in a .js file is served only with --experimental-detect-module, and require() of an ES module is refused without --experimental-require-module.
Emulator: the callback handler answered 200 with no function error and payload {'product': 42}; the result-returning probe answered (200, None, None); and with each flag set the handler still failed with Runtime.UserCodeSyntaxError "SyntaxError: Unexpected token 'export'".
Fix: handler-shape enforcement and NODE_OPTIONS/module-flag handling in the Node runtime.
Traces: lambda.nodejs24-callback-handler-rejected-until-rewritten-async; lambda.nodejs24-context-succeed-and-done-removed-rejected; lambda.nodejs24-esm-syntax-in-js-file-served-only-with-detect-module-flag; lambda.nodejs24-require-of-es-module-refused-without-require-module-flag

Cause 10 of 10: error-document member order, TextEncoder.encodeInto, the bundled SDK's client exports and structured stack traces.
AWS: the Node error document orders its members errorType, errorMessage, trace; TextEncoder.prototype.encodeInto reports UTF-16 units read and UTF-8 bytes written; the runtime's bundled SDK exports the CodePipeline/CodeBuild/CloudFormation clients; and a structured-stack-trace/util.inherits probe completes inside its timeout.
Emulator: the error payload begins {"errorMessage":...,"errorType":...,"trace":...}; encodeInto raised TypeError 'not a function'; importing the SDK clients raised TypeError "Cannot read properties of undefined (reading 'prototype')"; and the stack-trace probe was killed with Sandbox.Timedout after 20 s.
Fix: the Node runtime's error serializer, its encoding API, its bundled SDK and its V8 stack-trace support.
Traces: lambda.unhandled-error-payload-orders-members-per-runtime; lambda.nodejs-text-encoder-encode-into-counts-utf16-read-and-utf8-written; lambda.nodejs-runtime-sdk-exports-pipeline-build-and-stack-clients; lambda.nodejs22-structured-stack-trace-and-util-inherits-readable

Why: ordinary Node.js Lambda code — dependencies from npm, ESM imports, crypto, Intl, outbound sockets — fails against the emulator with errors AWS never returns, so the emulator cannot be used to test Node functions.

## Evidence
Cause 1 — AssertionError: nodejs22.x: the handler failed ('Unhandled'): '{"errorMessage":"AbortSignal.timeout is not a function","errorType":"TypeError",...}'; ReferenceError 'TransformStream is not defined'; TypeError 'crypto.generateKeyPairSync is not a function'; ReferenceError 'Temporal is not defined'.
Cause 2 — TypeError 'os.machine is not a function'; AssertionError: nodejs22.x: process.versions keys ['node'] lack one of node, v8, uv, openssl.
Cause 3 — Runtime.UserCodeSyntaxError "SyntaxError: Could not find export 'createWriteStream' in module 'node:fs'"; "Could not find export 'greet' in module 'file:///var/task/node_modules/cjs-dep/index.js'".
Cause 4 — four checks end with `Error: Check timed out after 60.0s`.
Cause 5 — AssertionError: nodejs22.x: handler returned {'supported': [], 'resolved': 'en-US', 'tokyoDate': '1/2/2026', 'yen': '1,234'}, expected {'supported': ['ja-JP','de-DE'], 'resolved': 'ja-JP', 'tokyoDate': '2026/1/2', 'yen': '￥1,234'}.
Cause 6 — TypeError 'Invalid URL' at node:internal/url:98:29.
Cause 7 — AssertionError: awslambda global looked like {'extensible': False, 'frozen': True, 'responseStream': 'object'}, expected {'extensible': True, 'frozen': False, 'responseStream': 'function'}.
Cause 8 — AssertionError: the socket ... did not connect: {'connected': False, 'code': 'ENOSYS'}.
Cause 9 — AssertionError: the callback handler on nodejs24.x answered status 200 with function error None, expected 200 and 'Unhandled'; AssertionError: with detection on the handler answered (200, 'Unhandled', Runtime.UserCodeSyntaxError "Unexpected token 'export'"), expected (200, None, {'kind':'esm','words':4}).
Cause 10 — AssertionError: Node.js error payload begins b'{"errorMessage":"test failure","errorType":"Error","trace":[...]'; TypeError 'not a function' (encodeInto); TypeError "Cannot read properties of undefined (reading 'prototype')"; Sandbox.Timedout after 20.00 seconds.

## Steps to Reproduce
For each cause, deploy the named nodejs runtime with the probe handler and Invoke it:
1. Call AbortSignal.timeout / new TransformStream / crypto.generateKeyPairSync / Temporal.PlainDate.
2. Call os.machine() and read process.versions.
3. `import { createWriteStream } from 'node:fs'`; static named import from a bundled CJS dependency.
4. Package lodash+dayjs, an ESM package with an exports map, and a native addon, and import them.
5. Intl.supportedValuesOf / ja-JP date and currency formatting; Intl.NumberFormat({style:'currency'}) with no currency.
6. url.resolve / url.parse on the recorded inputs.
7. Inspect the awslambda global under 'use strict'.
8. net.connect to a published host, and to an unresolvable name.
9. nodejs24.x: callback handler, context.succeed, ESM syntax in .js with --experimental-detect-module, require() of an ESM with --experimental-require-module.
10. Throw an error and read the error document member order; TextEncoder.encodeInto; import the bundled SDK's CodePipeline/CodeBuild/CloudFormation clients.
