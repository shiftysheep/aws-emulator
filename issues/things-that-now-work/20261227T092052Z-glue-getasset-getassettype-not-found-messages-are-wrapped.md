Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.put-asset-without-forms-rejected glue.put-asset-without-name-rejected-and-utf8-name-kept glue.get-asset-type-identifier-over-256-characters-rejected glue.e2e-glue-tsd-database-tables-schema-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.put-asset-without-forms-rejected|run#10|AssertionError|assert message.startswith("Asset not found"), f"GetAsset not-found message was {message!r}"
Issue-Key: glue.put-asset-without-name-rejected-and-utf8-name-kept|run#10|AssertionError|assert absent_message.replace(asset_id, "<identifier>") == "Asset not found: <identifier>", (
Issue-Key: glue.get-asset-type-identifier-over-256-characters-rejected|run#11|AssertionError|assert message.startswith("Asset type ") and message.endswith(" not found."), (
Issue-Key: glue.e2e-glue-tsd-database-tables-schema-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# glue: GetAsset/GetAssetType not-found messages are wrapped in a {"Message":...} envelope AWS does not use there, and the TSD database/table/schema lifecycle stack rolls back on its AWS::S3::Bucket (2 causes)

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAsset

## Description
TWO net-new root causes under the `glue` service heading. Neither is covered by the open issues the replay marks as owners: 20261216T225108Z-glue-asset-attachment-identifiers-clienttoken-idempotency-iterable-forms.md and 20261226T194644Z-glue-asset-surface-3-net-new-causes-putasset.md own other asset checks but not these three; 20261225T184525Z-glue-metadata-catalog-refusals-serve-the-bare-sentence.md and 20261225T063257Z-glue-glossary-asset-and-form-type-refusals-drop.md describe the OPPOSITE direction (emulator bare where the envelope is wanted), and cause 1 below is the over-application of exactly that envelope to the asset reads.

