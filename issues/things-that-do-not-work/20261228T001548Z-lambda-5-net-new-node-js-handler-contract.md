Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.nodejs24-callback-handler-rejected-until-rewritten-async lambda.nodejs24-context-succeed-and-done-removed-rejected lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected lambda.nodejs24-require-of-es-module-refused-without-require-module-flag lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.nodejs24-callback-handler-rejected-until-rewritten-async|run#12|AssertionError|assert got == ("Runtime.CallbackHandlerDeprecated", _DEPRECATED_MESSAGE), (
Issue-Key: lambda.nodejs24-context-succeed-and-done-removed-rejected|run#9|AssertionError|assert got == ("TypeError", f"context.{via} is not a function"), (
Issue-Key: lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected|run#3|AssertionError|assert got == ("SyntaxError", _REFUSAL), f"{runtime}: the import failed with {got!r}"
Issue-Key: lambda.nodejs24-require-of-es-module-refused-without-require-module-flag|run#6|AssertionError|assert got == served, f"with the flag set the handler answered {got!r}, expected {served!r}"
Issue-Key: lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics|run#4|AssertionError|assert got == _EXPECTED, f"{runtime}: url results were {got!r}, expected {_EXPECTED!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57318fe78fea6e983b8f294b2d13bcb3c458b32a

# lambda: 5 net-new Node.js handler-contract and module-loader causes — the nodejs24 callback-handler refusal is missing, TypeError messages drop the callee, the CJS named-export refusal is reworded, require(ESM) is refused with the flag set, and legacy url.resolve diverges

> _Note: this issue was identified against the code base at commit `57318fe78fea6e983b8f294b2d13bcb3c458b32a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Five independent defects in how the emulator's Node.js runtime loads modules and reports handler-contract violations. Each cause below is a separate root cause and must be closed separately; all five belong to the lambda service's Node.js runtime. The Smithy model says nothing about runtime-internal behaviour, so each cause cites the documented AWS runtime contract plus the recorded replay output.

Cause 1 of 5: a callback-style handler on nodejs24.x is not refused with Runtime.CallbackHandlerDeprecated.
AWS: starting with Node.js 24, Lambda has removed support for callback-based handlers; invoking `(event, context, callback) => ...` answers HTTP 200 with FunctionError 'Unhandled' and the payload errorType 'Runtime.CallbackHandlerDeprecated' and the fixed errorMessage 'ERROR: AWS Lambda has removed support for callback-based function handlers starting with Node.js 24. You need to modify this function to use a supported handler signature to use Node.js 24 or later. For more information see https://docs.aws.amazon.com/lambda/latest/dg/nodejs-handler.html.' (https://docs.aws.amazon.com/lambda/latest/dg/nodejs-handler.html). The message is entirely fixed text — no value from the request appears in it.
Emulator: the handler is invoked anyway and fails with {'errorType': 'TypeError', 'errorMessage': 'not a function', 'trace': ['TypeError: not a function', '    at handler (file:///var/task/index.mjs:2:39)']} — i.e. the runtime calls the handler with no third argument instead of refusing it.
Why: a customer migrating to Node.js 24 gets an opaque TypeError instead of the refusal that tells them to rewrite the handler, and a handler that must be rejected is partially executed.
Fix: handler-signature validation in the nodejs24+ runtime bootstrap of the lambda component.
Traces: lambda.nodejs24-callback-handler-rejected-until-rewritten-async.

Cause 2 of 5: a TypeError raised for a missing member reports only 'not a function', dropping the callee text.
AWS: context.succeed/context.done are removed from the Node.js 24 runtime, so calling one raises TypeError with the message 'context.succeed is not a function' (respectively 'context.done is not a function') — the fixed part is ' is not a function', the leading text is the expression from the handler's own source.
Emulator: the payload is {'errorType': 'TypeError', 'errorMessage': 'not a function'} — the callee is missing from the message, for both members.
Why: the errorMessage a client logs or matches on no longer names what was missing, so the failure is undiagnosable; note the emulator DOES include the callee for other members (see 'crypto.generateKeyPairSync is not a function' in the companion issue), so the message construction is inconsistent.
Fix: the JavaScript engine/runtime error-message construction the lambda component serves.
Traces: lambda.nodejs24-context-succeed-and-done-removed-rejected.

Cause 3 of 5: the ESM named-import refusal for an undetectable CommonJS export is reworded.
AWS: importing a named export that static analysis cannot see in a CommonJS dependency fails with a SyntaxError whose message is Node's fixed text: "Named export 'greet' not found. The requested module 'cjs-opaque' is a CommonJS module, which may not support all module.exports as named exports.\nCommonJS modules can always be imported via the default export, for example using:\n\n..." — the fixed text is the sentence template, the variable parts are the export name and the module SPECIFIER as written in the import.
Emulator: the error is a SyntaxError with the message "Could not find export 'greet' in module 'file:///var/task/node_modules/cjs-opaque/index.js'" — different wording, and the resolved file URL in place of the specifier; it also omits the default-import remedy the real message carries.
Why: a build or handler that matches on this message, or a developer reading it, gets neither Node's wording nor the remedy; the specifier they wrote is replaced by an absolute path.
Fix: the ESM loader's named-export resolution error in the Node.js runtime of the lambda component.
Traces: lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected.

Cause 4 of 5: require() of an ES module is refused even when NODE_OPTIONS enables it.
AWS: with the function's NODE_OPTIONS set to '--experimental-require-module', a CommonJS handler may `require('./shapes.mjs')` and use its exports — the invoke answers 200 with no FunctionError and the handler's result.
Emulator: with the flag set the invoke answers 200 with FunctionError 'Unhandled' and {'errorType': 'Runtime.UserCodeSyntaxError', 'errorMessage': "SyntaxError: Unexpected token 'export'"}, i.e. the .mjs file is parsed as CommonJS and the flag is ignored.
Why: a package that mixes a CommonJS entry point with ES-module files, which runs on AWS once the documented flag is set, cannot be loaded at all; the refusal also misattributes the failure to the customer's syntax.
Fix: NODE_OPTIONS handling and the CommonJS/ESM interop of the module loader in the Node.js runtime of the lambda component.
Traces: lambda.nodejs24-require-of-es-module-refused-without-require-module-flag.

Cause 5 of 5: legacy url.resolve() diverges on a relative base.
AWS: the managed Node.js runtimes are stock Node, where require('url').resolve('', 'x') returns 'x'.
Emulator: it returns '/x' — the other three pairs in the same call ('/' + '#/definitions/a', '/schema' + '#a', '/a/b' + '../c') and both url.parse legs match, so only the empty-base case diverges.
Why: a handler using the legacy url module to join paths produces a different, root-anchored URL in the emulator than in AWS, which silently changes the target of a request rather than failing.
Fix: the legacy url module implementation in the Node.js runtime of the lambda component.
Traces: lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1), all under service heading `### lambda`:

