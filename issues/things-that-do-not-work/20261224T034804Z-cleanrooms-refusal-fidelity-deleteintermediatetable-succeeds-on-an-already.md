Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.intermediate-table-delete-removes-it-from-membership cleanrooms.start-analysis-log-export-without-export-ability-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.intermediate-table-delete-removes-it-from-membership|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: cleanrooms.start-analysis-log-export-without-export-ability-rejected|run#27|AssertionError|assert (code, _ANY_ID.sub("<id>", message)) == (
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: d0f4e7aa9064921e7fcffa21e0d2e3efcf84ef23

# cleanrooms refusal fidelity: DeleteIntermediateTable succeeds on an already-removed table, and StartAnalysisLogExport refuses a membership lacking CAN_EXPORT_QUERY_ANALYSIS_LOG with a generic IAM message (2 causes)

> _Note: this issue was identified against the code base at commit `d0f4e7aa9064921e7fcffa21e0d2e3efcf84ef23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteIntermediateTable

## Description
Two distinct root causes in the cleanrooms emulator, both about how an operation refuses a call. Each cause is numbered below with its own failing check id; all of them must be closed before this issue is submitted.

Cause 1 of 2: DeleteIntermediateTable returns success for a table that is no longer there, instead of refusing it with ResourceNotFoundException.
  AWS: Smithy (com.amazonaws.cleanrooms#DeleteIntermediateTable) binds DELETE /memberships/{membershipIdentifier}/intermediateTables/{intermediateTableIdentifier}, success 204, and models ResourceNotFoundException (HTTP 404). The operation also carries @idempotent and the model prose says "The delete is idempotent", but @idempotent is a retry-safety trait about repeating the SAME effect, not a promise that an identifier naming nothing is accepted. Recorded behavior: after a table has been deleted, a second DeleteIntermediateTable naming the same identifier is refused with HTTP 404 ResourceNotFoundException and exactly the message GetIntermediateTable gives for that table — fixed text "The intermediate table: " + <intermediateTableIdentifier from the request> + " does not exist for membership: " + <membershipIdentifier from the request> + ". Confirm the intermediate table exists and try again." (only the two ids are variable; the rest is fixed text).
  Emulator: the second delete answers HTTP 204 with an empty body. services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/delete_intermediate_table.rs deliberately looks the table up, and when it finds nothing it simply skips the removal and returns Ok(DeleteIntermediateTableOutput {}) — no refusal is ever produced for a table that is already gone. The emulator DOES produce the correct 404 message on GetIntermediateTable for the same identifier, so only the delete path diverges.
  Why: a client that uses the delete's own answer to distinguish "I removed it" from "it was already gone" (reconciliation loops, CloudFormation-style delete handlers, teardown code that counts removals, and tests that assert a removed resource is unreachable by every verb) sees the emulator report that a nonexistent table was deleted. Error-handling branches keyed on ResourceNotFoundException are never taken against the emulator and are therefore untested, and a typo'd or stale table identifier is silently accepted instead of reported.
  Fix: the DeleteIntermediateTable handler — after the membership and ability checks, when intermediate_table_in(..) resolves to None, return ResourceNotFoundException (404) built with the same not-found message helper GetIntermediateTable uses, rather than falling through to Ok.
  Traces: cleanrooms.intermediate-table-delete-removes-it-from-membership (the check's earlier assertions — 204 on the first delete, the 404 on Get, and the sibling table surviving in List — all pass; only the second delete diverges).

Cause 2 of 2: StartAnalysisLogExport's member-ability refusal carries a generic IAM "not authorized to perform" message instead of AWS's ability-specific text.
  AWS: Smithy models AccessDeniedException (HTTP 403) for StartAnalysisLogExport, and the operation requires the membership to hold the CAN_EXPORT_QUERY_ANALYSIS_LOG member ability. Recorded behavior: a membership created with only CAN_QUERY/CAN_RECEIVE_RESULTS is refused with code AccessDeniedException and the message "Membership '<membershipId>' in collaboration '<collaborationId>' does not have permission to request query analysis logs. Please add the CAN_EXPORT_QUERY_ANALYSIS_LOG member ability and try again." Fixed text: "Membership '", "' in collaboration '", "' does not have permission to request query analysis logs. Please add the CAN_EXPORT_QUERY_ANALYSIS_LOG member ability and try again." Variable parts: the membership id from the request's membershipIdentifier path label and the id of the collaboration that membership joined, both read from emulator state. The refusal must name the refused membership's id.
  Emulator: the ability gate fires with the right code, but worded through the service's shared authorization_denied_message helper, so the client receives "User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: cleanrooms:StartAnalysisLogExport on resource: arn:aws:cleanrooms:<region>:<account>:membership/<membershipId>". That is the IAM-policy denial template, not the member-ability denial; it names no collaboration and does not mention CAN_EXPORT_QUERY_ANALYSIS_LOG at all. See start_analysis_log_export.rs, the `if !can_export` branch, which explicitly chooses the shared helper.
  Why: the two denials mean different remedies — an IAM denial is fixed by editing an IAM policy, a member-ability denial is fixed by the collaboration creator adding CAN_EXPORT_QUERY_ANALYSIS_LOG to the member. A client or operator reading the emulator's message is sent to fix the wrong thing, and tooling that matches on the message text (or scrapes the required ability out of it) cannot classify the failure. It also reports a principal ARN that has nothing to do with the decision actually taken.
  Fix: the StartAnalysisLogExport handler's member-ability branch — give it its own message builder in the service's message helpers (crate::state) that renders AWS's member-ability wording from the membership id and its collaboration id, instead of reusing authorization_denied_message. Any sibling operation gated on a member ability should use that same wording.
  Traces: cleanrooms.start-analysis-log-export-without-export-ability-rejected (everything before the refusal — twin collaborations, memberships with the asserted abilities, the configured table, the association, and both Spark protected queries reaching SUCCESS — passes; only the refusal's message diverges).

Neither cause is covered by an open issue: the open cleanrooms issues concern DeleteConfiguredTable, CreateIntermediateTableAnalysisRule, PopulateIntermediateTable, BatchGetSchema and ListSchemas stubs, the all-zeros account id, protected-query/protected-job response members, a privacy-budget-template ARN and BatchGetCollaborationAnalysisTemplate error codes.

## Evidence
Cause 1 — cleanrooms.intermediate-table-delete-removes-it-from-membership (verdict: mismatch):
  Expected (real AWS): the second DeleteIntermediateTable of the removed table is refused
    code    = ResourceNotFoundException
    status  = 404
    message = "The intermediate table: <table_id> does not exist for membership: <membership_id>. Confirm the intermediate table exists and try again."
  Actual (emulator): the call SUCCEEDS —
    AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 204, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
  (The same check's GetIntermediateTable on that table did return the expected 404 message, so emulator state did remove the table; only the delete verb mis-reports.)

Cause 2 — cleanrooms.start-analysis-log-export-without-export-ability-rejected (verdict: mismatch):
  Expected (real AWS), ids masked by the check:
    ('AccessDeniedException', "Membership '<id>' in collaboration '<id>' does not have permission to request query analysis logs. Please add the CAN_EXPORT_QUERY_ANALYSIS_LOG member ability and try again.")
  Actual (emulator):
    ('AccessDeniedException', 'User: arn:aws:iam::<account>:user/emulator is not authorized to perform: cleanrooms:StartAnalysisLogExport on resource: arn:aws:cleanrooms:<region>:<account>:membership/<membershipId>')
  Code matches; the message is the generic IAM-policy denial template instead of the member-ability denial, omits the collaboration id and never names CAN_EXPORT_QUERY_ANALYSIS_LOG.

## Steps to Reproduce
Cause 1 (DeleteIntermediateTable):
1. CreateCollaboration (members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], queryLogStatus=DISABLED), then CreateMembership on it.
2. CreateIntermediateTable twice under that membership (a "doomed" and a "kept" table), each with populationAnalysisConfiguration.sqlParameters.queryString.
3. DeleteIntermediateTable(membershipIdentifier, intermediateTableIdentifier=<doomed>) — observe HTTP 204 (correct).
4. GetIntermediateTable on <doomed> — observe 404 ResourceNotFoundException "The intermediate table: <doomed> does not exist for membership: <membership>. Confirm the intermediate table exists and try again." (correct).
5. Call DeleteIntermediateTable(membershipIdentifier, intermediateTableIdentifier=<doomed>) a SECOND time. AWS refuses it with the same 404 ResourceNotFoundException; the emulator answers HTTP 204.

Cause 2 (StartAnalysisLogExport):
1. CreateCollaboration with analyticsEngine=SPARK and creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS] (NO CAN_EXPORT_QUERY_ANALYSIS_LOG), then CreateMembership with a defaultResultConfiguration pointing at an S3 results bucket.
2. CreateConfiguredTable over a Glue table, add a CUSTOM analysis rule allowing ANY_QUERY, and CreateConfiguredTableAssociation for that membership.
3. StartProtectedQuery (type=SQL) on the association and wait for status SUCCESS.
4. Call StartAnalysisLogExport(membershipIdentifier=<that membership>, analysisId=<query id>, analysisType=PROTECTED_QUERY, resultConfiguration.outputConfiguration.s3={bucket, keyPrefix}).
5. Inspect the refusal's message: AWS words it "Membership '<id>' in collaboration '<id>' does not have permission to request query analysis logs. Please add the CAN_EXPORT_QUERY_ANALYSIS_LOG member ability and try again."; the emulator returns the generic IAM "User: ... is not authorized to perform: cleanrooms:StartAnalysisLogExport on resource: ...membership/<id>".
