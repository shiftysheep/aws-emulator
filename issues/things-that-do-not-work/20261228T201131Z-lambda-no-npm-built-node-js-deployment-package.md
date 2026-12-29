Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.nodejs-native-addon-from-npm-loads lambda.nodejs-package-json-dependency-tree-imports lambda.nodejs-package-json-esm-dependency-with-exports lambda.nodejs-package-json-lodash-and-dayjs
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.nodejs-native-addon-from-npm-loads|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-package-json-dependency-tree-imports|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-package-json-esm-dependency-with-exports|_npm_package#2|Timeout|r = subprocess.run(
Issue-Key: lambda.nodejs-package-json-lodash-and-dayjs|_npm_package#2|Timeout|r = subprocess.run(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: dec4b030ad77759c2d7b44fcb2bfc758e3e33e83

# lambda: no npm-built Node.js deployment-package check can run — all four die at the 60 s harness cap with not one Lambda call graded

> _Note: this issue was identified against the code base at commit `dec4b030ad77759c2d7b44fcb2bfc758e3e33e83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
One net-new root cause, grounded in the four failing checks the suite lists under `### lambda` that this run marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: every behavioral check that builds a Node.js deployment package the documented way — `npm install` from a package.json into node_modules, zipped beside the handler — makes no progress at all and is killed at the harness cap, so nothing about CreateFunction, the package's State transition or the sandbox's Node module resolution is ever observed. Failing check ids: lambda.nodejs-native-addon-from-npm-loads, lambda.nodejs-package-json-dependency-tree-imports, lambda.nodejs-package-json-esm-dependency-with-exports, lambda.nodejs-package-json-lodash-and-dayjs.

AWS: Smithy (services/service-com-amazonaws-lambda-awsgirapiservice) models CreateFunction as POST /2015-03-31/functions -> 201 with required FunctionName, Role and Code (FunctionCode, whose ZipFile member carries the deployment package), optional Runtime (enum), Handler (@length max 128, @pattern ^[^\s]+$), Architectures (@length 1..1), Timeout (@range 1..5400), MemorySize (@range 128..32768), returning FunctionConfiguration with State/StateReason; errors InvalidParameterValueException (400), CodeStorageExceededException (400), ResourceConflictException (409), ResourceNotFoundException (404). The model says nothing about how a deployment package is built or how the sandbox resolves modules, so for packaging this is recorded behavior only: the recordings build the node_modules tree with `npm install --omit=dev --no-audit --no-fund --ignore-scripts` from a pinned package.json (plus `--os=linux --cpu=x64 --libc=glibc` for the prebuilt-addon case) against the public npm registry, zip index.js + package.json + the whole node_modules tree, CreateFunction(Runtime nodejs22.x, Handler index.handler, Architectures [x86_64], Timeout 30, MemorySize 512), poll GetFunctionConfiguration to State 'Active', then Invoke(RequestResponse) and grade what the handler resolved from /var/task: require('axios').VERSION == 1.7.9 with its transitive follow-redirects resolvable, an ESM dependency reached through its package.json exports map, lodash/dayjs, and a prebuilt N-API addon loaded as /var/task/node_modules/@node-rs/crc32-linux-x64-gnu/crc32.linux-x64-gnu.node computing crc32('123456789') == 0xCBF43926 and crc32c('123456789') == 0xE3069283.

Emulator: all four checks end identically with `Check timed out after 60.0s` and no graded assertion whatsoever — no CreateFunction response, no State, no Invoke payload, no status code or error code to compare. The only work ahead of the first AWS call in each check is the `npm install` subprocess, whose own timeout is 240 s — four times the harness's 60 s cap — so a registry host that never answers consumes the whole budget before any Lambda operation is issued. Hypothesis: this is the Node.js twin of an already-filed cause, open issue 20261123T174035Z-lambda-the-emulator-serves-no-address-for-the.md, where the three requirements.txt packaging checks are refused with `CapabilityNotOffered: the target serves no address for pypi.org` / `EgressRefused: 'pypi.org' is not the endpoint under test (127.0.0.1)`; here the unreachable third-party host is the public npm registry, and because the fetch happens in a subprocess it stalls instead of being refused outright. That open issue names only the three python checks and does not carry any of these four replay keys, so it does not cover them.

Why: a client that vendors its dependencies the documented way — `npm install` into the package root, zip, CreateFunction — cannot get a single Node.js function with dependencies created or invoked. Nothing about Node module resolution inside the sandbox (CommonJS lookup under /var/task/node_modules, package.json exports maps, native .node addon loading) is reachable, and the whole npm packaging surface is unverifiable rather than merely wrong.

