Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.connection-function-custom-log-data-truncates-past-800-bytes cloudfront.connection-function-decides-from-test-client-ip cloudfront.connection-function-memory-cap-refuses-oversized-buffer cloudfront.function-buffer-encodings-match-utf8-bytes cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1 cloudfront.function-crypto-unsupported-algorithm-rejected cloudfront.function-memory-cap-refuses-oversized-buffer cloudfront.test-function-async-handler-awaits-on-runtime-2-and-fails-to-parse-on-runtime-1
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.connection-function-custom-log-data-truncates-past-800-bytes|run#12|AssertionError|assert error == "", f"logging {len(logged.encode())} bytes raised {error!r}"
Issue-Key: cloudfront.connection-function-decides-from-test-client-ip|run#11|AssertionError|assert error == "", f"judging {ip} raised {error!r}"
Issue-Key: cloudfront.connection-function-memory-cap-refuses-oversized-buffer|run#10|AssertionError|assert small.get("ConnectionFunctionErrorMessage") == "", (
Issue-Key: cloudfront.function-buffer-encodings-match-utf8-bytes|run#15|AssertionError|assert problem == "", f"the function raised: {problem!r}"
Issue-Key: cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1|run#4|AssertionError|assert modern["FunctionErrorMessage"] == "", f"runtime 2.0 reported {modern['FunctionErrorMessage']!r}"
Issue-Key: cloudfront.function-crypto-unsupported-algorithm-rejected|run#14|AssertionError|assert recorded == {"value": expected_err}, (
Issue-Key: cloudfront.function-memory-cap-refuses-oversized-buffer|run#11|AssertionError|assert large.get("FunctionErrorMessage") == _MEMORY_ERROR, (
Issue-Key: cloudfront.test-function-async-handler-awaits-on-runtime-2-and-fails-to-parse-on-runtime-1|run#8|AssertionError|assert legacy["FunctionErrorMessage"] == (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudfront: 5 net-new CloudFront Functions / Connection Functions runtime causes — connection handlers never run, Buffer is undefined on cloudfront-js-2.0, the crypto unsupported-algorithm throw diverges, the 2 MB memory cap is not enforced, and cloudfront-js-1.0 accepts async syntax

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestFunction

## Description
Five independent causes in the edge-function runtimes. The control plane DOES create and test these functions (every check got a real TestResult back), so these are runtime-fidelity defects, not a missing operation. Note: the open issue 20261217T122856Z-cloudfront-7-net-new-data-plane-and-function.md already carries two OTHER runtime-text causes (cloudfront.fetch and cloudfront.kvs); none of the five below are in it.

Cause 1 of 5: a connection function's handler is never invoked — every TestConnectionFunction run fails with 'TypeError: not a function'.
AWS: Smithy: CreateConnectionFunction/TestConnectionFunction (runtime cloudfront-js-2.0) return ConnectionFunctionTestResult{ConnectionFunctionOutput, ConnectionFunctionErrorMessage}; a working function reports ConnectionFunctionErrorMessage "" and an output object carrying connectionStatus ("ALLOWED"/"BLOCKED") and customLogData. A connection function's entry point is `connectionHandler(connection)`, and the `connection` argument exposes clientIp plus the methods logCustomData(...), allow() and block(). Recorded behavior: a handler named connectionHandler that reads connection.clientIp, calls connection.logCustomData(...) and connection.allow() runs and reports no error.
Emulator: every such invocation reports ConnectionFunctionErrorMessage 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: TypeError: not a function' — i.e. the runtime neither dispatches `connectionHandler` nor supplies a connection object with those methods. Two further divergences are visible in the same string: the fixed text for a connection function is 'The Connection function associated with the CloudFront distribution is invalid or could not run.' (the emulator says 'The CloudFront function...'), and the variable part should name the real runtime fault.
Why: the entire connection-function feature is unusable — no allow/block decision, no custom log data, and every rule-evaluation test a customer writes fails for a reason that does not exist in their code.
Fix: the connection-function runtime invoked by TestConnectionFunction (and by the edge) — dispatch `connectionHandler(connection)` and bind connection.clientIp / logCustomData / allow / block; also correct the error-message prefix for connection functions.
Traces: cloudfront.connection-function-decides-from-test-client-ip, cloudfront.connection-function-custom-log-data-truncates-past-800-bytes, cloudfront.connection-function-memory-cap-refuses-oversized-buffer

Cause 2 of 5: the global `Buffer` is not defined on runtime cloudfront-js-2.0.
AWS: recorded behavior only (documented with the cloudfront-js-2.0 runtime features). On cloudfront-js-2.0 `Buffer` is a built-in global: Buffer.from(text,'utf8') yields the UTF-8 bytes, .toString('base64')/.toString('hex') re-encode them and .length is the byte count; the same code on cloudfront-js-1.0 is what throws (Buffer undefined).
Emulator: on cloudfront-js-2.0 the function fails with FunctionErrorMessage 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: ReferenceError: Buffer is not defined' — the runtime-2.0 global is missing, so the runtime-1/runtime-2 distinction the API models is inverted.
Why: any function doing base64/hex encoding (signature checks, token decoding, header encoding) cannot run at all, and a developer cannot verify the behavior difference between the two runtimes.
Fix: the cloudfront-js-2.0 function runtime's global environment — provide the Buffer built-in (from/toString/length over utf8, base64 and hex).
Traces: cloudfront.function-buffer-encodings-match-utf8-bytes, cloudfront.test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1

