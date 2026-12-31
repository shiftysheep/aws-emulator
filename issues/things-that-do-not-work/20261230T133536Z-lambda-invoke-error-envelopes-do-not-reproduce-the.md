Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-handler-raise-traces-across-runtime-families
Issue-Step: task#38
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-handler-raise-traces-across-runtime-families lambda-nodejs-handler-invoke-envelopes lambda-nodejs16-and-python38-functions-create-update-and-invoke lambda-nodejs16-raise-traces-on-x86-64-and-arm64 lambda-nodejs-runtimes-create-read-and-invoke lambda-init-error-and-bytes-handler-invokes lambda-python-handler-invoke-envelopes lambda-invoke-json-payloads-ending-inside-arrays lambda-invoke-malformed-json-payload-classes lambda-invoke-non-json-payloads-and-enum-case lambda-invoke-json-value-followed-by-trailing-text lambda-runtime-changes-across-families-and-to-deprecated-runtimes
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|Invoke|2xx->2xx|$.trace[*]
Issue-Key: lambda|Invoke|2xx->2xx|$.requestId
Issue-Key: lambda|Invoke|2xx->2xx|$headers.content-type
Issue-Key: lambda|Invoke|4xx->4xx|$.message
Issue-Key: lambda|Invoke|2xx->2xx|$.errorMessage
Issue-Key: lambda|Invoke|2xx->2xx|$.errorType
Issue-Key: lambda|Invoke|2xx->2xx|$.stackTrace[*]
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: Invoke error envelopes do not reproduce the managed runtimes' traces, error types and content type

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
9 causes. When a handler fails, Lambda returns 200 with an error envelope produced by the managed runtime interface client: errorType/errorMessage plus the runtime's own stack frames, and a content type that follows the handler's return value. The emulator's envelopes carry the emulator's frames, its own error classes and a fixed JSON content type, so a client that reads the envelope sees a different failure from the one AWS reports.

Cause 1 of 9: Node.js handler exception - the trace names the emulator's frames.
AWS: recorded behavior only (the Smithy model types Payload as an opaque blob). For a Node.js handler that throws, the trace's frames are the awslambdaric frames: '    at Runtime.handler (file:///var/task/index.mjs:<line>:<col>)' then '    at Runtime.handleOnceNonStreaming (file:///var/runtime/index.mjs:<line>:<col>)'. The fixed parts are the frame templates and the /var/task, /var/runtime paths; line/column numbers come from the handler source and the runtime build.
Emulator: emits '    at handler (...)' and '    at callHandler (file:///var/runtime/index.mjs:...)' - frame functions that do not exist in the managed runtime.
Why: tooling that parses the trace to locate the failing frame (or asserts the runtime entry point) misreads the failure; the trace does not describe the runtime AWS actually runs.
Fix: the Invoke handler's Node.js error-envelope serializer.
Traces: lambda-handler-raise-traces-across-runtime-families#task#38 (cluster of 11: also task#39, task#40, lambda-nodejs-handler-invoke-envelopes#task#21,#22,#29, lambda-nodejs16-and-python38-functions-create-update-and-invoke#task#19,#20, lambda-nodejs16-raise-traces-on-x86-64-and-arm64#task#7..9).

Cause 2 of 9: Node.js streaming/buffered handler exception - the trace is truncated to two frames.
AWS: the envelope carries the BufferedInvokeProcessor frames ('    at BufferedInvokeProcessor.handler', '    at BufferedInvokeProcessor.processInvoke', then the _Runtime/InvokeStoreSingle/ignition frames) plus a `requestId` member.
Emulator: emits two unrelated frames ('    at handler', '    at callHandler'), omits the remaining six frames and omits `requestId`.
Why: the envelope loses the request id a caller correlates with logs, and the trace is unusable for diagnosis.
Fix: the same serializer, buffered-invoke path.
Traces: lambda-handler-raise-traces-across-runtime-families#task#41 (cluster of 4: also lambda-nodejs-runtimes-create-read-and-invoke#task#22..24).

Cause 3 of 9: Node.js initialization error - the module-load trace is truncated.
AWS: an init failure's trace is '    at file:///var/task/index.mjs:<line>:<col>' followed by the ESM loader frames ('    at ModuleJob.run (node:internal/modules/esm/module_job:...)', '    at async onImport.tracePromise.__proto__ ...', '    at async _tryAwaitImport/_tryRequire/_loadUserApp/UserFunction.js.module.exports.load/start ...').
Emulator: emits one frame '    at <anonymous> (file:///var/task/index.mjs:1:85)' and no loader frames.
Why: the caller cannot distinguish an init-time failure from a handler-time one, which is exactly what those frames encode.
Fix: the same serializer, init-error path.
Traces: lambda-init-error-and-bytes-handler-invokes#task#7 (cluster of 4: also task#8, task#9, lambda-nodejs-handler-invoke-envelopes#task#25).

Cause 4 of 9: a bytes-returning handler's response content type.
AWS: when the handler returns raw bytes the response's Content-Type is 'application/octet-stream'.
Emulator: always 'application/json'.
Why: a client that dispatches on Content-Type parses binary output as JSON and fails, or silently mis-decodes it.
Fix: the Invoke handler's response serializer - derive Content-Type from the handler result.
Traces: lambda-init-error-and-bytes-handler-invokes#task#10 (cluster of 4: also task#11, task#12, lambda-python-handler-invoke-envelopes#task#39).

Cause 5 of 9: an unparseable Invoke payload is reported at the wrong position with the wrong token.
AWS: 400 InvalidRequestContentException with `message` = 'Could not parse request body into json: Could not parse payload into json: Unrecognized token '<token>': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false')\n at [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 1, column: <col>]'. The fixed text is the Jackson sentence; the variable parts are the offending token and the line/column, which AWS reports at the START of the unrecognized token.
Emulator: reports "Unexpected character ('l' (code 108)): was expecting end of the document" at a later column - a different diagnosis of the same body.
Why: the message is the only description of what was wrong with the payload; pointing at the wrong offset with the wrong complaint sends the caller looking in the wrong place.
Fix: the Invoke payload parser's error mapping.
Traces: lambda-invoke-json-payloads-ending-inside-arrays#task#19 (cluster of 14 across lambda-invoke-malformed-json-payload-classes, lambda-invoke-non-json-payloads-and-enum-case, lambda-python-handler-invoke-envelopes).

