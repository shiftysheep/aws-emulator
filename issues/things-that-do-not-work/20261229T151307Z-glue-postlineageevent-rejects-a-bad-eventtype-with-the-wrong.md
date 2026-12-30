Issue-Source: trace-sweep-divergence
Issue-Trace: glue-lineage-run-event-builds-dataset-graph
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-lineage-run-event-builds-dataset-graph glue-user-defined-function-database-scope-and-not-found
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|PostLineageEvent|4xx->4xx|$.Message
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-70c55462"].FunctionType
Issue-Key: glue|GetUserDefinedFunctions|2xx->2xx|$.UserDefinedFunctions[FunctionName="sim2real-probe-glue-udf-fn-70c55462"].GovernanceMode
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# PostLineageEvent rejects a bad eventType with the wrong message and GetUserDefinedFunctions drops two function fields

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostLineageEvent

## Description
Two net-new Glue divergences where the emulator answers with the right HTTP status but a body that is not AWS's: one validation message is a generic catch-all instead of the specific enumeration AWS returns, and one read path omits two modelled members of the entity it returns.

Cause 1 of 2: PostLineageEvent reports an invalid eventType with a generic message (fixture glue-lineage-run-event-builds-dataset-graph, step task#8).
AWS: Smithy: PostLineageEvent.Event is a @required @sensitive LineageEvent string (length 0-300000) and the operation models InvalidInputException (client error, HTTP 400). The model does not enumerate the OpenLineage eventType values, so recorded behavior only: when the posted event carries an eventType outside the allowed set, AWS answers HTTP 400 InvalidInputException with the message 'Invalid eventType; must be one of START, RUNNING, COMPLETE, ABORT, FAIL, OTHER'. Fixed text: 'Invalid eventType; must be one of ' followed by the allowed-value list AWS supports for that field; there are no request- or state-derived substitutions in this message.
Emulator: answers HTTP 400 (status matches) but with Message 'Event contains invalid or missing required fields' - the generic message the handler uses for every structural problem with the event document, so the offending field is not named and the legal values are not listed.
Why: a client that parses or surfaces the message cannot tell which field of the lineage event was rejected or what to send instead; retry/repair logic keyed on the eventType enumeration never fires, and the error looks like a malformed payload rather than a bad enum value.
Fix: PostLineageEvent's request validation - validate eventType against the allowed set as its own check and emit its specific InvalidInputException message, rather than collapsing every event-document problem into one generic message.
Traces: glue-lineage-run-event-builds-dataset-graph#task#8.

Cause 2 of 2: GetUserDefinedFunctions omits FunctionType and GovernanceMode from each returned function (fixture glue-user-defined-function-database-scope-and-not-found, step task#5).
AWS: Smithy: GetUserDefinedFunctions returns UserDefinedFunctions: UserDefinedFunctionList of UserDefinedFunction, whose members include FunctionType (enum FunctionType) and GovernanceMode (enum GovernanceMode: IAM_ONLY means access is controlled by IAM permissions only, LAKE_FORMATION means Lake Formation permissions also apply). AWS populates both on every listed function; the recorded response carries FunctionType 'RegularFunction' and GovernanceMode 'IAM_ONLY' for the function created earlier in the fixture.
Emulator: returns HTTP 200 with the function present but both FunctionType and GovernanceMode absent from the UserDefinedFunction entry. Note the open issue 20261228T182657Z-glue-getuserdefinedfunctions-omits-functiontype-and-governancemode-from-each.md describes the same omission but carries no replay key, so this step is not gated by it.
Why: a client cannot tell whether a listed UDF is a regular function, an aggregate or a stored procedure, and cannot tell whether Lake Formation permissions govern it - so permission and execution decisions made from the listing are wrong, and the ArtifactLocation that Glue returns only for LAKE_FORMATION functions can never be interpreted.
Fix: the GetUserDefinedFunctions serializer / the user-defined-function state record - carry FunctionType and GovernanceMode on the stored function (defaulting GovernanceMode to IAM_ONLY as AWS does) and emit both when listing.
Traces: glue-user-defined-function-database-scope-and-not-found#task#5.

## Evidence
Cause 1 - PostLineageEvent, fixture glue-lineage-run-event-builds-dataset-graph step task#8: expected status 400, actual status 400; $.Message expected 'Invalid eventType; must be one of START, RUNNING, COMPLETE, ABORT, FAIL, OTHER', got 'Event contains invalid or missing required fields'.

Cause 2 - GetUserDefinedFunctions, fixture glue-user-defined-function-database-scope-and-not-found step task#5: expected status 200, actual status 200; $.UserDefinedFunctions[FunctionName="<the function created by the fixture>"].FunctionType expected 'RegularFunction', got None (member absent); $.UserDefinedFunctions[FunctionName="<the function created by the fixture>"].GovernanceMode expected 'IAM_ONLY', got None (member absent). The FunctionName in the recorded key is the per-run generated name and is not part of the requirement; the missing members are.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture glue-lineage-run-event-builds-dataset-graph up to step task#8, which POSTs a lineage event whose eventType is outside START/RUNNING/COMPLETE/ABORT/FAIL/OTHER. The call returns 400, but compare $.Message against the recorded InvalidInputException message.
3. Cause 2: replay fixture glue-user-defined-function-database-scope-and-not-found up to step task#5 (CreateUserDefinedFunction followed by GetUserDefinedFunctions scoped to the database). Inspect the returned UserDefinedFunctions entry: FunctionType and GovernanceMode are missing from the 200 response.