Cause 1 of 2 — the EntityNotFoundException message of GetAsset and GetAssetType is served as a JSON envelope instead of the plain sentence. Failing checks: glue.put-asset-without-forms-rejected, glue.put-asset-without-name-rejected-and-utf8-name-kept, glue.get-asset-type-identifier-over-256-characters-rejected.
AWS: Smithy (com.amazonaws.glue#AWSGlue) binds EntityNotFoundException to GetAsset and GetAssetType with errorKind client, httpError 400, and a `Message` member targeting a plain string; the wording itself is recorded behavior only. For a GetAsset whose Identifier names no asset the message is the bare sentence `Asset not found: <identifier>` — fixed text `Asset not found: ` plus the identifier copied verbatim from the request. For a GetAssetType whose Identifier names no asset type (including an identifier that IS a readable form type) the message is the bare sentence `Asset type <identifier> not found.` — fixed text `Asset type ` and the trailing ` not found.`, with the identifier from the request. No `{"Message":...}` document in either case; the SDK-visible Error.Message IS the sentence.
Emulator: HTTP 400 and code EntityNotFoundException are right, but the message is the literal string `{"Message":"Asset not found: <identifier>"}` for GetAsset and `{"Message":"Asset type <identifier> not found."}` for GetAssetType — the sentence re-wrapped in a one-key JSON document.
Why: every SDK surfaces Error.Message verbatim. A client that matches on the sentence (a `startswith("Asset not found")` guard in teardown, a log line, or a user-facing message) sees a JSON blob instead, and a client that tries to decode it gets an object where AWS gives it prose — both the "already gone" teardown branch and the human-readable report break.
Fix: the Glue asset/asset-type not-found paths (GetAsset's and GetAssetType's handlers and the error serializer behind them) must emit the plain sentence as the exception's Message, not the enveloped document. Note the direct conflict with the glossary/form-type issues cited above, which want the envelope for their operations: whichever fix lands must keep the two surfaces distinct rather than wrapping everything.
Traces: glue.put-asset-without-forms-rejected, glue.put-asset-without-name-rejected-and-utf8-name-kept, glue.get-asset-type-identifier-over-256-characters-rejected.

Cause 2 of 2 — the Glue table-storage-descriptor (TSD) database/table/schema lifecycle cannot deploy: its stack ends ROLLBACK_COMPLETE. Failing check: glue.e2e-glue-tsd-database-tables-schema-lifecycle.
AWS: CloudFormation creates an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that region; it succeeds and the resource reaches CREATE_COMPLETE, so the Glue database/table resources whose StorageDescriptor.Location points at it can be created. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket `PUT /{Bucket}` declares exactly two errors, BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of the operation — it is S3's unmodeled 400 signing refusal, raised only when the Authorization header's credential-scope region is not the region the addressed endpoint serves. Message class as S3 words it: fixed text `The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>'`.
Emulator: the deploy phase ends ROLLBACK_COMPLETE. The check names no resource, but the identical AWS::S3::Bucket refusal is printed verbatim by sibling groups in this same replay (athena__glue__s3, glue__sqs): HTTP 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'", with the rollback's DeleteBucket refused the same way. Hypothesis: the stack's data bucket is the failing resource for that same signing mismatch, since direct S3 calls from the check's own session succeed in this run.
Why: a Glue estate whose table data lives in a stack-owned bucket cannot be deployed at all, so the database → tables → schema lifecycle this check grades is unobservable.
Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves.
Traces: glue.e2e-glue-tsd-database-tables-schema-lifecycle.

## Evidence
Cause 1 — all three replayed with verdict=mismatch; HTTP 400 and the EntityNotFoundException code matched, only Error.Message diverged.
  glue.put-asset-without-forms-rejected: after the (correctly) refused Forms-less PutAsset, GetAsset on the same identifier answered message '{"Message":"Asset not found: sim2real-noforms-<id>"}' where the recording has the bare `Asset not found: <identifier>` — the check asserts message.startswith("Asset not found").
  glue.put-asset-without-name-rejected-and-utf8-name-kept: identifier masked, the message was '{"Message":"Asset not found: <identifier>"}', expected exactly 'Asset not found: <identifier>'.
  glue.get-asset-type-identifier-over-256-characters-rejected: GetAssetType of a readable form type's id answered '{"Message":"Asset type Atsim2realgetat<id> not found."}', expected a message starting 'Asset type ' and ending ' not found.'.
(The identifiers above are this run's generated values; the requirement is the fixed text plus whatever identifier the request carried, with no envelope.)

Cause 2 — expected (AWS): the deploy phase's stack reaches CREATE_COMPLETE.
Actual (emulator):
  AssertionError: [phase 1/4 deploy] stack sim2real-scn-e2etsd-stk-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE -- read its stack events for the resource that failed
The AWS::S3::Bucket reason, printed verbatim by sibling checks in the same replay: 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...)" (HandlerErrorCode: InvalidRequest)'. Smithy CreateBucket (s3): errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409].

## Steps to Reproduce
Cause 1:
1. glue.get_asset(Identifier='sim2real-absent-asset') for an identifier no PutAsset created — read Error.Code (EntityNotFoundException, correct) and Error.Message: the emulator returns the document '{"Message":"Asset not found: sim2real-absent-asset"}', AWS returns the sentence 'Asset not found: sim2real-absent-asset'.
2. glue.put_form_type(Name='AtExample', Schema='structure AtExample {\n    region: String\n}') then glue.get_asset_type(Identifier=<that form type id>) — the emulator returns '{"Message":"Asset type AtExample not found."}', AWS returns 'Asset type AtExample not found.'.
3. Replay the three checks in trace_ids.

Cause 2:
4. Boot the emulator in a non-us-east-1 region and CreateStack with the TSD template (an AWS::S3::Bucket plus AWS::Glue::Database/Table whose StorageDescriptor.Location points at it).
5. Poll DescribeStacks to terminal: ROLLBACK_COMPLETE; DescribeStackEvents shows the bucket CREATE_FAILED wrapping an S3 400 AuthorizationHeaderMalformed region mismatch.
6. Replay glue.e2e-glue-tsd-database-tables-schema-lifecycle.
