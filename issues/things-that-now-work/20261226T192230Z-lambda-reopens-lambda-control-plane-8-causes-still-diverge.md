Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected lambda.direct-zip-upload-over-request-size-limit-rejected lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update lambda.invoke-async-payload-over-256-kib-rejected lambda.delete-function-answers-no-content-and-its-log-group-outlives-it lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update lambda.image-config-working-directory-length-limit-rejected lambda.image-package-type-with-zip-code-rejected lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected|run#11|AssertionError|assert got == want, f"a {_CEILING + 1}-byte ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.direct-zip-upload-over-request-size-limit-rejected|run#11|AssertionError|assert (code, status) == ("RequestEntityTooLargeException", 413), (
Issue-Key: lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected|run#10|AssertionError|assert got == want, f"a {_CEILING + 1}-byte layer ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update|run#19|AssertionError|assert got == want, f"oversized CreateFunction answered {got!r}, expected {want!r}"
Issue-Key: lambda.invoke-async-payload-over-256-kib-rejected|run#21|AssertionError|assert got == ("RequestEntityTooLargeException",
Issue-Key: lambda|DeleteFunction|ResourceNotFoundException
Issue-Key: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update|_refusal#20|AssertionError|raise AssertionError(f"the update was accepted, answering {sorted(result)!r}")
Issue-Key: lambda.image-config-working-directory-length-limit-rejected|expect_error#9|AssertionError|assert got_message == message, f"unexpected message {got_message!r}"
Issue-Key: lambda.image-package-type-with-zip-code-rejected|run#8|AssertionError|assert (code, message) == (
Issue-Key: lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected|run#23|AssertionError|assert (code, status, message) == (
Issue-Key: lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected|run#24|AssertionError|assert (code, status, message) == (
Issue-Key: lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected|run#35|AssertionError|assert (code, status, message) == ("InvalidParameterValueException", 400, expected), (
Issue-Key: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin|run#16|AssertionError|assert (parts.scheme, parts.path, parts.query) == ("https", "/", ""), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# REOPENS lambda control plane: 8 causes still diverge — oversize refusals are a bare 413, DeleteFunction by version ARN is not found, unzippable code accepted, image/alias refusal wordings and the path-based FunctionUrl

> _Note: this issue was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
REOPENS 20261217T065200Z-lambda-control-plane-10-causes-oversize-requests-answer.md: its fix left the call refused.

This replay re-ran every check that issue listed in its Issue-Trace-Ids and 13 of them still fail. They cluster into EIGHT distinct root causes, numbered below. Each cause must be closed before submitting; the issue is not one cause.

=== Cause 1 of 8: every oversize direct-upload refusal is still a bare HTTP 413 with no error code and no message ===
AWS: a CreateFunction / UpdateFunctionCode / PublishLayerVersion request whose inline ZipFile passes the zipped-size ceiling is refused with HTTP 413 and error code `RequestEntityTooLargeException`, message `Zipped size must be smaller than <N> bytes` — fixed text, with <N> the account's CodeSizeZipped limit (52428800 by default) taken from service state, not from the request. A request past the request-body ceiling is refused the same way with `Request must be smaller than <N> bytes for the <Operation> operation` (fixed text; <N> the limit and <Operation> the operation name). Smithy: the lambda model carries no `RequestEntityTooLargeException` shape (only `RequestTooLargeException`, httpError 413, for Invoke), so this code/message pair is recorded behavior only; the recorded responses are HTTP 413 carrying that code.
Emulator: the HTTP layer answers the status with nothing behind it — the checks read `(413, '413', '')`, i.e. `Error.Code` is the literal status string and `Error.Message` is empty.
Why: no SDK can classify the failure. `Error.Code` is not a modelled code, so error-type dispatch, retry classification and size-reduction logic in every AWS SDK fall through to a generic HTTP failure, and the client never learns which limit it passed.
Fix: the oversize/request-body guard in the Lambda front door and in the CreateFunction / UpdateFunctionCode / PublishLayerVersion handlers, which must emit a modelled 413 error body instead of letting the transport answer a bare 413.
Traces: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected; lambda.direct-zip-upload-over-request-size-limit-rejected; lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected; lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update

