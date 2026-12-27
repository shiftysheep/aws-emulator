Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.create-role-arn-outside-role-pattern-rejected cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.create-role-arn-outside-role-pattern-rejected|run#18|AssertionError|assert message == expected, f"refusal message {message!r}, expected {expected!r}"
Issue-Key: cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied|run#13|AssertionError|assert got == want, f"moving from an absent member: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 73699b728d67ff5d0df4c76763e74f875337db6a

# cloudcontrol: 2 net-new causes — the RoleArn pattern refusal and the null-tag-Key refusal carry emulator-authored messages instead of AWS's wording

> _Note: this issue was identified against the code base at commit `73699b728d67ff5d0df4c76763e74f875337db6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource / UpdateResource

## Description
TWO net-new root causes, both in the cloudcontrol (Cloud Control API) service. Both are refusal MESSAGES: the emulator refuses with the right error code (ValidationException, HTTP 400) but the message text is its own, not AWS's, so a client matching or parsing the refusal cannot tell what failed. A fixer must close both. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 2: a RoleArn that does not match the modeled role-ARN pattern is refused with an authorization sentence instead of the input-constraint sentence.
  AWS: CreateResource.RoleArn targets RoleArn with @length 1..2048(min 20) and @pattern ^arn:.+:iam::[0-9]{12}:role/.+$ (Smithy: CreateResource input member RoleArn). A value that breaks that pattern — e.g. the same ARN with its resource section changed from role/<name> to user/<name> — is refused by input validation BEFORE any role is assumed, with ValidationException (HTTP 400; ValidationException is not in CreateResource's modeled error list, so code/status are recorded behavior only, and the emulator already uses them) and the standard AWS constraint message: "1 validation error detected: Value '<value>' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value, taken verbatim from the request's RoleArn; the member name as it appears on the wire ('roleArn'); and the pattern the model declares for that member (here arn:.+:iam::[0-9]{12}:role/.+, i.e. the modeled pattern without its ^ and $ anchors). The error count ('1 validation error detected') is the number of members that failed. Nothing is created.
  Emulator: ValidationException with the message 'Failed to perform authorization on role [<role-arn>]' — an authorization-stage sentence that names neither the member, nor the constraint, nor the pattern, and reads as if the role was looked up and denied rather than as if the input never satisfied its shape.
  Why: a client cannot distinguish a malformed RoleArn (fix the request) from a role it is not allowed to pass (fix IAM); tooling matching AWS's universal "N validation error(s) detected: Value ... at '<member>' failed to satisfy constraint: ..." shape sees an unknown message, and the member name needed to point the user at the offending field is absent.
  Fix: the cloudcontrol CreateResource (and the equivalent UpdateResource/DeleteResource/ListResources) input-validation component — validate RoleArn against the model's pattern/length up front and emit the standard constraint-violation message, ahead of any role-assumption or authorization step.
  Traces: cloudcontrol.create-role-arn-outside-role-pattern-rejected.

Cause 2 of 2: a patched model whose tag Key ends up null is refused with the generic schema-validation sentence instead of the tag handler's own sentence.
  AWS: UpdateResource applies the JSON Patch and then validates the resulting model. When a 'move' whose 'from' names an absent member leaves a tag's Key absent/null, the refusal is the tag-specific sentence: ValidationException (HTTP 400) with message "'Key' in tag must be a non-null string." The whole sentence is fixed text apart from the member name ('Key', or 'Value' for the value side), which is the tag member found to be null. This is distinct from AWS's schema-validation form ("Model validation failed (<pointer>: required key [<key>] not found)"), which AWS uses for a model whose tag item never had the key at all — AWS uses BOTH forms, selected by the failure class, and the whole document is refused with none of its later operations applied. Smithy: UpdateResource.PatchDocument is required, @length 1..262144; ValidationException is not modeled on UpdateResource, so code/status here are recorded behavior only (and already match).
  Emulator: ValidationException with 'Model validation failed (#/Tags/1/Key: expected type: String, found: Null)' — the JSON-schema type-mismatch form, carrying a JSON pointer and a type expectation AWS does not report for this case.
  Why: a client that keys recovery on the tag refusal (retry with a Key supplied) cannot match AWS's sentence; and because the emulator now answers the model-validation form for every tag defect, the two failure classes AWS distinguishes collapse into one and the message no longer identifies a null tag Key as such.
  Note: the fixed issue 20261223T032653Z-cloudcontrol-5-net-new-causes-schema-handler-refusal.md asked (its Cause 1) for the model-validation form where a tag item is MISSING a required key; that fix appears to have been applied to all tag defects, so this case — a tag Key present but null after a patch — now gets the model-validation form where AWS gives the "'Key' in tag must be a non-null string." form. This is a net-new cause, not a reopening: the call is correctly refused with the correct code, only the message class is wrong.
  Fix: the cloudcontrol UpdateResource post-patch model-validation component — select the refusal message by failure class (null tag Key/Value => the tag sentence; a required key absent from the model => the model-validation pointer sentence) rather than emitting one form for all tag defects.
  Traces: cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied.

Related open issue that does NOT cover these two (the suite marked neither failure ALREADY FILED nor OWNED): 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are.md covers refusals that are not MADE at all; here the refusals are made, with the wrong text.

## Evidence
Suite simparity-behavioral-aws-v1: 249/277 passed. These are the two cloudcontrol failures the report marked neither ALREADY FILED nor OWNED. Account ids, generated resource names and request tokens below are per-run fill-ins, not requirements.

Cause 1 — [mismatch] cloudcontrol.create-role-arn-outside-role-pattern-rejected
  Request: CreateResource(TypeName='AWS::Logs::LogGroup', DesiredState='{"LogGroupName":"<group>","RetentionInDays":1}', RoleArn='arn:aws:iam::<account>:user/<name>')  (the created role's ARN with ':role/' replaced by ':user/', so only the pattern is broken)
  Expected code/message: ValidationException / "1 validation error detected: Value 'arn:aws:iam::000000000000:user/sim2real-behav-ccrole-99998c3a7b2d' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+"
  Actual code/message:   ValidationException / 'Failed to perform authorization on role [arn:aws:iam::000000000000:user/sim2real-behav-ccrole-99998c3a7b2d]'
  Assertion: "refusal message 'Failed to perform authorization on role [...]', expected \"1 validation error detected: Value '...' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+\"" (check line 166). The error CODE already matches; only the message diverges.

Cause 2 — [mismatch] cloudcontrol.patch-move-from-absent-path-rejected-and-nothing-applied
  Setup: CreateResource(TypeName='AWS::Logs::LogGroup', DesiredState='{"LogGroupName":"<group>","RetentionInDays":1,"Tags":[{"Key":"sim2real","Value":"<check>"},{"Key":"stage","Value":"blue"}]}') -> SUCCESS.
  Request: UpdateResource(TypeName='AWS::Logs::LogGroup', Identifier='<group>', PatchDocument='[{"op":"move","from":"/Tags/1/Owner","path":"/Tags/1/Key"},{"op":"add","path":"/Tags/1/Value","value":"moved"},{"op":"replace","path":"/RetentionInDays","value":3}]')
  Expected: ('ValidationException', "'Key' in tag must be a non-null string.")
  Actual:   ('ValidationException', 'Model validation failed (#/Tags/1/Key: expected type: String, found: Null)')
  Assertion: "moving from an absent member: expected ('ValidationException', \"'Key' in tag must be a non-null string.\"), got ('ValidationException', 'Model validation failed (#/Tags/1/Key: expected type: String, found: Null)')" (check line 113). The refusal itself and its code are correct; the check's later assertions (nothing applied, and the legal neighbour document succeeding) were never reached.

## Steps to Reproduce
Boot the emulator; cc = client('cloudcontrol'), iam = client('iam'), logs = client('logs').

Cause 1:
1. iam.create_role(RoleName=R, AssumeRolePolicyDocument=<trust cloudformation.amazonaws.com>) and note Role.Arn (arn:aws:iam::<account>:role/R).
2. cc.create_resource(TypeName='AWS::Logs::LogGroup', DesiredState='{"LogGroupName":"G","RetentionInDays":1}', RoleArn=<that ARN with ':role/R' replaced by ':user/R'>, ClientToken=<uuid>).
3. Read Error.Code/Error.Message: expect ValidationException with "1 validation error detected: Value '<the submitted user ARN>' at 'roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:.+:iam::[0-9]{12}:role/.+"; observed ValidationException 'Failed to perform authorization on role [<the submitted user ARN>]'. Also confirm no log group named G exists afterwards.

Cause 2:
1. cc.create_resource(TypeName='AWS::Logs::LogGroup', DesiredState='{"LogGroupName":"G2","RetentionInDays":1,"Tags":[{"Key":"sim2real","Value":"v"},{"Key":"stage","Value":"blue"}]}') and poll GetResourceRequestStatus to SUCCESS.
2. cc.update_resource(TypeName='AWS::Logs::LogGroup', Identifier='G2', PatchDocument='[{"op":"move","from":"/Tags/1/Owner","path":"/Tags/1/Key"},{"op":"add","path":"/Tags/1/Value","value":"moved"},{"op":"replace","path":"/RetentionInDays","value":3}]').
3. Read Error.Code/Error.Message: expect ValidationException with "'Key' in tag must be a non-null string."; observed 'Model validation failed (#/Tags/1/Key: expected type: String, found: Null)'. Then GetResource G2 and confirm the tags and RetentionInDays are unchanged, and that the same document with 'from':'/Tags/1/Value' is accepted and reaches SUCCESS.

Or replay the two checks named in trace_ids with the behavioral suite.