Cause 3 of 5: crypto.createHash with an unsupported algorithm throws the wrong error class and message.
AWS: recorded behavior only. require('crypto').createHash(<unsupported algorithm>) throws a TypeError whose message is `not supported algorithm: "<algorithm>"` — fixed text, with the algorithm name taken verbatim from the request (the value the caller passed, e.g. the query-string parameter).
Emulator: it throws Error with message 'Digest method not supported' — wrong error class (Error, not TypeError) and prose that names no algorithm.
Why: function code that catches and branches on e.name === 'TypeError' (or that reports the offending algorithm) takes the wrong branch and loses the diagnostic naming which algorithm was rejected.
Fix: the crypto module binding in the function runtime — raise AWS's TypeError with that message template when createHash is given an algorithm the runtime does not support.
Traces: cloudfront.function-crypto-unsupported-algorithm-rejected

Cause 4 of 5: the function memory cap is not enforced — a 3 MiB allocation succeeds.
AWS: recorded behavior only (CloudFront Functions have a 2 MB memory limit). A viewer-request function that holds a string larger than the cap is terminated: TestResult.FunctionErrorMessage is 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. MemoryError' (fixed text) and FunctionOutput is empty, while an allocation well under the cap (256 KiB) runs normally.
Emulator: the 3 MiB run reports FunctionErrorMessage '' and returns a full event object (x-held-bytes: 3145728), so the cap is unobserved.
Why: a function that is killed in production passes in the emulator, so memory-bound code ships and the MemoryError failure mode cannot be tested at all.
Fix: the function runtime's resource limits (same limiter for connection functions, whose own memory check is currently blocked by Cause 1) — enforce the 2 MB cap and report AWS's MemoryError text with empty output.
Traces: cloudfront.function-memory-cap-refuses-oversized-buffer

Cause 5 of 5: runtime cloudfront-js-1.0 accepts async/await instead of failing to parse.
AWS: recorded behavior only (documented at async-await-syntax: async/await is a cloudfront-js-2.0 feature). The same async handler stored against Runtime cloudfront-js-1.0 is created, but TestFunction reports FunctionErrorMessage 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. SyntaxError: Token "async" not supported in this version in <line>' — fixed text, with the line number of the first async token taken from the submitted code — and FunctionOutput empty.
Emulator: the cloudfront-js-1.0 test reports FunctionErrorMessage '' — the code parses and runs, so the two runtimes are indistinguishable.
Why: a developer validating a function against the legacy runtime gets a false pass; code that cannot parse in production is reported healthy.
Fix: the function runtime selection/parser — reject cloudfront-js-1.0 code using ES2017+ tokens with AWS's SyntaxError text and the offending line.
Traces: cloudfront.test-function-async-handler-awaits-on-runtime-2-and-fails-to-parse-on-runtime-1

## Evidence
Replay output, one line per cause:
1. connection-function-decides-from-test-client-ip: "judging 192.0.2.30 raised 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: TypeError: not a function'" (expected ConnectionFunctionErrorMessage ''). connection-function-custom-log-data-truncates-past-800-bytes: "logging 800 bytes raised" the same string. connection-function-memory-cap-refuses-oversized-buffer: "a 256 KiB buffer failed:" the same string; that check's own expected cap text is 'The Connection function associated with the CloudFront distribution is invalid or could not run. MemoryError'.
2. function-buffer-encodings-match-utf8-bytes: "the function raised: 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. Error: ReferenceError: Buffer is not defined'". test-function-buffer-encodes-utf8-on-runtime-2-and-is-undefined-on-runtime-1: "runtime 2.0 reported 'The CloudFront function ... Error: ReferenceError: Buffer is not defined'".
3. function-crypto-unsupported-algorithm-rejected: "sha512 under a guard recorded {'value': 'err:Error:Digest method not supported'}, expected 'err:TypeError:not supported algorithm: \"sha512\"'".
4. function-memory-cap-refuses-oversized-buffer: "a 3 MiB buffer gave error '', output '{\"request\":{\"method\":\"GET\",\"uri\":\"/memory\",\"headers\":{\"x-held-bytes\":{\"value\":\"3145728\"}},...}}'"; expected FunctionErrorMessage '... MemoryError' with empty output.
5. test-function-async-handler-awaits-on-runtime-2-and-fails-to-parse-on-runtime-1: "runtime 1.0 reported ''"; expected 'The CloudFront function associated with the CloudFront distribution is invalid or could not run. SyntaxError: Token \"async\" not supported in this version in 2'.

## Steps to Reproduce
Replay the checks in trace_ids. Per cause: (1) CreateConnectionFunction with runtime cloudfront-js-2.0 whose body is `function connectionHandler(connection){ connection.logCustomData(connection.clientIp); connection.allow(); }` and call TestConnectionFunction with ConnectionObject {"clientIp":"192.0.2.30"}. (2) CreateFunction (cloudfront-js-2.0) using Buffer.from(...,'utf8').toString('base64') and TestFunction it. (3) CreateFunction whose handler calls require('crypto').createHash('sha512') inside try/catch and records e.name + ':' + e.message; TestFunction it. (4) CreateFunction whose handler builds a 3072 KiB string and TestFunction it (and a 256 KiB control). (5) CreateFunction with the same async handler twice, once Runtime cloudfront-js-2.0 and once cloudfront-js-1.0, and TestFunction both.