Cause 6 of 9: a JSON value followed by trailing text reaches the handler as the wrong error class.
AWS: the payload is handed to the runtime, which fails in JSON.parse: errorType 'SyntaxError', errorMessage 'Unexpected non-whitespace character after JSON at position <n> (line <l> column <c>)', trace[0] the same text prefixed 'SyntaxError: ', then '    at JSON.parse (<anonymous>)' and '    at Runtime.handleOnceNonStreaming (file:///var/runtime/index.mjs:...)'.
Emulator: errorType 'Runtime.InvalidEvent', errorMessage 'SyntaxError: unexpected data at the end', trace[0] 'Runtime.InvalidEvent: SyntaxError: unexpected data at the end' and no further frames.
Why: errorType is what a client branches on; 'Runtime.InvalidEvent' is a different class from the handler-side SyntaxError AWS reports, and the position of the offending character is lost.
Fix: the Node.js runtime shim's event-parse error mapping.
Traces: lambda-invoke-json-value-followed-by-trailing-text#task#14 (cluster of 9: also task#15, task#16, task#20..22, lambda-invoke-malformed-json-payload-classes#task#28..30).

Cause 7 of 9: an out-of-memory invocation is reported as a timeout.
AWS: errorType 'Runtime.OutOfMemory'.
Emulator: errorType 'Sandbox.Timedout'.
Why: memory exhaustion and timeout have opposite remediations (raise MemorySize vs raise Timeout); the caller is told to fix the wrong one.
Fix: the invoke sandbox's termination-reason classification.
Traces: lambda-nodejs-handler-invoke-envelopes#task#33.

Cause 8 of 9: a Python initialization error's stackTrace omits the importlib frames.
AWS: the stackTrace begins with '  File "/var/lang/lib/python3.12/importlib/__init__.py", line 90, in import_module\n    return _bootstrap._gcd_import(name[level:], package, level)\n' followed by the frozen importlib._bootstrap frames and ends with the user frame '  File "/var/task/index.py", line 1, in <module>\n    raise RuntimeError("probe init failure")\n'. The frame templates and paths are fixed; the line numbers follow the runtime build and the handler source.
Emulator: starts at '  File "<frozen importlib>", line 88, in import_module\n', reports different bootstrap line numbers and drops the final two frames.
Why: as cause 3 - the import chain is what identifies an init-time failure.
Fix: the Invoke handler's Python error-envelope serializer.
Traces: lambda-python-handler-invoke-envelopes#task#33 (cluster of 3: also task#34, task#35).

Cause 9 of 9: on a runtime changed to a deprecated family, the init trace loses its tail frames.
AWS: the trace ends with '    at _loadUserApp (file:///var/runtime/index.mjs:...)', '    at async UserFunction.js.module.exports.load (...)', '    at async start (...)', '    at async file:///var/runtime/index.mjs:...'.
Emulator: emits only the first three frames and omits those four.
Why: as cause 3.
Fix: the same Node.js envelope serializer, legacy-runtime path.
Traces: lambda-runtime-changes-across-families-and-to-deprecated-runtimes#task#36 (cluster of 3: also task#37, task#38).

## Evidence
Cause 1: expected `$.trace[1]` '    at Runtime.handler (file:///var/task/index.mjs:2:9)'; actual '    at handler (file:///var/task/index.mjs:2:26)'.
Cause 2: expected `$.trace[2]` '    at BufferedInvokeProcessor.processInvoke (...)' plus six further frames and `$.requestId`; actual '    at callHandler (...)' and nothing after.
Cause 3: expected nine frames starting '    at file:///var/task/index.mjs:1:7'; actual one frame '    at <anonymous> (file:///var/task/index.mjs:1:85)'.
Cause 4: expected header content-type 'application/octet-stream'; actual 'application/json'.
Cause 5: expected "Unrecognized token 'nulll': was expecting (JSON String, Number, Array, Object or token 'null', 'true' or 'false') ... column: 1"; actual "Unexpected character ('l' (code 108)): was expecting end of the document ... column: 5".
Cause 6: expected errorType 'SyntaxError' / errorMessage 'Unexpected non-whitespace character after JSON at position 3 (line 1 column 4)'; actual 'Runtime.InvalidEvent' / 'SyntaxError: unexpected data at the end'.
Cause 7: expected errorType 'Runtime.OutOfMemory'; actual 'Sandbox.Timedout'.
Cause 8: expected stackTrace[0] the /var/lang importlib frame and eight frames total; actual '<frozen importlib>' frame and six.
Cause 9: expected trace[3..6] the _loadUserApp/UserFunction/start frames; actual absent.

## Steps to Reproduce
Replay lambda-handler-raise-traces-across-runtime-families steps task#38 and task#41; lambda-init-error-and-bytes-handler-invokes steps task#7 and task#10; lambda-invoke-json-payloads-ending-inside-arrays step task#19; lambda-invoke-json-value-followed-by-trailing-text step task#14; lambda-nodejs-handler-invoke-envelopes step task#33; lambda-python-handler-invoke-envelopes step task#33; lambda-runtime-changes-across-families-and-to-deprecated-runtimes step task#36.