=== Cause 2 of 8: InvokeAsync's oversize refusal now carries the right code but the wrong message ===
AWS: InvokeAsync of a payload past the 262144-byte event ceiling is refused with code `RequestEntityTooLargeException`, message `<N> byte payload is too large for the Event invocation type (limit <L> bytes)` — the fixed text is `byte payload is too large for the Event invocation type (limit ` ... ` bytes)`; <N> is the request's own byte count and <L> the Event-invocation limit from service state. Smithy: InvokeAsync is `POST /2014-11-13/functions/{FunctionName}/invoke-async`, deprecated, success code 202; this refusal code/message is recorded behavior only.
Emulator: the code is now `RequestEntityTooLargeException` (the previous `ServiceQuotaExceededException` was fixed) but the message is the emulator's own sentence `Request must be smaller than 262144 bytes for the InvokeAsync operation` — it neither names the submitted size nor words the Event-invocation-type rule.
Why: a client that parses or logs the refusal cannot tell how far over the limit it was, and message-matching retry logic written against AWS's wording does not fire.
Fix: the InvokeAsync handler's payload-size guard message.
Traces: lambda.invoke-async-payload-over-256-kib-rejected

=== Cause 3 of 8: DeleteFunction naming a published version is still refused as not found ===
AWS: DeleteFunction is modelled `DELETE /2015-03-31/functions/{FunctionName}` with an optional `Qualifier` query member and is marked idempotent; it answers 204 No Content for a published version, the version then reads and invokes as `ResourceNotFoundException: Function not found: <function arn>:<version>`, and a REPEAT delete of that same already-deleted version answers 204 again. The function's log group outlives the delete.
Emulator: the DeleteFunction call naming version 1 raises `ResourceNotFoundException` with `Function not found: arn:aws:lambda:<region>:<account>:function:<name>:1` — the version-qualified delete is refused rather than performed/idempotently accepted, so the check never gets past it.
Why: every deployment tool that prunes old versions (and every idempotent cleanup path) sees a hard 404 where AWS answers 204, so teardown fails and the caller cannot distinguish "already gone" from "never existed".
Fix: qualifier resolution and idempotency in the DeleteFunction handler.
Traces: lambda.delete-function-answers-no-content-and-its-log-group-outlives-it

=== Cause 4 of 8: UpdateFunctionCode still accepts an unzippable deployment package ===
AWS: UpdateFunctionCode with a ZipFile that is not a readable zip is refused `InvalidParameterValueException` (httpError 400 per the model) with the fixed message `Could not unzip uploaded file. Please check your file, then try to upload again.`, and the function's `LastModified` and `CodeSha256` hold at their previous values until an accepted update.
Emulator: the call returns 200 and the whole FunctionConfiguration (Architectures, CodeSha256, CodeSize, LastModified, RevisionId, Version, ...), so the corrupt bytes are stored and LastModified moves.
Why: a client that uploads a truncated or corrupted artifact is told the deploy succeeded; the breakage only surfaces at the next invoke, and rollback tooling keyed on LastModified/CodeSha256 cannot tell the bad revision from the good one.
Fix: deployment-package validation in the UpdateFunctionCode handler, before the code and LastModified are committed to function state. (The open issue 20261128T180100Z-lambda-updatefunctioncode-accepts-a-corrupt-deployment-package.md names this shape for a different check and is not bound to this one.)
Traces: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update

=== Cause 5 of 8: CreateFunction resolves the container image before validating ImageConfig.WorkingDirectory, so the at-limit request draws the wrong refusal ===
AWS: ImageConfig.WorkingDirectory is length-validated before any image lookup. A value past the 1000-character limit is refused `ValidationException` with `1 validation error detected: Value '<value>' at 'imageConfig.workingDirectory' failed to satisfy constraint: Member must have length less than or equal to 1000`; the SAME request at exactly 1000 characters passes that check and is then refused on the role with `InvalidParameterValueException` / `The role defined for the function cannot be assumed by Lambda.` — the fixed text of both messages, with the rejected value and the member path as the only variables.
Emulator: the at-limit request is refused `Source image <account>.dkr.ecr.<region>.amazonaws.com/<repo>@sha256:<digest> does not exist. Provide a valid source image.` — the image is resolved before the role is checked, so the refusal names the image instead of the role and the ordering that proves the length check drew the first refusal is unobservable.
Why: a client cannot tell which input was wrong. A request with BOTH a bad image and a bad role must report the role refusal; here callers get an image error and "fix" the wrong field.
Fix: input-validation ordering in the CreateFunction handler for Image-package requests (length/pattern validation, then role assumability, then image resolution).
Traces: lambda.image-config-working-directory-length-limit-rejected

