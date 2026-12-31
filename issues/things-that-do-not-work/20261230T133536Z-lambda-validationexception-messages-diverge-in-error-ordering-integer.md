Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-alias-and-configuration-multiple-validation-errors
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-alias-and-configuration-multiple-validation-errors lambda-alias-qualifier-handler-length-and-pattern-and-ephemeral-storage lambda-create-alias-name-with-version-or-description-errors lambda-create-alias-version-name-and-description-errors lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks lambda-name-and-qualifier-length-and-pattern-validation lambda-two-member-validation-and-configuration-lower-bounds lambda-integer-members-sent-as-numeric-strings lambda-integer-members-sent-as-strings lambda-invalid-updates-right-after-valid-updates lambda-reserved-concurrency-string-value-and-unset-read lambda-layer-runtime-values-outside-the-enum lambda-publish-layer-version-compatibility-licence-and-list-filters lambda-list-layer-versions-filters-page-sizes-and-markers lambda-list-layers-filters-page-sizes-and-markers
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateAlias|4xx->4xx|$.message
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$.message
Issue-Key: lambda|PutFunctionConcurrency|4xx->4xx|$.Message
Issue-Key: lambda|PutFunctionConcurrency|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|PublishLayerVersion|4xx->4xx|$.message
Issue-Key: lambda|ListLayerVersions|4xx->4xx|$.message
Issue-Key: lambda|ListLayers|4xx->4xx|$.message
Issue-Related: 20261230T133536Z-lambda-the-5120-byte-request-body-ceiling-is.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: ValidationException messages diverge in error ordering, integer-coercion text and enum value sets

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
7 causes. The emulator's 400 ValidationException bodies carry the right error class but not AWS's text: composite messages list the member errors in the wrong order, a non-numeric value for an integer member is reported with the emulator's own parser text, and the enum-constraint messages enumerate the model's full historical value set instead of the set AWS reports.

Cause 1 of 7: CreateAlias composite validation message - error order.
AWS: Smithy: CreateAlias.Name -> Alias @pattern ^(?!^[0-9]+$)([a-zA-Z0-9-_]+)$, CreateAlias.FunctionVersion -> VersionWithLatestPublished @pattern ^(\$LATEST(\.PUBLISHED)?|[0-9]+)$; error InvalidParameterValue/ValidationException at 400. AWS emits '<n> validation errors detected: ' followed by one 'Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>' clause per failing member, joined by '; '. Fixed text is the clause template; the variable parts are the count, each offending value, each member name and each pattern. For this request the recorded order is functionName/functionVersion before name - i.e. 'functionVersion' precedes 'name'.
Emulator: emits the same clauses in the reverse order ('name' first, then 'functionVersion').
Why: clients and test suites that match the whole message (it is the only machine-usable detail Lambda returns for a composite refusal) do not match, and a user reading the message sees a different first offender than AWS reports.
Fix: CreateAlias input validation - the per-member clause order must follow AWS's member evaluation order, not the order the emulator happens to validate in.
Traces: lambda-alias-and-configuration-multiple-validation-errors#task#4 (cluster of 25 steps across lambda-alias-qualifier-handler-length-and-pattern-and-ephemeral-storage, lambda-create-alias-name-with-version-or-description-errors, lambda-create-alias-version-name-and-description-errors, lambda-name-and-qualifier-length-and-pattern-validation, lambda-two-member-validation-and-configuration-lower-bounds).

Cause 2 of 7: UpdateFunctionConfiguration composite validation message - error order.
AWS: Smithy: UpdateFunctionConfiguration.MemorySize @range min 128, EphemeralStorage.Size @range min 512. Recorded message orders 'ephemeralStorage.size' before 'memorySize'.
Emulator: orders 'memorySize' before 'ephemeralStorage.size'.
Why: as cause 1.
Fix: UpdateFunctionConfiguration input validation - clause ordering.
Traces: lambda-alias-and-configuration-multiple-validation-errors#task#10.

Cause 3 of 7: UpdateFunctionConfiguration - an integer member sent as a JSON string.
AWS: Smithy: UpdateFunctionConfiguration.Timeout/MemorySize are integers (@range 1..5400 / 128..32768). A string where an integer is modeled is refused 400 with `Message` = 'STRING_VALUE can not be converted to an Integer' - that text is fixed, with no request-derived part.
Emulator: 400 ValidationException with `Message` = 'expected number, got string'.
Why: a client matching on AWS's deserialization message does not recognize the refusal, and the emulator's text does not even say which type was expected in AWS's vocabulary.
Fix: the JSON request deserializer for integer-typed members (shared by the configuration handlers).
Traces: lambda-integer-members-sent-as-numeric-strings#task#4 (cluster of 7, also lambda-integer-members-sent-as-strings#task#4..6, lambda-invalid-updates-right-after-valid-updates#task#11).

