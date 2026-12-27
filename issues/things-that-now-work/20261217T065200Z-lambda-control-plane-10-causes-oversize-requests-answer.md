Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected lambda.direct-zip-upload-over-request-size-limit-rejected lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update lambda.invoke-async-payload-over-256-kib-rejected lambda.delete-function-answers-no-content-and-its-log-group-outlives-it lambda.alias-repoint-to-latest-published-rejected-while-latest-runs-unpublished-code lambda.get-function-tags-follow-tag-and-untag-and-version-reads-omit-them lambda.list-functions-version-all-lists-latest-and-each-published-version lambda.event-invoke-config-s3-on-failure-without-role-grant-rejected lambda.event-invoke-config-s3-on-failure-with-put-object-but-no-list-bucket-rejected lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update lambda.image-config-working-directory-length-limit-rejected lambda.image-package-type-with-zip-code-rejected lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected|run#11|AssertionError|assert got == want, f"a {_CEILING + 1}-byte ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.direct-zip-upload-over-request-size-limit-rejected|run#11|AssertionError|assert (code, status) == ("RequestEntityTooLargeException", 413), (
Issue-Key: lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected|run#10|AssertionError|assert got == want, f"a {_CEILING + 1}-byte layer ZipFile answered {got!r}, expected {want!r}"
Issue-Key: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update|run#19|AssertionError|assert got == want, f"oversized CreateFunction answered {got!r}, expected {want!r}"
Issue-Key: lambda.invoke-async-payload-over-256-kib-rejected|run#21|AssertionError|assert got == ("RequestEntityTooLargeException",
Issue-Key: lambda|DeleteFunction|ResourceNotFoundException
Issue-Key: lambda.alias-repoint-to-latest-published-rejected-while-latest-runs-unpublished-code|run#21|AssertionError|assert got == ("ResourceNotFoundException", f"Function not found: {target}"), (
Issue-Key: lambda.get-function-tags-follow-tag-and-untag-and-version-reads-omit-them|run#16|AssertionError|assert "Tags" not in versioned, f"a version read carried Tags {versioned.get('Tags')!r}"
Issue-Key: lambda.list-functions-version-all-lists-latest-and-each-published-version|run#24|AssertionError|assert latest_arn == f"{unqualified}:$LATEST", (
Issue-Key: lambda.event-invoke-config-s3-on-failure-without-role-grant-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: lambda.event-invoke-config-s3-on-failure-with-put-object-but-no-list-bucket-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected|_failure#22|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected|_rejection#23|AssertionError|raise AssertionError(f"expected the call to be refused; it returned {result!r}")
Issue-Key: lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected|_refusal#33|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update|_refusal#20|AssertionError|raise AssertionError(f"the update was accepted, answering {sorted(result)!r}")
Issue-Key: lambda.image-config-working-directory-length-limit-rejected|expect_error#9|AssertionError|assert got_message == message, f"unexpected message {got_message!r}"
Issue-Key: lambda.image-package-type-with-zip-code-rejected|run#8|AssertionError|assert (code, message) == (
Issue-Key: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin|run#16|AssertionError|assert (parts.scheme, parts.path, parts.query) == ("https", "/", ""), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda control plane: 10 causes — oversize requests answer a bare 413, version reads carry Tags, alias/image/event-invoke validations missing

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Ten net-new causes in the Lambda control plane.