=== Cause 6 of 8: CreateFunction with PackageType Image and Code.ZipFile is refused with the emulator's own sentence ===
AWS: a CreateFunction carrying `PackageType: Image` whose Code names a `ZipFile` (and no ImageUri) is refused `InvalidParameterValueException` with the fixed message `ImageUri is required.` and creates nothing — a subsequent GetFunction on that name answers ResourceNotFoundException.
Emulator: `InvalidParameterValueException` with `Please don't provide ZipFile when creating a function with packageType Image.` — the code is right, the message is the emulator's own wording (the previous `Please provide ImageUri when creating a function with packageType Image.` was reworded by the earlier fix but still does not match).
Why: clients and CDK/SAM-style tools that branch on the refusal text to decide whether to re-send with an ImageUri see an unrecognised sentence.
Fix: the Image-package refusal table in the CreateFunction handler's validation.
Traces: lambda.image-package-type-with-zip-code-rejected

=== Cause 7 of 8: the weighted-alias dead-letter-queue refusal is now raised, but with the wrong message ===
AWS: CreateAlias/UpdateAlias whose `RoutingConfig.AdditionalVersionWeights` spans two versions with different `DeadLetterConfig` targets — or a queue on one side and none on the other — is refused HTTP 400 `InvalidParameterValueException` with the fixed message `Specified versions must be configured with the same DLQ target`, and the alias is not created (GetAlias answers 404 ResourceNotFoundException) / the existing alias keeps its FunctionVersion and weights. Smithy: `AliasRoutingConfiguration.AdditionalVersionWeights`; CreateAlias/UpdateAlias both model InvalidParameterValueException at httpError 400.
Emulator: the refusal is now produced with the right code and status but the message is `Specified versions must be associated with the same dead letter queue configuration` — the emulator's own wording, not AWS's.
Why: traffic-shifting tooling that matches on the refusal text to explain the failure to an operator does not recognise it, and the message is the only part of the response that names the rule.
Fix: the CreateAlias/UpdateAlias routing-config validation message.
Traces: lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected; lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected; lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected

=== Cause 8 of 8: CreateFunctionUrlConfig still publishes a path-based FunctionUrl ===
AWS: CreateFunctionUrlConfig (`POST /2021-10-31/functions/{FunctionName}/url`, success 201) returns a required `FunctionUrl` of the form `https://<url-id>.lambda-url.<region>.on.aws/` — scheme `https`, path exactly `/`, no query (Smithy: FunctionUrl is required, @length 40..100). The host is the URL id, so a handler reached through it sees that name in the Host header.
Emulator: `https://127.0.0.1:<port>/_aws/lambda-url/<32-hex>/` — the url id is pushed into the PATH, so the published address has a non-`/` path. (The port and host are per-run values and are not the requirement; the FORM is.)
Why: a client that parses FunctionUrl to derive the url id, builds a SigV4 canonical request over it, or sends a request whose path must reach the handler as `rawPath: "/"` gets a different path and a different signing scope than AWS produces.
Fix: function-URL address minting in the CreateFunctionUrlConfig handler and the matching front-door route. The open issue 20261222T114024Z-cloudfront-lambda-logs-createfunctionurlconfig-publishes-a-path-style.md names the same shape under a different service heading and does not carry this check; the resolved 20261217T032104Z-cloudfront-lambda-logs-createfunctionurlconfig-returns-a-path-based.md and 20261221T204112Z-lambda-reopens-createfunctionurlconfig-again-publishes-functionurl-on-an.md did not leave this check passing.
Traces: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin

## Evidence
All quoted lines are from this replay of simparity-behavioral-aws-v1; none of these 13 checks was marked ALREADY FILED or OWNED.

Cause 1 — AssertionError: a 52428801-byte ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes'); AssertionError: a 56 MiB inline zip answered '413' HTTP 413: ''; AssertionError: a 52428801-byte layer ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes'); AssertionError: oversized CreateFunction answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes').

Cause 2 — AssertionError: InvokeAsync of 262145 bytes answered ('RequestEntityTooLargeException', 'Request must be smaller than 262144 bytes for the InvokeAsync operation'). Expected ('RequestEntityTooLargeException', '262145 byte payload is too large for the Event invocation type (limit 262144 bytes)').

Cause 3 — botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteFunction operation: Function not found: arn:aws:lambda:us-west-2:<account>:function:<name>:1. Expected StatusCode 204 for the version delete and 204 again for the repeat delete.