Cause 4 of 7: PutFunctionConcurrency - an integer member sent as a JSON string.
AWS: Smithy: PutFunctionConcurrency.ReservedConcurrentExecutions required, integer @range min 0; same 'STRING_VALUE can not be converted to an Integer' refusal.
Emulator: 'expected number, got string'.
Why: as cause 3.
Fix: the same deserializer, on the concurrency handler's path.
Traces: lambda-integer-members-sent-as-numeric-strings#task#7 (cluster of 7, also lambda-integer-members-sent-as-strings#task#7..9, lambda-reserved-concurrency-string-value-and-unset-read#task#4).

Cause 5 of 7: PublishLayerVersion - the CompatibleRuntimes enum set quoted in the refusal.
AWS: Smithy: PublishLayerVersion.CompatibleRuntimes -> list of Runtime (enum). The refusal is '1 validation error detected: Value '[<value>]' at 'compatibleRuntimes' failed to satisfy constraint: Member must satisfy enum value set: [<set>]'. The fixed text is that clause; the variable parts are the offending value and the value set, and the set AWS reports for this member is only the runtimes still accepted for layer publication (nodejs16.x and newer, python3.8+, java8.al2+, dotnet6+, ruby3.2+, provided.al2/al2023) - not every value the enum has ever held.
Emulator: lists the whole historical Runtime enum, including retired values (nodejs, nodejs4.3, nodejs6.10, nodejs8.10, nodejs10.x, nodejs12.x, nodejs14.x, java8, python2.7, python3.6, python3.7, dotnetcore1.0..3.1, go1.x, ruby2.5, ruby2.7, provided, custom, nodejs4.3-edge).
Why: the message is how a caller learns which runtimes it may pass; the emulator advertises retired runtimes as acceptable, so a client that picks one from the message is refused again.
Fix: PublishLayerVersion input validation - the enum value set used to build the message must be the accepted-runtime set, not the raw model enum.
Traces: lambda-layer-runtime-values-outside-the-enum#task#3 (cluster of 4, also lambda-publish-layer-version-compatibility-licence-and-list-filters#task#6).

Cause 6 of 7: ListLayerVersions - the CompatibleRuntime enum set quoted in the refusal.
AWS: Smithy: ListLayerVersions.CompatibleRuntime -> Runtime (enum, httpQuery). Same clause with member name 'compatibleRuntime' and the same accepted-runtime set.
Emulator: lists a different and larger set that additionally contains non-Lambda values ('nasa', 'byol', 'go1.9', 'python2.7-greengrass', 'nodejs8.x', 'nodejs8.9', 'python3.4', and Greengrass runtime ARNs such as 'arn:aws:greengrass:::runtime/function/executable').
Why: as cause 5, and the Greengrass/placeholder values are not Lambda runtimes at all, so the message misdescribes the API.
Fix: ListLayerVersions input validation - same enum value-set source.
Traces: lambda-layer-runtime-values-outside-the-enum#task#6 (cluster of 5, also lambda-list-layer-versions-filters-page-sizes-and-markers#task#34, lambda-publish-layer-version-compatibility-licence-and-list-filters#task#13).

Cause 7 of 7: ListLayers - the CompatibleRuntime enum set quoted in the refusal.
AWS: same clause for ListLayers.CompatibleRuntime with the accepted-runtime set.
Emulator: the same over-broad set as cause 6.
Why: as cause 6.
Fix: ListLayers input validation.
Traces: lambda-layer-runtime-values-outside-the-enum#task#9 (cluster of 5, also lambda-list-layers-filters-page-sizes-and-markers#task#19,#task#20).

## Evidence
Cause 1: expected "2 validation errors detected: Value 'v!' at 'functionVersion' ...; Value 'bad name!' at 'name' ..."; actual the two clauses transposed.
Cause 2: expected "... Value '100' at 'ephemeralStorage.size' ...; Value '127' at 'memorySize' ..."; actual transposed.
Causes 3-4: expected 'STRING_VALUE can not be converted to an Integer'; actual 'expected number, got string' (x-amzn-errortype ValidationException).
Causes 5-7: expected enum value set of currently accepted runtimes; actual the full historical enum (causes 6-7 additionally include 'nasa', 'byol', 'go1.9', 'nodejs8.x', 'python3.4' and Greengrass runtime ARNs).

## Steps to Reproduce
Replay lambda-alias-and-configuration-multiple-validation-errors steps task#4 and task#10; lambda-integer-members-sent-as-numeric-strings steps task#4 and task#7; lambda-layer-runtime-values-outside-the-enum steps task#3, task#6 and task#9.
