Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges glue-import-labels-path-checked-before-transform-lookup create-session-id-and-description-length-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ac6c9e8a-25.ErrorMessage
Issue-Key: glue|StartImportLabelsTaskRun|4xx->4xx|$.Message
Issue-Key: glue|CreateSession|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# Glue rewrites not-found and invalid-path refusals and orders CreateSession checks wrongly

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
Three net-new causes where the emulator serves the right status but its own prose, or runs its validations in the wrong order so the wrong (correctly-worded) refusal comes out.

Cause 1 of 3: BatchDeleteConnection reports missing connections with emulator-authored ErrorMessage text.
AWS: Smithy -- BatchDeleteConnection returns Succeeded (NameStringList) and Errors (ErrorByName, a map of connection name -> ErrorDetail); the operation itself models only InternalServiceException and OperationTimeoutException, so a connection that does not exist is reported per-name inside the 200 body, not as a top-level error. Recorded behavior for the text: each absent name maps to an ErrorDetail whose ErrorMessage is "Connection not found <connectionName>" -- fixed text "Connection not found " followed by the connection name taken verbatim from the request's ConnectionNameList.
Emulator: HTTP 200 (correct) but every ErrorMessage reads "Connection with name <connectionName> in account <accountId> is not found" -- different fixed text, and it leaks the account id, which AWS does not include here.
Why: a client that matches on the recorded message (or simply displays it) shows text no AWS account ever produces, and anything keyed on the "Connection not found " prefix fails to classify the per-name error.
Fix: the BatchDeleteConnection handler's per-name error construction in the glue service crate -- emit Glue's ErrorDetail message form.
Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2.

Cause 2 of 3: StartImportLabelsTaskRun rewrites the invalid-S3-URI refusal.
AWS: Smithy -- StartImportLabelsTaskRun.InputS3Path is @required targeting UriString; InvalidInputException and EntityNotFoundException are modelled (both 400). Recorded behavior for the text: a path that is not an s3:// URI is refused HTTP 400 with `Message` = "Invalid S3 URI: no hostname: <inputS3Path>" -- fixed text "Invalid S3 URI: no hostname: " plus the value sent in InputS3Path. The recording also shows this check runs BEFORE the transform lookup (the step pair is named for exactly that ordering).
Emulator: HTTP 400 with `Message` = "InputS3Path <inputS3Path> is not a valid Amazon S3 path of the form s3://bucket/key" -- its own sentence.
Why: a client cannot distinguish "the URI has no bucket" from any other path problem, and anything string-matching AWS's "Invalid S3 URI" prefix misses.
Fix: InputS3Path validation in the StartImportLabelsTaskRun handler.
Traces: glue-import-labels-path-checked-before-transform-lookup#task#1 (cluster also covers #task#2).

Cause 3 of 3: CreateSession checks the Role's Glue trust before it checks GlueVersion support.
AWS: Smithy -- CreateSession.GlueVersion targets GlueVersionString (@length 1..255, @pattern ^((\\w+\\.)+\\w+|auto)$) and CreateSession models InvalidInputException (400). The recording pins HTTP 400 whose `Message` is "Glue version 2.0 is not supported." -- fixed sentence with the requested version as its only variable part -- i.e. AWS rejects the unsupported GlueVersion first, before any role-trust evaluation.
Emulator: HTTP 400 (right status) but `Message` = "Role <roleArn> should be given assume role permissions for Glue Service.\n (Service: AWSGlueJobExecutor; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)" -- it answers the role-trust complaint instead, so the version defect is never reported.
Why: a client probing which Glue versions a session supports is told its IAM role is wrong; it will go and change trust policies that were never the problem, and the unsupported version stays undiagnosed. (The per-run request id inside that string is not itself the defect -- the defect is that the wrong check won.)
Fix: ordering in the CreateSession handler's validation -- validate GlueVersion support before role-trust.
Traces: create-session-id-and-description-length-edges#task#2 (cluster also covers #task#4).

Related open issues, neither of which owns these replay keys: 20261217T130719Z-glue-refusal-messages-are-re-worded-by-the.md (same re-wording family on crawler/tag/connection paths) and 20261217T130719Z-glue-checks-entity-existence-before-name-pattern-validation.md (the same class of validation-ordering defect). All three clusters here came back with an empty owned_by.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

- glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (BatchDeleteConnection): expected 200 / actual 200; 25 value_mismatches of the form `$.Errors.<name>.ErrorMessage` -- expected 'Connection not found <name>', got 'Connection with name <name> in account 000000000000 is not found'.
- glue-import-labels-path-checked-before-transform-lookup#task#1 (StartImportLabelsTaskRun): expected 400 / actual 400; `$.Message` value_mismatch -- expected 'Invalid S3 URI: no hostname: <path>', got 'InputS3Path <path> is not a valid Amazon S3 path of the form s3://bucket/key'. affected_count 2.
- create-session-id-and-description-length-edges#task#2 (CreateSession): expected 400 / actual 400; `$.Message` value_mismatch -- expected 'Glue version 2.0 is not supported.', got 'Role <roleArn> should be given assume role permissions for Glue Service.\n (Service: AWSGlueJobExecutor; Status Code: 400; Error Code: InvalidInputException; Request ID: ...; Proxy: null)'. affected_count 2 (also #task#4).

Connection names, bucket/key paths, role ARNs, the account id and the request id above are this recording's values; the requirement is the message template and which check fires first.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchDeleteConnection naming connections that do not exist -> 200 with Errors[<name>].ErrorMessage reading 'Connection with name <name> in account <acct> is not found' instead of 'Connection not found <name>'.
3. Call glue StartImportLabelsTaskRun with InputS3Path set to a bucket/key string with no 's3://' scheme -> 400 with 'InputS3Path ... is not a valid Amazon S3 path of the form s3://bucket/key' instead of 'Invalid S3 URI: no hostname: <path>'.
4. Call glue CreateSession with GlueVersion '2.0' and a Role that is not trusted by Glue -> 400 complaining about assume-role permissions instead of 400 'Glue version 2.0 is not supported.'.
5. Equivalent replay: replay_wire_corpus and inspect glue-batch-delete-connection-list-and-catalog-id-edges#task#2, glue-import-labels-path-checked-before-transform-lookup#task#1 and create-session-id-and-description-length-edges#task#2.
