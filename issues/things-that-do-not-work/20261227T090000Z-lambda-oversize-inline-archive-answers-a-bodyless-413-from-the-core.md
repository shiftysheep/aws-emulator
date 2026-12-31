Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected lambda.direct-zip-upload-over-request-size-limit-rejected lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected|run#11|AssertionError|assert got == want, f"a {_CEILING + 1}-byte ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.direct-zip-upload-over-request-size-limit-rejected|run#11|AssertionError|assert (code, status) == ("RequestEntityTooLargeException", 413), (
Issue-Key: lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected|run#10|AssertionError|assert got == want, f"a {_CEILING + 1}-byte layer ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update|run#19|AssertionError|assert got == want, f"oversized CreateFunction answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# lambda: a request carrying a 50 MB inline archive is answered a bodyless HTTP 413 by the CORE before the service sees it

> _Note: this cause was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 1 of 8 of `20261226T192230Z-lambda-reopens-lambda-control-plane-8-causes-still-diverge.md`. Causes 2, 3, 6 and 7 of that issue (the InvokeAsync payload sentence, the idempotent version delete, `ImageUri is required.` and the DLQ-target sentence) are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its four checks are not recorded as working. Its four `Issue-Key`s and the four matching `Issue-Trace-Ids` moved with it._

## Operation
CreateFunction

## Description
AWS: a `CreateFunction` / `UpdateFunctionCode` / `PublishLayerVersion` whose inline `ZipFile`
passes the account's zipped-size ceiling is refused HTTP 413 with error code
`RequestEntityTooLargeException` and the message `Zipped size must be smaller than <N> bytes`
(fixed text; `<N>` is the account's `CodeSizeZipped` limit, 52428800 by default, taken from
service state). A request past the per-operation request-body ceiling is refused the same way
with `Request must be smaller than <N> bytes for the <Operation> operation`.

Emulator: the HTTP layer answers the status with nothing behind it — the checks read
`(413, '413', '')`, i.e. `Error.Code` is the literal status string and `Error.Message` is empty.

The SERVICE half of this cause is implemented: `crate::state::direct_upload_size_refusal`
(`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/package_code.rs`) is the one
reading of the zipped-size ceiling, asked by `CreateFunction`, `UpdateFunctionCode` and
`PublishLayerVersion` before anything is resolved or stored, and answered through
`crate::scaffolded::RequestEntityTooLargeException` (413, `RequestEntityTooLargeException`,
`Message`) — the same status and code the front door's own size refusal carries
(`src/service/request_quota.rs`). `tests/all/direct_upload_zipped_ceiling.rs` drives it end to
end on all three writes.

The ONE blocker, for whoever picks this up: these four checks each send a request body of about
70 MB (an archive travels inline as base64, 4 bytes per 3), and the CORE caps a request body on
the production serve path at `MAX_PRODUCTION_BODY_BYTES = 16 * 1024 * 1024`
(`vendor/server/src/lib.rs:913`), answering a status-only `413 PAYLOAD_TOO_LARGE` from
`read_production_body` (`vendor/server/src/lib.rs:993-1005`) before `service.handle_request` is
called at all. No seam of this service sees such a request — `override_refusal` and
`override_framework_error` are reached only for a request the orchestrator read — so no code
under `services/` can put an error code or a message behind that status, however the
per-operation quota table is written; `src/service/request_quota.rs` states the same under "What
this emulator can and cannot refuse here". `vendor/` is read-only from inside the emulator.

Required core change: `read_production_body` must hand a service a body up to the largest
published per-operation request quota (about 70 MB for the inline-archive writes), or the core
must let the addressed service word that transport refusal, so the lambda front door can answer
its modelled 413 for it.

Also unresolved by the service half, once a body that large reaches the handler: recorded
behaviour SERVES a `CreateFunction` carrying an archive AT the ceiling, which the request quota
AWS publishes for `CreateFunction` in this emulator's table (69905067, quoted verbatim into its
own refusal) is one byte below — base64 of 52428800 bytes is 69905068. Whoever lands the core
change has to settle that figure against a recorded `CreateFunction` refusal rather than round it
to a neighbouring operation's quota.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout, all
four checks, unchanged by the service-side fix above:

```
AssertionError: a 52428801-byte ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes')
AssertionError: a 56 MiB inline zip answered '413' HTTP 413: ''
AssertionError: a 52428801-byte layer ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes')
AssertionError: oversized CreateFunction answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes')
```

## Steps to Reproduce
1. `CreateFunction` and `PublishLayerVersion` with an inline `ZipFile` one byte past the
   zipped-size ceiling (52428801 bytes), and `CreateFunction` with a ~56 MiB inline zip, over the
   emulator's HTTPS data port.
2. AWS answers HTTP 413 with code `RequestEntityTooLargeException` and the quoted message; the
   emulator answers a bare 413 with no code and no body.
3. The same calls made in process (no production listener, so no body cap) are already answered
   with the modelled 413 — see `tests/all/direct_upload_zipped_ceiling.rs`.
