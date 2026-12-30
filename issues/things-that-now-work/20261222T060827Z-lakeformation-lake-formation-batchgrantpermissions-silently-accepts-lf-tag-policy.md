Issue-Source: trace-sweep-divergence
Issue-Trace: batch-grant-lf-tag-policy-catalog-id-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-grant-lf-tag-policy-catalog-id-length
Issue-Shape-Id: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Key: lakeformation|BatchGrantPermissions|2xx->2xx|$.Failures[*]
Issue-Finder-Service: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Trace-Services: com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 472eacc742ad2c6b60840d8863437d86c2b9f37b

# Lake Formation BatchGrantPermissions silently accepts LF-Tag policy entries AWS rejects per-entry in Failures

> _Note: this issue was identified against the code base at commit `472eacc742ad2c6b60840d8863437d86c2b9f37b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGrantPermissions

## Description
BatchGrantPermissions in the emulator performs no per-entry semantic validation or authorization on an LFTagPolicy resource, so entries that AWS reports as failures are instead recorded as successful grants and omitted from the response's Failures list. 1 net-new cause.

Cause 1 of 1: per-entry LFTagPolicy validation/authorization is missing from BatchGrantPermissions, dropping two distinct Failures entries.

AWS: BatchGrantPermissions always answers HTTP 200 and reports per-entry problems inside the output member Failures, never as a top-level error (Smithy: BatchGrantPermissions -> BatchGrantPermissionsResponse.Failures : BatchPermissionsFailureList of BatchPermissionsFailureEntry{RequestEntry, Error: ErrorDetail{ErrorCode: NameString, ErrorMessage: DescriptionString}}; http {method POST, uri /BatchGrantPermissions, code 200}; modeled top-level errors are only InvalidInputException and OperationTimeoutException). Two classes of per-entry failure are exercised here and both are recorded behavior only, since the model states no semantic rule for them:
  (a) An entry whose Resource.LFTagPolicy.CatalogId is not a valid AWS account id fails even when the value satisfies the modeled string constraint. Smithy: LFTagPolicyResource.CatalogId targets CatalogIdString with @length min 1 max 255 and @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$, so a 255-character value is inside the modeled bounds and the rejection is a service-side account-id check, not a length/pattern check. The recording shows the entry reported in Failures with Error.ErrorCode "InvalidInputException" and Error.ErrorMessage "CatalogId of the resource must a valid AWS account id." — that message is entirely fixed text with no variable parts (AWS's own wording is ungrammatical, "must a valid", and must be reproduced exactly); the accompanying RequestEntry is echoed back verbatim from the request entry that failed, including its Id.
  (b) An entry granting a permission on an LF-Tag policy whose LF-Tag expression the caller may not grant on fails with Error.ErrorCode "AccessDeniedException" and Error.ErrorMessage "Resource does not exist or requester is not authorized to access requested permissions." — again entirely fixed text with no variable parts, with RequestEntry echoed verbatim from the request.

Emulator: the replayed step answers HTTP 200 (status matches) but returns a Failures list that is two entries short. The entries at Failures[2] and Failures[3] are absent (got None): the entry carrying an over-long/non-account-id LFTagPolicy.CatalogId and the entry carrying an LF-Tag-policy grant against the caller's own catalog are both treated as successful grants. The emulator does produce Failures[0] and Failures[1] for this request, so the Failures mechanism itself works — only these two per-entry checks are missing.

Why: a client reading Failures concludes the grants it submitted were applied. It then believes a principal holds DESCRIBE on an LF-Tag policy that AWS never granted, and it believes a resource identified by a syntactically-valid-but-not-an-account-id CatalogId is a real catalog. Subsequent ListPermissions/authorization behavior diverges from AWS for the rest of the session, and a client whose error handling keys on Error.ErrorCode "InvalidInputException" / "AccessDeniedException" for individual batch entries never sees those codes at all, so retry/report paths are dead code against the emulator.

Fix: the BatchGrantPermissions handler's per-entry validation and authorization path in the lakeformation service crate. Each request entry's Resource.LFTagPolicy needs (a) a CatalogId check that the value is a valid AWS account id — not merely within CatalogIdString's @length/@pattern — emitting a BatchPermissionsFailureEntry with ErrorCode "InvalidInputException" and the fixed message above, and (b) an existence/authorization check on the LF-Tag expression emitting a BatchPermissionsFailureEntry with ErrorCode "AccessDeniedException" and its fixed message, instead of writing the grant into permission state. Both must be appended to Failures in request-entry order with RequestEntry echoed verbatim, and the operation must keep answering 200.

Traces: batch-grant-lf-tag-policy-catalog-id-length#task#2 (divergence key service=lakeformation|BatchGrantPermissions|status=200->200|keys=$.Failures[2],$.Failures[3]).

Not covered by any open issue: the open lakeformation issues 20261217T024533Z-lakeformation-lake-formation-data-cells-filter-ignores-excluded-column.md and 20261217T024533Z-lakeformation-lake-formation-analyzeaccess-omits-selectactiondetails-flags-and-metadatamap.md own the other replayed lakeformation divergences (CreateDataCellsFilter/GetDataCellsFilter and AnalyzeAccess), and 20261216T225108Z-glue-lakeformation-lake-formation-grants-are-not-enforced-in-glue.md concerns grant enforcement in Glue SearchTables and data-cells filter columns; none of them carries a BatchGrantPermissions replay key or the per-entry Failures behavior described here.

## Evidence
Fixture batch-grant-lf-tag-policy-catalog-id-length, step task#2, operation BatchGrantPermissions, verdict mismatch. Expected status 200, actual status 200 — the divergence is entirely in the response body.

Expected (recorded AWS response) Failures[2]:
  Error.ErrorCode    = "InvalidInputException"
  Error.ErrorMessage = "CatalogId of the resource must a valid AWS account id."
  RequestEntry       = the request's entry Id "at-bound", Permissions ["DESCRIBE"], Resource.LFTagPolicy with ResourceType DATABASE, a one-condition Expression, and a CatalogId of the form "<account-id>:<255-char filler>" (a value inside CatalogIdString's @length max 255 but not an AWS account id)
Actual: Failures[2] missing (got None)

Expected (recorded AWS response) Failures[3]:
  Error.ErrorCode    = "AccessDeniedException"
  Error.ErrorMessage = "Resource does not exist or requester is not authorized to access requested permissions."
  RequestEntry       = the request's entry Id "own-catalog", Permissions ["DESCRIBE"], Resource.LFTagPolicy with ResourceType DATABASE, the same one-condition Expression, and CatalogId set to the caller's own account id
Actual: Failures[3] missing (got None)

Failures[0] and Failures[1] matched, so the emulator serves the Failures member but omits these two per-entry outcomes and treats both entries as successful grants. Fixed text vs variable parts: both ErrorMessage strings above are 100% fixed text (no interpolation); the variable material is confined to RequestEntry, which is the caller's own submitted entry echoed back (Id, Principal, Permissions, Resource), and the account id / tag key values shown here are this recording's values, not part of any template.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture batch-grant-lf-tag-policy-catalog-id-length and stop at step task#2.
3. That step calls POST /BatchGrantPermissions with four Entries, each granting ["DESCRIBE"] to an IAM role principal on a Resource.LFTagPolicy (ResourceType DATABASE, a single TagKey/TagValues condition). Entry "at-bound" sets LFTagPolicy.CatalogId to a 255-character string of the form "<account-id>:<filler>" — valid against CatalogIdString's @length/@pattern but not an AWS account id. Entry "own-catalog" sets LFTagPolicy.CatalogId to the caller's own account id.
4. Observe the 200 response body: the emulator returns only two Failures entries. AWS returns four, including Failures[2] (ErrorCode "InvalidInputException", ErrorMessage "CatalogId of the resource must a valid AWS account id.") for "at-bound" and Failures[3] (ErrorCode "AccessDeniedException", ErrorMessage "Resource does not exist or requester is not authorized to access requested permissions.") for "own-catalog", each echoing the failing RequestEntry.
5. Re-run replay_wire_corpus() after the fix; the divergence with key service=lakeformation|BatchGrantPermissions|status=200->200|keys=$.Failures[2],$.Failures[3] must disappear.
