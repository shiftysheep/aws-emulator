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
Issue-Commit: b013bc6a80f50cb311707c2a3e72621187a40863

# lightsail bucket projections mint an off-shape supportCode and echo the bucket name into Operation.operationDetails

> _Note: this issue was identified against the code base at commit `b013bc6a80f50cb311707c2a3e72621187a40863`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket, GetBuckets, DeleteBucket

## Description
3 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body-value divergences, sharing ONE fault: the lightsail BUCKET record and the Operation records the bucket handlers emit fill two modelled members with values the emulator composes locally instead of the forms AWS publishes — Bucket.supportCode is assembled from the caller's account id and the bucket's own name, and Operation.operationDetails echoes the bucket name that the same Operation already reports in resourceName. In every case the HTTP status and the response structure are correct and only the member's VALUE is of a form AWS never serves. A fixer MUST close ALL 3 causes below before submitting.

Cause 1 of 3: CreateBucket returns a bucket whose supportCode is '<account id>/<bucket name>' and an Operation whose operationDetails is the bucket name (fixture lightsail-bucket-created-at-epoch-seconds, step task#1).
AWS: Smithy Bucket.supportCode targets NonEmptyString (pattern \S) and is documented "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information." — an OPAQUE support-lookup code, not a composition of the caller's account id and the resource's own name. Smithy Operation.operationDetails targets string and is documented "Details about the operation (Debian-1GB-Ohio-1)", while the resource the operation acted on is already reported separately in Operation.resourceName (ResourceName, pattern ^\w[\w\-]*\w$) and Operation.resourceType (ResourceType enum). The fixture asserts the SHAPE of both members rather than any literal (the expected side is the shape placeholder '<shaped-not-asserted>'), and the emulator's values fail those assertions. Hypothesis: AWS carries a detail token in operationDetails (as the model's own example shows) and leaves resource identity to resourceName.
Emulator: bucket.supportCode is the 12-digit account id, a '/', and the bucket's own name (this replay '111122223333/bucket-dbca1df8c888d4ee4'), and operations[0].operationDetails is that same bucket name (this replay 'bucket-dbca1df8c888d4ee4'). The account id and the generated bucket name are per-run values — the requirement is the FORM of each member, not those literals.
Emulator status/codes: 200, no error code or error message is involved in this cause.
Why: a client that stores, displays or forwards the support code records a value in a form AWS never issues, so the code cannot be used to look the resource up and anything treating it as account-independent breaks; a client that reads operationDetails to learn what the operation did gets back the resource name it already holds, so bucket operation history carries no detail and the two modelled members collapse into one.
Fix: the shared support-code minting helper in the lightsail service's state module (the bucket record written by CreateBucket) and the Operation builder used by the bucket handlers — operationDetails must come from the operation's detail, not from the request's bucketName.
Traces: lightsail-bucket-created-at-epoch-seconds#task#1.

