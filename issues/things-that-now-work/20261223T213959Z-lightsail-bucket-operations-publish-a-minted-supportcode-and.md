Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-bucket-created-at-epoch-seconds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-bucket-created-at-epoch-seconds lightsail-bucket-instance-access-grant-and-revoke
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.bucket.supportCode
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].supportCode
Issue-Key: lightsail|DeleteBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 05fb52cd334802784f42eeed8060c09a221179f9

# lightsail bucket operations publish a minted supportCode and echo the bucket's internal id as operationDetails

> _Note: this issue was identified against the code base at commit `05fb52cd334802784f42eeed8060c09a221179f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket, GetBuckets, DeleteBucket

## Description
3 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body-value divergences on the bucket write/read/delete path, sharing ONE fault: the lightsail bucket projection fills two modelled opaque members with values the emulator MINTS or COPIES from the bucket record it already holds — Bucket.supportCode is assembled as '<caller account id>/<bucket internal resource id>', and Operation.operationDetails on the bucket operations echoes that same internal resource id instead of carrying a detail token. In every cause the HTTP status and the response structure are correct and only the member's VALUE is of a form AWS never serves. A fixer MUST close ALL 3 causes below before submitting.

Cause 1 of 3: CreateBucket publishes a minted bucket supportCode and echoes the bucket's internal id as the created operation's operationDetails (fixture lightsail-bucket-created-at-epoch-seconds, step task#1).
AWS: Smithy (services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json) CreateBucket -> CreateBucketResult {bucket: Bucket, operations: OperationList}, HTTP 200. Bucket.supportCode targets NonEmptyString (pattern \S) and is documented "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information." — an OPAQUE support-lookup code, not a composition of the caller's account id and the resource's own internal identifier. Operation.operationDetails targets string and is documented "Details about the operation (Debian-1GB-Ohio-1)", i.e. a detail token about what the operation acted on, while the resource the operation targets is already reported separately in Operation.resourceName (ResourceName, pattern ^\w[\w\-]*\w$) and Operation.resourceType (ResourceType enum). The fixture asserts the SHAPE of both members rather than any literal (the expected side of each is the shape placeholder '<shaped-not-asserted>'), and the emulator's values fail those shape assertions. Hypothesis: AWS carries a detail token in operationDetails as the model's own example shows and leaves resource identity to resourceName.
Emulator: bucket.supportCode is the caller's 12-digit account id, a '/', and the bucket's internal resource id (this replay '111122223333/bucket-d844f6dd1a93b5c51'), and operations[0].operationDetails is that same bare internal resource id (this replay 'bucket-d844f6dd1a93b5c51'). The account id and the id token are per-run values — the requirement is the FORM of each member, not those literals.
Emulator status/codes: 200 expected, 200 actual; no error code or error message is involved in this cause.
Why: a client that stores, displays or forwards a bucket's support code records a value in a form AWS never issues, so the code cannot be used to look the bucket up and anything treating it as account-independent breaks, while the bucket's internal identifier leaks into a published field; a client that reads operationDetails to learn what the operation actually did gets back an identifier it already has in resourceName, so operation history carries no detail.
Fix: the support-code minting helper in the lightsail service's state module (shared by every resource record, here the bucket record written by CreateBucket) must produce AWS's opaque support-code form, and the Operation builder used by the bucket handlers must populate operationDetails from the operation's detail rather than echoing the bucket's stored id; the CreateBucket response projection then serves both unchanged.
Traces: lightsail-bucket-created-at-epoch-seconds#task#1.

Cause 2 of 3: GetBuckets serves the same minted supportCode on every listed bucket (fixture lightsail-bucket-created-at-epoch-seconds, step task#2).
AWS: Smithy GetBuckets -> GetBucketsResult {buckets: BucketList, nextPageToken, accountLevelBpaSync}, HTTP 200; each element is the same Bucket shape, so buckets[*].supportCode is the opaque support-lookup code described in cause 1. The fixture asserts this member's SHAPE (shape placeholder on the expected side).
Emulator: buckets[0].supportCode is '<account id>/<bucket internal resource id>' (this replay '111122223333/bucket-d844f6dd1a93b5c51'), failing the shape assertion. The read projection serves the stored record verbatim, so the list path reproduces whatever the create path wrote.
Why: identical to cause 1 — a support code in a form AWS never issues is unusable for support lookup, and the record's internal id leaks on every list read, including the bucket-access fixtures that list buckets after granting and revoking instance access.
Fix: as cause 1, in the shared support-code helper behind the bucket record; the GetBuckets projection then serves it from that record.
Traces: lightsail-bucket-created-at-epoch-seconds#task#2 (cluster representative); the same cluster also covers lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10.

Cause 3 of 3: DeleteBucket echoes the bucket's internal id as the delete operation's operationDetails (fixture lightsail-bucket-created-at-epoch-seconds, step task#3).
AWS: Smithy DeleteBucket -> DeleteBucketResult {operations: OperationList}, HTTP 200; Operation.operationDetails is the detail token described in cause 1, with the deleted bucket already named in Operation.resourceName. The fixture asserts this member's SHAPE.
Emulator: operations[0].operationDetails is the bucket's internal resource id (this replay 'bucket-d844f6dd1a93b5c51'), duplicating the operation's own resource identity and failing the shape assertion.
Why: as cause 1 — the delete operation record carries no detail about what was done, and the two members collapse into one for a client that distinguishes them.
Fix: as cause 1, in the Operation builder used by the bucket handlers; this is a separate replay cluster and must be re-replayed after the fix.
Traces: lightsail-bucket-created-at-epoch-seconds#task#3.

All 3 clusters are 200 vs 200 body-value divergences: no HTTP status, error code or error message diverged for these operations in this sweep, so no message-text requirement is at stake here.

Related open issues that describe this fault family in prose but do NOT carry these replay keys, so none of them gates these steps (all 3 clusters are reported with owned_by empty): 20261213T213856Z-lightsail-read-projections-mint-identity-codes-and-local.md (supportCode on Disk/KeyPair/LoadBalancerTlsCertificate/Domain/RelationalDatabase and operationDetails on SetResourceAccessForBucket, not on Bucket/CreateBucket/GetBuckets/DeleteBucket), 20261212T221239Z-lightsail-getdisksnapshots-getdisks-and-getkeypairs-serve-a-zonal.md. Fixing the shared support-code helper and the bucket Operation builder closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-5f0fbec80d264cb9a55e5bdef9e479bc-1798060937469): 71 fixtures replayed, steps_total 561, steps_passed 542, steps_mismatched 19, steps_errored 0, steps_blocked 0, score_pct 96.6, emulator_up true ("/__admin/health answered 200 and the :40941 data listener accepts"), bootstrap_signal false. 14 divergence clusters, every one service=lightsail; 11 are reported owned by open issues and none is stub-blocked. The 3 clusters below are net-new (owned_by empty, stub_path empty), each a 200 vs 200 body mismatch.

1. CreateBucket — lightsail-bucket-created-at-epoch-seconds#task#1, expected 200 / actual 200, verdict mismatch. Divergence key: "service=lightsail|CreateBucket|status=200->200|keys=$.bucket.supportCode,$.operations[0].operationDetails". Detail: "$.bucket.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/bucket-d844f6dd1a93b5c51')" and "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'bucket-d844f6dd1a93b5c51')". The expected side is the fixture's SHAPE placeholder, so the requirement is the form of each member; the account id '111122223333' and the id token 'bucket-d844f6dd1a93b5c51' are this run's values.

2. GetBuckets — lightsail-bucket-created-at-epoch-seconds#task#2, expected 200 / actual 200, affected_count 4 (also lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8, #task#10). Divergence key: "service=lightsail|GetBuckets|status=200->200|keys=$.buckets[0].supportCode". Detail: "$.buckets[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/bucket-d844f6dd1a93b5c51')".

3. DeleteBucket — lightsail-bucket-created-at-epoch-seconds#task#3, expected 200 / actual 200. Divergence key: "service=lightsail|DeleteBucket|status=200->200|keys=$.operations[0].operationDetails". Detail: "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'bucket-d844f6dd1a93b5c51')".

Model citations, all from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bucket.supportCode -> NonEmptyString (pattern \S), "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information."; Operation.operationDetails -> string, "Details about the operation (Debian-1GB-Ohio-1)"; Operation.resourceName -> ResourceName (pattern ^\w[\w\-]*\w$), "The resource name"; Operation.resourceType -> ResourceType enum; CreateBucket (POST /ls/api/2016-11-28/CreateBucket, code 200, RPC bindings inert) -> CreateBucketResult {bucket, operations}; GetBuckets -> GetBucketsResult {buckets: BucketList, nextPageToken, accountLevelBpaSync}; DeleteBucket -> DeleteBucketResult {operations}.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the three steps under Traces: lightsail-bucket-created-at-epoch-seconds#task#1, #task#2 and #task#3 (plus lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10, which are in cause 2's cluster).
3. Cause 1 by hand: CreateBucket with a valid bucket name and a bucket bundle id, then read the response — bucket.supportCode is the caller's account id, '/', and the bucket's internal resource id, and operations[0].operationDetails is that same bare internal id instead of an operation detail token, while operations[0].resourceName already names the bucket.
4. Cause 2 by hand: after that create, call GetBuckets (with or without bucketName) — the listed bucket's supportCode carries the same '<account id>/<internal id>' form. Granting and revoking instance access with SetResourceAccessForBucket and listing again shows the same value.
5. Cause 3 by hand: DeleteBucket on that bucket and read the returned operations — operations[0].operationDetails is again the bucket's internal resource id, duplicating the operation's own resourceName.
