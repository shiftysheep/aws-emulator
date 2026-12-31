Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.update-function-code-unzippable-package-rejected-last-modified-holds-until-accepted-update|_refusal#20|AssertionError|raise AssertionError(f"the update was accepted, answering {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# lambda: UpdateFunctionCode still accepts inline bytes that are not a readable .zip archive, and LastModified moves

> _Note: this cause was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 4 of 8 of `20261226T192230Z-lambda-reopens-lambda-control-plane-8-causes-still-diverge.md`. Causes 2, 3, 6 and 7 of that issue are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its check is not recorded as working. Its `Issue-Key` and its `Issue-Trace-Id` moved with it._

## Operation
UpdateFunctionCode

## Description
AWS: Lambda UNZIPS what a deployment stores, so inline bytes that are no readable .zip directory
are no deployment package at all. `UpdateFunctionCode` with such a `ZipFile` is refused
`InvalidParameterValueException` (httpError 400 per the model) with the fixed message
`Could not unzip uploaded file. Please check your file, then try to upload again.`, and the
function's `LastModified` and `CodeSha256` hold at their previous values until an accepted
update.

Emulator: the call returns 200 and the whole `FunctionConfiguration`, so the corrupt bytes are
stored and `LastModified` moves.

Where it is: `crate::state::resolve_package_code`
(`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/package_code.rs`) checks the
inline bytes against the unzipped ceiling but never that they are an archive, while the
S3-sourced path right beside it does (`crate::state::s3_source::s3_package_bytes`, whose
`is_a_readable_archive` answers `COULD_NOT_UNZIP_MESSAGE` — the same sentence, already in this
crate). Adding that one check to `PackageMembers::zip_file` covers `CreateFunction`,
`UpdateFunctionCode` and `PublishLayerVersion` at once. The zipped-SIZE ceiling has since moved
out of `resolve_package_code` into `crate::state::direct_upload_size_refusal`, so the archive
check is the only reading left to add there.

What makes it more than one line is unchanged, and is the reason this cause is re-filed rather
than bundled: roughly fifty suites of this crate create and update functions with arbitrary
non-archive bytes and assert those calls succeed — `package_bytes(n)` in
`tests/all/function_lifecycle.rs` and a dozen other suites' own copies of it, down to lengths no
readable archive can have (the smallest readable zip is 22 bytes), plus four suites passing
`"ZipFile": ""`. Landing the check means migrating that fixture — a helper that yields a real
archive of the requested length, and new lengths for the call sites below the floor — in the same
change.

The same one check, in the same place, is what the already-filed
`20261128T180100Z-lambda-updatefunctioncode-accepts-a-corrupt-deployment-package.md` needs (it
scopes the fixture migration and carries two further recorded checks:
`lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing` and
`lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted`). That issue does not carry
THIS check, which is why this record exists; whoever lands the migration closes both.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout:

```
AssertionError: the update was accepted, answering ['Architectures', 'CodeSha256', 'CodeSize', 'Description', 'EphemeralStorage', 'FunctionArn', 'FunctionName', 'Handler', 'LastModified', 'LastUpdateStatus', 'LastUpdateStatusReason', 'LastUpdateStatusReasonCode', 'LoggingConfig', 'MemorySize', 'PackageType', ... 'Version']
```

Expected `('InvalidParameterValueException', 'Could not unzip uploaded file. Please check your
file, then try to upload again.')` with `LastModified` and `CodeSha256` unchanged.

## Steps to Reproduce
1. Create a zip-packaged function and invoke it.
2. `UpdateFunctionCode(FunctionName=<name>, ZipFile=<bytes that are not a zip>)` — AWS:
   `InvalidParameterValueException` with the quoted message.
3. `GetFunctionConfiguration` still reports the previous `LastModified` and `CodeSha256`.
