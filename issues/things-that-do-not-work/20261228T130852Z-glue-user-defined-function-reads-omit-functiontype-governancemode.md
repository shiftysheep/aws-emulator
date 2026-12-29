Issue-Source: trace-sweep-divergence
Issue-Trace: glue-create-udf-rejects-database-and-catalog-id-past-255
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-create-udf-rejects-database-and-catalog-id-past-255 glue-udf-create-rejects-invalid-function-input glue-udf-delete-rejects-invalid-input glue-user-defined-function-database-scope-and-not-found glue-user-defined-function-update-and-listing-refusals glue-user-defined-function-catalog-management
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetUserDefinedFunction|2xx->2xx|$.UserDefinedFunction.FunctionType
Issue-Key: glue|GetUserDefinedFunction|2xx->2xx|$.UserDefinedFunction.GovernanceMode
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real_probe_glue_sim2real_probe_fn_98a26da8"].FunctionType
Issue-Key: glue|GetUserDefinedFunction|2xx->2xx|$.UserDefinedFunction.ResourceUris
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-0657f79e"].FunctionType
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-0657f79e"].GovernanceMode
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[*].FunctionType
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[*].GovernanceMode
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 06ae120da7c98e93090376b267e03e2fc76b0723

# glue user-defined function reads omit FunctionType GovernanceMode and ResourceUris

> _Note: this issue was identified against the code base at commit `06ae120da7c98e93090376b267e03e2fc76b0723`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUserDefinedFunction

## Description
Every read of a Glue user-defined function returns a UserDefinedFunction structure that is missing the members Glue always populates. The shared fault: the emulator's UDF state/serializer carries only the Hive-era fields (FunctionName, DatabaseName, ClassName, OwnerName, OwnerType, CreateTime, ResourceUris, CatalogId) and never emits FunctionType or GovernanceMode, and on at least one path drops ResourceUris as well. Six clusters are affected across GetUserDefinedFunction and GetUserDefinedFunctions.

AWS (all six causes): Smithy com.amazonaws.glue#UserDefinedFunction defines FunctionType (enum com.amazonaws.glue#FunctionType, values REGULAR_FUNCTION | AGGREGATE_FUNCTION | STORED_PROCEDURE, doc 'The type of the function.'), GovernanceMode (enum com.amazonaws.glue#GovernanceMode, values IAM_ONLY | LAKE_FORMATION, doc 'How access to the function is governed. IAM_ONLY means access is controlled by IAM permissions only.') and ResourceUris (list, length 0..1000). The recordings show Glue returning FunctionType and GovernanceMode on every read of a function created without them, defaulting to the regular-function type and IAM_ONLY governance, and returning ResourceUris as an empty list rather than omitting it. Status is 200 on both sides, so the requirement is the response shape. The function names, database names and CreateTime values in the recordings are per-run values and are not part of the requirement; the presence and values of FunctionType/GovernanceMode/ResourceUris are.

Cause 1 of 6: GetUserDefinedFunction after CreateUserDefinedFunction. Emulator: $.UserDefinedFunction.FunctionType and $.UserDefinedFunction.GovernanceMode are absent; AWS returns 'REGULAR_FUNCTION' and 'IAM_ONLY'. Why: a client that switches on FunctionType or checks GovernanceMode before applying Lake Formation grants sees null and either crashes on a required-enum deserialisation or treats an IAM-governed function as ungoverned. Fix: the UserDefinedFunction state record and the GetUserDefinedFunction serializer (default FunctionType to the regular-function value and GovernanceMode to IAM_ONLY when the create input omitted them). Traces: glue-create-udf-rejects-database-and-catalog-id-past-255#task#8 (cluster also covers glue-udf-create-rejects-invalid-function-input#task#6, glue-udf-delete-rejects-invalid-input#task#6, glue-user-defined-function-database-scope-and-not-found#task#4 and glue-user-defined-function-update-and-listing-refusals#task#9).

Cause 2 of 6: GetUserDefinedFunction in the catalog-management flow. Emulator: $.UserDefinedFunction.FunctionType absent, expected 'REGULAR_FUNCTION'. Why/Fix: as cause 1. Traces: glue-user-defined-function-catalog-management#task#4.

Cause 3 of 6: GetUserDefinedFunctions listing in the catalog-management flow. Emulator: the listed entry's FunctionType is absent, expected 'RegularFunction' as the recording serialises it for this member. Why: the same field is missing on the list path as on the get path, so pagination/filtering by function type cannot work. Fix: the GetUserDefinedFunctions serializer, sharing the UserDefinedFunction projection with GetUserDefinedFunction. Traces: glue-user-defined-function-catalog-management#task#5.

Cause 4 of 6: GetUserDefinedFunction after an update in the catalog-management flow. Emulator: $.UserDefinedFunction.FunctionType absent (expected 'REGULAR_FUNCTION') and $.UserDefinedFunction.ResourceUris absent (expected an empty list). Why: an update path drops a list member that AWS always returns, so a client round-tripping the structure into UpdateUserDefinedFunction loses it. Fix: the update handler must preserve ResourceUris and the serializer must emit the empty list rather than omitting the member. Traces: glue-user-defined-function-catalog-management#task#7.

Cause 5 of 6: GetUserDefinedFunctions scoped to a database. Emulator: the listed entry is missing both FunctionType (expected 'RegularFunction') and GovernanceMode (expected 'IAM_ONLY'). Why/Fix: as cause 3. Traces: glue-user-defined-function-database-scope-and-not-found#task#5.

Cause 6 of 6: GetUserDefinedFunctions after the update-and-listing flow. Emulator: $.UserDefinedFunctions[0].FunctionType (expected 'RegularFunction') and $.UserDefinedFunctions[0].GovernanceMode (expected 'IAM_ONLY') absent. Why/Fix: as cause 3. Traces: glue-user-defined-function-update-and-listing-refusals#task#11.

## Evidence
All six steps answer HTTP 200 on both sides; the response bodies are short of modelled members. Representative (cause 1, fixture glue-create-udf-rejects-database-and-catalog-id-past-255 step task#8): $.UserDefinedFunction.FunctionType missing (expected 'REGULAR_FUNCTION', got None); $.UserDefinedFunction.GovernanceMode missing (expected 'IAM_ONLY', got None). Cause 4 adds $.UserDefinedFunction.ResourceUris missing (expected [], got None). Causes 3, 5 and 6 show the same two members missing from the entries of $.UserDefinedFunctions. Smithy: com.amazonaws.glue#UserDefinedFunction.FunctionType -> FunctionType (REGULAR_FUNCTION|AGGREGATE_FUNCTION|STORED_PROCEDURE); .GovernanceMode -> GovernanceMode (IAM_ONLY|LAKE_FORMATION); .ResourceUris -> ResourceUriList (length 0..1000).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay glue-create-udf-rejects-database-and-catalog-id-past-255 step task#8; then glue-user-defined-function-catalog-management steps task#4, task#5 and task#7; then glue-user-defined-function-database-scope-and-not-found step task#5; then glue-user-defined-function-update-and-listing-refusals step task#11.
3. Each creates a UDF and reads it back with GetUserDefinedFunction / GetUserDefinedFunctions; the returned UserDefinedFunction has no FunctionType and no GovernanceMode (and no ResourceUris on the update path).
4. All six steps must pass before this issue is closed.