Cause 1 of 10: every oversize-request refusal is served as a bare HTTP 413 with no error code and no body.
AWS: an over-ceiling direct upload is refused with HTTP 413 and code `RequestEntityTooLargeException`; for a ZipFile past the zipped-size ceiling the message is `Zipped size must be smaller than 52428800 bytes` (fixed text; the limit is the account's CodeSizeZipped), and for a request past the request-size ceiling it is `Request must be smaller than <N> bytes for the <Operation> operation` (fixed text with the limit and the operation name as variables). InvokeAsync's oversize refusal likewise carries an AWS code/message, not emulator prose.
Emulator: `An error occurred (413) when calling the CreateFunction operation:` with an empty message — the check reads (413, '413', '') — same for PublishLayerVersion; and InvokeAsync of 262145 bytes answered ServiceQuotaExceededException with the emulator-authored text 'InvokeArgs must be smaller than 262144 bytes for InvokeAsync; use Invoke for a larger payload'.
Why: no SDK can classify the failure — `Error.Code` is the literal status and the message is empty, so retry/size-reduction logic never triggers.
Fix: the oversize/request-body guard in the Lambda front door, which must emit a modelled error instead of letting the HTTP layer answer 413. (The open issue 20261110T000000Z-lambda-oversize-createfunction-request-refused-without-an-error-code.md names this shape for a different check; it does not carry any of the four below.)
Traces: lambda.create-function-zipfile-at-direct-upload-ceiling-runs-one-byte-more-rejected; lambda.direct-zip-upload-over-request-size-limit-rejected; lambda.publish-layer-version-zipfile-at-direct-upload-ceiling-served-one-byte-more-rejected; lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update; lambda.invoke-async-payload-over-256-kib-rejected

Cause 2 of 10: DeleteFunction on a published version ARN is refused as not found.
AWS: DeleteFunction with a version-qualified ARN answers 204 No Content and the function's log group outlives it.
Emulator: ResourceNotFoundException 'Function not found: arn:aws:lambda:<region>:<account>:function:<name>:1'.
Fix: qualifier resolution in the DeleteFunction handler.
Traces: lambda.delete-function-answers-no-content-and-its-log-group-outlives-it

Cause 3 of 10: UpdateAlias repointing to $LATEST.PUBLISHED answers NotImplemented.
AWS: ResourceNotFoundException with message `Function not found: <qualified function arn>` (fixed text plus the ARN from the request).
Emulator: code 'NotImplemented' with a 111-character message.
Fix: the UpdateAlias handler's FunctionVersion resolution for the $LATEST.PUBLISHED qualifier (the Smithy pattern for a qualifier admits `$LATEST(.PUBLISHED)?`).
Traces: lambda.alias-repoint-to-latest-published-rejected-while-latest-runs-unpublished-code

Cause 4 of 10: GetFunction on a published version returns Tags.
AWS: tags belong to the unqualified function; a version read omits Tags entirely.
Emulator: a version read carried Tags {'owner': 'payments', 'stage': 'green'}.
Fix: the GetFunction response assembly for qualified reads.
Traces: lambda.get-function-tags-follow-tag-and-untag-and-version-reads-omit-them

Cause 5 of 10: ListFunctions(FunctionVersion=ALL) lists $LATEST with an unqualified ARN.
AWS: the $LATEST entry's FunctionArn is the unqualified ARN plus ':$LATEST'.
Emulator: 'arn:aws:lambda:<region>:<account>:function:<name>' with no qualifier.
Fix: ARN construction in the ListFunctions handler's ALL-versions path.
Traces: lambda.list-functions-version-all-lists-latest-and-each-published-version

Cause 6 of 10: PutFunctionEventInvokeConfig accepts an S3 OnFailure destination the execution role cannot write.
AWS: the destination is authorised at configure time — a role without s3:PutObject, and a role with s3:PutObject but no s3:ListBucket, are both refused.
Emulator: both calls returned 200 with DestinationConfig.OnFailure.Destination set.
Fix: destination authorisation in the Put/UpdateFunctionEventInvokeConfig handler.
Traces: lambda.event-invoke-config-s3-on-failure-without-role-grant-rejected; lambda.event-invoke-config-s3-on-failure-with-put-object-but-no-list-bucket-rejected

Cause 7 of 10: weighted aliases spanning versions with mismatched dead-letter queues are accepted.
AWS: an alias whose routing config spans two versions configured with different DeadLetterConfig target queues — or with a queue on one side and none on the other — is refused.
Emulator: all three calls were accepted and answered the alias with RoutingConfig.AdditionalVersionWeights set.
Fix: CreateAlias/UpdateAlias routing-config validation.
Traces: lambda.weighted-alias-create-across-two-different-dead-letter-queues-rejected; lambda.weighted-alias-repoint-primary-to-a-version-without-the-dead-letter-queue-rejected; lambda.weighted-alias-update-across-a-dead-letter-queue-and-none-rejected

Cause 8 of 10: UpdateFunctionCode accepts an unzippable package.
AWS: an unzippable ZipFile is refused and LastModified holds until an accepted update.
Emulator: the update was accepted and answered the whole configuration.
Fix: package validation in UpdateFunctionCode. (Related open issue 20261128T180100Z-lambda-updatefunctioncode-accepts-a-corrupt-deployment-package.md owns a different check and not this one.)
Traces: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update

Cause 9 of 10: Image-package validation is wrong and runs out of order.
AWS: ImageConfig.WorkingDirectory is validated against its length limit before the image is resolved, so a request at the limit proceeds to the role check and is refused with the role-cannot-be-assumed message; and PackageType Image with Code.ZipFile is refused with AWS's own (code, message) pair.
Emulator: the WorkingDirectory case was refused with 'Source image <uri> does not exist. Provide a valid source image.', and the Image+ZipFile case with InvalidParameterValueException 'Please provide ImageUri when creating a function with packageType Image.' — neither matches the recorded refusal.
Fix: CreateFunction input validation order and the Image-package refusal table.
Traces: lambda.image-config-working-directory-length-limit-rejected; lambda.image-package-type-with-zip-code-rejected

Cause 10 of 10: the published function URL is path-based.
AWS: CreateFunctionUrlConfig publishes `https://<url-id>.lambda-url.<region>.on.aws/`, so the Host header the handler sees is that name.
Emulator: 'https://127.0.0.1:<port>/_aws/lambda-url/<32-hex>/'.
Fix: function-URL address minting in the CreateFunctionUrlConfig handler and the URL front door. (The open issue 20261217T032104Z-cloudfront-lambda-logs-createfunctionurlconfig-returns-a-path-based.md names this shape under another service heading and does not carry this check.)
Traces: lambda.url-aws-iam-signed-get-passes-sec-fetch-headers-to-handler-without-origin

## Evidence
Cause 1 — AssertionError: a 52428801-byte ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes'); AssertionError: a 56 MiB inline zip answered '413' HTTP 413: ''; AssertionError: a 52428801-byte layer ZipFile answered (413, '413', ''), expected (413, 'RequestEntityTooLargeException', 'Zipped size must be smaller than 52428800 bytes'); AssertionError: InvokeAsync of 262145 bytes answered ('ServiceQuotaExceededException', 'InvokeArgs must be smaller than 262144 bytes for InvokeAsync; use Invoke for a larger payload').
Cause 2 — botocore.errorfactory.ResourceNotFoundException: ... when calling the DeleteFunction operation: Function not found: arn:aws:lambda:us-west-2:<account>:function:<name>:1.
Cause 3 — AssertionError: repointing to $LATEST.PUBLISHED was answered 'NotImplemented', message of 111 chars (expected ('ResourceNotFoundException', 'Function not found: <target>')).
Cause 4 — AssertionError: a version read carried Tags {'owner': 'payments', 'stage': 'green'}.
Cause 5 — AssertionError: $LATEST was listed with ARN 'arn:aws:lambda:us-west-2:<account>:function:<name>', expected the unqualified ARN + ':$LATEST'.
Cause 6 — AssertionError: the call was expected to be refused but returned {... 'DestinationConfig': {'OnSuccess': {}, 'OnFailure': {'Destination': 'arn:aws:s3:::<bucket>'}}} (HTTP 200), twice.
Cause 7 — AssertionError: expected a refusal, but the call succeeded: {'AliasArn': '...:<name>:live', 'FunctionVersion': '1', 'RoutingConfig': {'AdditionalVersionWeights': {'3': 0.5}}} (three checks).
Cause 8 — AssertionError: expected the call to be refused, but it succeeded: {'FunctionName': 'sim2real-behav-l8-corrupt-<id>', ...}.
Cause 9 — AssertionError: unexpected message 'Source image <uri> does not exist. Provide a valid source image.'; AssertionError: Image package with zip code gave ('InvalidParameterValueException', 'Please provide ImageUri when creating a function with packageType Image.').
Cause 10 — AssertionError: FunctionUrl has an unexpected form: 'https://127.0.0.1:42119/_aws/lambda-url/28f59997487d421389ee1c1a6668bac2/'.

## Steps to Reproduce
1. CreateFunction/PublishLayerVersion with a ZipFile one byte past 52428800; CreateFunction with a 56 MiB inline zip; InvokeAsync with 262145 bytes — AWS: 413 RequestEntityTooLargeException with the quoted message.
2. PublishVersion, then DeleteFunction with the ':1' ARN — AWS: 204.
3. UpdateAlias with FunctionVersion '$LATEST.PUBLISHED' — AWS: ResourceNotFoundException 'Function not found: <arn>'.
4. TagResource the function, then GetFunction with Qualifier=1 — AWS omits Tags.
5. ListFunctions with FunctionVersion=ALL — AWS lists $LATEST as '<arn>:$LATEST'.
6. PutFunctionEventInvokeConfig with an S3 OnFailure destination under a role lacking s3:PutObject, and under one lacking s3:ListBucket — AWS refuses both.
7. CreateAlias/UpdateAlias with AdditionalVersionWeights spanning versions with differing DeadLetterConfig — AWS refuses.
8. UpdateFunctionCode with an unzippable ZipFile — AWS refuses and LastModified is unchanged.
9. CreateFunction PackageType Image with ImageConfig.WorkingDirectory at the length limit, and with Code.ZipFile set.
10. CreateFunctionUrlConfig and read FunctionUrl — AWS: '<id>.lambda-url.<region>.on.aws'.