Cause 4 — AssertionError: the update was accepted, answering ['Architectures', 'CodeSha256', 'CodeSize', 'Description', 'EphemeralStorage', 'FunctionArn', 'FunctionName', 'Handler', 'LastModified', 'LastUpdateStatus', ... 'Version']. Expected ('InvalidParameterValueException', 'Could not unzip uploaded file. Please check your file, then try to upload again.') with LastModified and CodeSha256 unchanged.

Cause 5 — AssertionError: unexpected message 'Source image <account>.dkr.ecr.us-west-2.amazonaws.com/sim2real-nonexistent@sha256:<64 zeroes> does not exist. Provide a valid source image.' Expected ('InvalidParameterValueException', 'The role defined for the function cannot be assumed by Lambda.') for the 1000-character WorkingDirectory.

Cause 6 — AssertionError: Image package with zip code gave ('InvalidParameterValueException', "Please don't provide ZipFile when creating a function with packageType Image."). Expected ('InvalidParameterValueException', 'ImageUri is required.').

Cause 7 — AssertionError: CreateAlias over 1 and 3 gave ('InvalidParameterValueException', 400, 'Specified versions must be associated with the same dead letter queue configuration'); AssertionError: repointing 'prod' from 1 to 3 beside 2 gave the same triple; AssertionError: routing 1 (dead-letter queue) with 3 (none) gave the same triple. Expected ('InvalidParameterValueException', 400, 'Specified versions must be configured with the same DLQ target') in all three.

Cause 8 — AssertionError: FunctionUrl has an unexpected form: 'https://127.0.0.1:41813/_aws/lambda-url/ede17aa26d5d47cc9ea0f57b58fcbbc5/'. Expected (scheme, path, query) == ('https', '/', '').

Fixed vs variable, for every cause above: the HTTP status, the error code and the FIXED text of each message are the requirement. The byte counts, limits, member paths, ARNs, function/alias/version names, image URIs, url ids, hosts, ports and timestamps that appear in these lines are values taken from the request or from service state and merely fill the template — they are not part of it.

## Steps to Reproduce
Replay the behavioral suite and re-run exactly the check ids listed in trace_ids (13 checks, 8 causes).

Manually, per cause:
1. CreateFunction and PublishLayerVersion with an inline ZipFile one byte past the zipped-size ceiling (52428801 bytes), and CreateFunction with a ~56 MiB inline zip — AWS answers HTTP 413 with code RequestEntityTooLargeException and the quoted message; the emulator answers a bare 413 with no code and no message.
2. InvokeAsync with InvokeArgs of 262145 bytes — AWS: RequestEntityTooLargeException '<N> byte payload is too large for the Event invocation type (limit 262144 bytes)'.
3. CreateFunction with Publish=true, then DeleteFunction(FunctionName=<name>, Qualifier='1') — AWS: StatusCode 204; GetFunction/Invoke on ':1' then answer ResourceNotFoundException 'Function not found: <arn>:1'; a second DeleteFunction of the same version answers 204 again; the /aws/lambda/<name> log group and its events survive the delete.
4. Create a zip-packaged function, invoke it, then UpdateFunctionCode(FunctionName=<name>, ZipFile=<bytes that are not a zip>) — AWS: InvalidParameterValueException 'Could not unzip uploaded file. Please check your file, then try to upload again.', and GetFunctionConfiguration still reports the previous LastModified and CodeSha256.
5. CreateFunction with PackageType=Image, Code={'ImageUri': <nonexistent ECR digest ref>}, Role=<nonexistent role arn>, ImageConfig={'WorkingDirectory': '/' + 'a'*1000} — AWS: ValidationException naming imageConfig.workingDirectory; the same call with '/' + 'a'*999 — AWS: InvalidParameterValueException 'The role defined for the function cannot be assumed by Lambda.'
6. CreateFunction with PackageType=Image and Code={'ZipFile': <zip bytes>} and no Runtime/Handler — AWS: InvalidParameterValueException 'ImageUri is required.', and GetFunction on that name then answers ResourceNotFoundException.
7. Publish two versions of one function with different DeadLetterConfig targets (and a third with none), then CreateAlias / UpdateAlias with RoutingConfig.AdditionalVersionWeights spanning them — AWS: 400 InvalidParameterValueException 'Specified versions must be configured with the same DLQ target'; GetAlias shows the alias absent or unchanged.
8. CreateFunctionUrlConfig(FunctionName=<name>, AuthType='AWS_IAM') and read FunctionUrl — AWS: 'https://<url-id>.lambda-url.<region>.on.aws/', i.e. scheme https, path '/', no query.
