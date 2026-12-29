Issue-Source: trace-sweep-divergence
Issue-Trace: glue-user-defined-function-database-scope-and-not-found
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-user-defined-function-database-scope-and-not-found
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-9e23a2b1"].FunctionType
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-9e23a2b1"].GovernanceMode
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429

# glue GetUserDefinedFunctions omits FunctionType and GovernanceMode from each function

> _Note: this issue was identified against the code base at commit `1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUserDefinedFunctions

## Description
Cause 1 of 1: GetUserDefinedFunctions returns each stored function without the FunctionType and GovernanceMode members (fixture glue-user-defined-function-database-scope-and-not-found, step task#5).
AWS: Smithy: glue#UserDefinedFunction.FunctionType targets the FunctionType enum ('The type of the function.') and glue#UserDefinedFunction.GovernanceMode targets the GovernanceMode enum ('How access to the function is governed. IAM_ONLY means access is controlled by IAM permissions only. LAKE_FORMATION means Lake Formation permissions ... also control who can run, describe, update, and delete the function.'). The recording shows AWS populating both on every entry of GetUserDefinedFunctions.UserDefinedFunctions - FunctionType 'RegularFunction' and GovernanceMode 'IAM_ONLY' for a function created without Lake Formation governance - even though CreateUserDefinedFunction did not supply them, i.e. the service defaults them when it stores the function.
Emulator: both members are absent from every element of $.UserDefinedFunctions; the rest of the entry (FunctionName, DatabaseName, ClassName, OwnerName, OwnerType, CreateTime, ResourceUris) matches.
Why: a client that switches on FunctionType, or that checks GovernanceMode to decide whether Lake Formation EXECUTE/DESCRIBE/ALTER/DROP permissions apply (and whether to expect ArtifactLocation, which Glue returns only for LAKE_FORMATION functions), sees null and either crashes on the missing enum or silently treats a governed function as IAM-only.
Fix: the glue user-defined-function state record and the GetUserDefinedFunctions / GetUserDefinedFunction read path that projects it - the fields must be defaulted at create time (FunctionType 'RegularFunction', GovernanceMode 'IAM_ONLY' absent Lake Formation registration) and serialized on read.
Traces: glue-user-defined-function-database-scope-and-not-found#task#5.

## Evidence
Expected status 200, actual status 200. Replay detail: '$.UserDefinedFunctions[FunctionName="<fn>"].FunctionType: missing (expected 'RegularFunction', got None)' and '$.UserDefinedFunctions[FunctionName="<fn>"].GovernanceMode: missing (expected 'IAM_ONLY', got None)'. The function name in the recording is a per-run generated value; the requirement is that both members are present on every returned function, not those literal names.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-user-defined-function-database-scope-and-not-found. 2. The fixture creates a user-defined function in a database and then, at step task#5, calls AWSGlue.GetUserDefinedFunctions scoped to that database. 3. The response is 200 but each element of UserDefinedFunctions lacks FunctionType and GovernanceMode.