1) lambda.nodejs24-callback-handler-rejected-until-rewritten-async [mismatch]: AssertionError: the callback handler on nodejs24.x reported ('TypeError', 'not a function'); full payload {'errorType': 'TypeError', 'errorMessage': 'not a function', 'trace': ['TypeError: not a function', '    at handler (file:///var/task/index.mjs:2:39)', '    at callHandler (file:///var/runtime/index.mjs:3271:41)']} — expected ('Runtime.CallbackHandlerDeprecated', 'ERROR: AWS Lambda has removed support for callback-based function handlers starting with Node.js 24. You need to modify this function to use a supported handler signature to use Node.js 24 or later. For more information see https://docs.aws.amazon.com/lambda/latest/dg/nodejs-handler.html.').
2) lambda.nodejs24-context-succeed-and-done-removed-rejected [mismatch]: AssertionError: nodejs24.x calling context.succeed reported ('TypeError', 'not a function') — expected ('TypeError', 'context.succeed is not a function').
3) lambda.nodejs-esm-named-import-of-undetectable-commonjs-export-rejected [mismatch]: AssertionError: nodejs22.x: the import failed with ('SyntaxError', "Could not find export 'greet' in module 'file:///var/task/node_modules/cjs-opaque/index.js'") — expected ('SyntaxError', "Named export 'greet' not found. The requested module 'cjs-opaque' is a CommonJS module, which may not support all module.exports as named exports.\nCommonJS modules can always be imported via the default export, for example using:\n\n...").
4) lambda.nodejs24-require-of-es-module-refused-without-require-module-flag [mismatch]: AssertionError: with the flag set the handler answered (200, 'Unhandled', {'errorType': 'Runtime.UserCodeSyntaxError', 'errorMessage': "SyntaxError: Unexpected token 'export'"}), expected (200, None, {'perimeter': 20}).
5) lambda.nodejs-legacy-url-resolve-and-parse-match-node-semantics [mismatch]: AssertionError: nodejs22.x: url results were {'resolved': ['/#/definitions/a', '/x', '/schema#a', '/c'], 'pathname': '/a', 'queryValue': '1'}, expected {'resolved': ['/#/definitions/a', 'x', '/schema#a', '/c'], 'pathname': '/a', 'queryValue': '1'}.

## Steps to Reproduce
Create an execution role trusting lambda.amazonaws.com, then CreateFunction with an inline zip and Invoke:
1) runtime nodejs24.x, index.mjs exporting `export const handler = (event, context, callback) => callback(null, {product: event.x * event.y});`; invoke with {"x":6,"y":7} — expect FunctionError 'Unhandled' with errorType Runtime.CallbackHandlerDeprecated and the documented message, observe TypeError 'not a function'.
2) runtime nodejs24.x, handler calling `context.succeed({})` (and in a second function `context.done()`) — expect TypeError 'context.succeed is not a function'.
3) runtime nodejs22.x/nodejs24.x, package containing node_modules/cjs-opaque/index.js = `module.exports = Object.assign({}, { greet: () => 'hi' });` and a .mjs doing `import { greet } from 'cjs-opaque'`; the handler imports that module dynamically and reports the error name/message.
4) runtime nodejs24.x, package of index.js = `const shapes = require('./shapes.mjs'); exports.handler = async (e) => ({perimeter: shapes.perimeter(e.side)});` plus shapes.mjs = `export function perimeter(side){return 4*side;}`; UpdateFunctionConfiguration with Environment.Variables.NODE_OPTIONS = '--experimental-require-module', then Invoke with {"side":5} — expect {"perimeter":20}.
5) runtime nodejs22.x, handler returning `event.pairs.map(([a,b]) => require('url').resolve(a,b))`; invoke with pairs [["/","#/definitions/a"],["","x"],["/schema","#a"],["/a/b","../c"]] — expect the second element to be 'x'.
