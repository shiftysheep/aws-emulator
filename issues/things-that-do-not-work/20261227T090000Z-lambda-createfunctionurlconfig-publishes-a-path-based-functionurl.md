Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin|run#16|AssertionError|assert (parts.scheme, parts.path, parts.query) == ("https", "/", ""), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# lambda: CreateFunctionUrlConfig publishes a path-based FunctionUrl, because no host of the documented form leads back to this process

> _Note: this cause was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 8 of 8 of `20261226T192230Z-lambda-reopens-lambda-control-plane-8-causes-still-diverge.md`. Causes 2, 3, 6 and 7 of that issue are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its check is not recorded as working. Its `Issue-Key` and its `Issue-Trace-Id` moved with it._

## Operation
CreateFunctionUrlConfig

## Description
AWS: `CreateFunctionUrlConfig` (`POST /2021-10-31/functions/{FunctionName}/url`, success 201)
returns a required `FunctionUrl` of the form `https://<url-id>.lambda-url.<region>.on.aws/` —
scheme `https`, path exactly `/`, no query (Smithy: `FunctionUrl` is required, `@length(40, 100)`).
The host is the URL id, so a handler reached through it sees that name in the `Host` header.

Emulator: `https://127.0.0.1:<port>/_aws/lambda-url/<32-hex>/` — the url id is carried in the PATH,
so the published address has a non-`/` path. (The port and host are per-run values and are not the
requirement; the FORM is.)

The ONE blocker, for whoever picks this up: `FunctionUrlConfig$FunctionUrl` is "a dedicated
HTTP(S) endpoint that you can use to invoke your function", so the announced value has to be an
address a client of THIS process can dial and reach the function at, and nothing on the machine a
client runs on resolves `<url-id>.lambda-url.<region>.on.aws`. `announced_function_url`
(`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/function_url.rs:213-277`)
therefore announces the authority of a listener the core bound — one per function URL
(`src/state/function_url_endpoint.rs:5-17`) — and carries the url id behind the reserved
`/_aws/lambda-url/` marker, the addressing the same module resolves. Announcing the documented
form instead would hand every caller an address that resolves nowhere (and whose TLS the one
certificate every listener of this process presents does not name), which is the "endpoint that
resolves nowhere" the merge gate's own review rules block a fix for. Two earlier attempts
(`issues/things-that-now-work/20261217T032104Z-cloudfront-lambda-logs-createfunctionurlconfig-returns-a-path-based.md`,
`.../20261221T204112Z-lambda-reopens-createfunctionurlconfig-again-publishes-functionurl-on-an.md`)
did not leave this check passing.

What IS already in this service's power and done: the plane SERVES the documented host for a
client that does resolve it (`named_endpoint` in the same module), so a consumer that addresses
`<url-id>.lambda-url.<region>.on.aws` is answered.

What the fix needs from outside this crate: a way for an address of the documented form to reach
this process on the client's machine — a core-owned resolver hook, a hosts-file entry the core
owns, or a client-side rewrite the core performs — so that announcing the documented form still
leaves the URL dialable. `vendor/` is read-only from inside the emulator.
`issues/things-that-do-not-work/20261222T114024Z-cloudfront-lambda-logs-createfunctionurlconfig-publishes-a-path-style.md`
names the same shape under a different service heading and does not carry this check.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout:

```
AssertionError: FunctionUrl has an unexpected form: 'https://127.0.0.1:39779/_aws/lambda-url/506f95e7a4c944b082d8e5f506bc8e4f/'
```

Expected `(scheme, path, query) == ('https', '/', '')`.

## Steps to Reproduce
1. `CreateFunctionUrlConfig(FunctionName=<name>, AuthType='AWS_IAM')` and read `FunctionUrl`.
2. AWS: `https://<url-id>.lambda-url.<region>.on.aws/`, i.e. scheme `https`, path `/`, no query;
   the emulator answers a path-style address on the loopback interface.