Fix: the emulator's endpoint/egress surface first — the package-index host these packaging checks fetch from must be served by the endpoint under test, exactly as the already-filed pypi cause asks, rather than a third-party address no emulator run can reach; and, once a package can be built and uploaded, the Node.js execution environment of the Invoke path must resolve the uploaded node_modules tree from /var/task (including a prebuilt N-API .node binary) rather than only the runtime's own modules.

Traces: lambda.nodejs-native-addon-from-npm-loads, lambda.nodejs-package-json-dependency-tree-imports, lambda.nodejs-package-json-esm-dependency-with-exports, lambda.nodejs-package-json-lodash-and-dayjs.

## Evidence
All four checks, verdict [mismatch], detail: `Error: Check timed out after 60.0s`. No further detail is produced because no assertion is reached.

Shared pre-AWS step (from the replayed check source, helper `_npm_package`):
    subprocess.run(["npm", "install", "--omit=dev", "--no-audit", "--no-fund", "--ignore-scripts", *extra_args], cwd=workdir, env=ctx.subprocess_env(), capture_output=True, text=True, timeout=240)
with the comment: "side-channel: the check fetches its pinned packages from the public npm registry at run time, exactly as `npm install` on the customer's machine would." A non-zero exit would surface as `npm install exited <rc>: <stderr>`; none of the four reports that, so the subprocess did not fail — it did not finish inside the 60 s the whole check is given.

Expected (AWS/recording), per check, after the package is built:
- CreateFunction(Runtime=nodejs22.x, Handler=index.handler, Architectures=[x86_64], Timeout=30, MemorySize=512, Code={ZipFile: <package>}) -> 201, then GetFunctionConfiguration State == 'Active';
- Invoke(RequestResponse, Payload={}) -> 200, FunctionError absent, and the decoded payload asserts:
  * nodejs-package-json-dependency-tree-imports: axios == '1.7.9', require.resolve('axios') and require('follow-redirects/package.json').version resolvable from /var/task;
  * nodejs-package-json-esm-dependency-with-exports: the ESM dependency reached through its package.json exports map;
  * nodejs-package-json-lodash-and-dayjs: both pinned libraries load and run;
  * nodejs-native-addon-from-npm-loads: the package's loaded native addons are exactly ['/var/task/node_modules/@node-rs/crc32-linux-x64-gnu/crc32.linux-x64-gnu.node'], crc32('123456789') == 0xCBF43926, crc32c('123456789') == 0xE3069283.

Actual (emulator): the run is cut off at 60 s with none of the above issued. Not one AWS request/response pair exists for these four checks, so there is no status, error code or body to diff — the packaging path is unreachable, not merely incorrect.

Comparison point already on record: the identical Python path fails fast instead of stalling, with `CapabilityNotOffered: the target serves no address for pypi.org` (open issue 20261123T174035Z-lambda-the-emulator-serves-no-address-for-the.md, 3 checks). That issue's replay keys are the three python checks only.

## Steps to Reproduce
1. Replay lambda.nodejs-package-json-dependency-tree-imports (and -esm-dependency-with-exports, -lodash-and-dayjs, and lambda.nodejs-native-addon-from-npm-loads).
2. Each check writes a package.json pinning its dependencies plus `overrides` for the whole transitive tree, then runs `npm install --omit=dev --no-audit --no-fund --ignore-scripts` (the addon check adds `--os=linux --cpu=x64 --libc=glibc`) in a temp dir, fetching from the public npm registry.
3. Observe that the subprocess neither completes nor exits non-zero within the check's 60 s budget: the check reports `Check timed out after 60.0s` and never issues CreateFunction.
4. Expected from there (blocked today): node_modules/.package-lock.json lists exactly the pinned versions; index.js + package.json + node_modules are zipped; CreateFunction(Runtime=nodejs22.x, Handler=index.handler, Architectures=[x86_64], Code={ZipFile:...}) returns 201 and settles State 'Active'; Invoke(RequestResponse) returns the handler's JSON with the vendored modules resolved from /var/task (and, for the addon check, the .node binary listed in require.cache with the two CRC check values).
5. Cross-check that the host, not the emulator's Lambda handlers, is the blocker: the same packaging shape built from pypi.org is refused outright with `the target serves no address for pypi.org` (already filed), while non-packaging nodejs22.x checks that upload an inline zip do reach CreateFunction and Invoke.