Cause 2 of 3: GetBuckets serves the same minted supportCode on the listed bucket (fixture lightsail-bucket-created-at-epoch-seconds, step task#2).
AWS: as cause 1 — Bucket.supportCode is the opaque support-lookup code whose SHAPE the fixture asserts.
Emulator: buckets[0].supportCode is '<account id>/<bucket name>' (this replay '111122223333/bucket-dbca1df8c888d4ee4'), failing the shape assertion. The list read serves the stored record verbatim, so this is the write-side fault of cause 1 observed through the plural read projection.
Why: identical to cause 1 — the support code a client reads back from an inventory listing is unusable for support lookup and leaks the bucket's identity composed with the account id.
Fix: the corrected shared support-code helper in the lightsail state module; the GetBuckets projection then serves it unchanged from the stored record.
Traces: lightsail-bucket-created-at-epoch-seconds#task#2 (this cluster also covers lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10, which diverge identically).

Cause 3 of 3: DeleteBucket's Operation record echoes the bucket name as operationDetails (fixture lightsail-bucket-created-at-epoch-seconds, step task#3).
AWS: as cause 1 — Operation.operationDetails is a detail token about the operation, whose SHAPE the fixture asserts, while the bucket is reported in resourceName/resourceType.
Emulator: operations[0].operationDetails is the bucket name from the request (this replay 'bucket-dbca1df8c888d4ee4'), duplicating the operation's own resourceName.
Why: as cause 1 — the delete operation's history record carries no detail about what it did.
Fix: as cause 1, in the Operation builder used by DeleteBucket; this is a separate replay cluster on a separate step and must be re-replayed after the fix.
Traces: lightsail-bucket-created-at-epoch-seconds#task#3.

All 3 clusters are 200 vs 200 body-value divergences: no HTTP status, error code or error message diverged for these operations in this sweep, so no message-text requirement is at stake here.

Open issues that describe this fault family in prose but do NOT carry these replay keys, so none of them gates these steps (all 3 clusters are reported with owned_by empty): 20261213T213856Z-lightsail-read-projections-mint-identity-codes-and-local.md (its recorded keys cover GetDisks/GetKeyPairs/GetDomain/GetLoadBalancerTlsCertificates/GetRelationalDatabase supportCode and SetResourceAccessForBucket's operationDetails, not Bucket.supportCode on CreateBucket/GetBuckets nor the CreateBucket/DeleteBucket Operation records), 20261214T193330Z-lightsail-plural-list-projections-serve-minted-supportcode-fingerprint.md, 20261214T175506Z-lightsail-createkeypair-publishes-openssh-format-key-material-while.md, 20261212T221239Z-lightsail-getdisksnapshots-getdisks-and-getkeypairs-serve-a-zonal.md and 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md — their keys embed earlier runs' generated resource names, which differ every run, so these clusters resolve to no owner and would otherwise be closed without being re-run. Fixing the shared support-code helper and the bucket Operation builder closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-b94ff655e0044e00a11cc3aa49899214-1797527826406): 71 fixtures replayed, steps_total 561, steps_passed 516, steps_mismatched 45, steps_errored 0, steps_blocked 0, score_pct 92.0, emulator_up true ("/__admin/health answered 200 and the :45263 data listener accepts"), bootstrap_signal false. 30 divergence clusters, every one service=lightsail; 25 are reported owned by open issues and none is stub-blocked. The 3 clusters below are net-new (owned_by empty, stub_path empty), each a 200 vs 200 body mismatch.

1. CreateBucket — lightsail-bucket-created-at-epoch-seconds#task#1, expected 200 / actual 200, verdict mismatch. Divergence key: "service=lightsail|CreateBucket|status=200->200|keys=$.bucket.supportCode,$.operations[0].operationDetails". Detail: "$.bucket.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/bucket-dbca1df8c888d4ee4')" and "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'bucket-dbca1df8c888d4ee4')". The fixture asserts each member's SHAPE (hence the placeholder); the account id and the generated bucket name are this run's values, the requirement is the form.

2. GetBuckets — lightsail-bucket-created-at-epoch-seconds#task#2, expected 200 / actual 200, affected_count 4 (also lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8, #task#10). Divergence key: "service=lightsail|GetBuckets|status=200->200|keys=$.buckets[0].supportCode". Detail: "$.buckets[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '111122223333/bucket-dbca1df8c888d4ee4')".

3. DeleteBucket — lightsail-bucket-created-at-epoch-seconds#task#3, expected 200 / actual 200. Divergence key: "service=lightsail|DeleteBucket|status=200->200|keys=$.operations[0].operationDetails". Detail: "$.operations[0].operationDetails: value_mismatch (expected '<shaped-not-asserted>', got 'bucket-dbca1df8c888d4ee4')".

Model citations, all from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bucket.supportCode -> NonEmptyString (pattern \S), doc "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information."; Bucket.name -> BucketName (length 3..54, pattern ^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$); Operation.operationDetails -> string, doc "Details about the operation (Debian-1GB-Ohio-1)"; Operation.resourceName -> ResourceName (pattern ^\w[\w\-]*\w$); Operation.resourceType -> ResourceType enum.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the three steps under Traces: lightsail-bucket-created-at-epoch-seconds#task#1, #task#2 and #task#3.
3. Cause 1 by hand: call CreateBucket with a valid bucket name and a small-bucket bundleId, then read the response — bucket.supportCode is the caller's 12-digit account id, '/', and the bucket's own name, and operations[0].operationDetails is that same bucket name, duplicating operations[0].resourceName.
4. Cause 2 by hand: call GetBuckets — the listed bucket's supportCode has the same '<account id>/<bucket name>' form; the same read inside a bucket-access grant/revoke sequence shows it too.
5. Cause 3 by hand: call DeleteBucket on that bucket and read the returned operations — operations[0].operationDetails is again the bucket name rather than a detail token about the operation.
