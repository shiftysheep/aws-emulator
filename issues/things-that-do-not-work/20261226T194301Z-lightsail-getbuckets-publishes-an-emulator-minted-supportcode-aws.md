Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-bucket-created-at-epoch-seconds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-bucket-created-at-epoch-seconds lightsail-bucket-instance-access-grant-and-revoke
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 87abff964cf3e024ac6750b8c68a89aef5fcbd02

# lightsail GetBuckets publishes an emulator-minted supportCode AWS never serves

> _Note: this issue was identified against the code base at commit `87abff964cf3e024ac6750b8c68a89aef5fcbd02`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBuckets

## Description
1 net-new wire cause, service=lightsail, an HTTP 200 vs 200 body-value divergence: the GetBuckets read projection fills Bucket.supportCode with a value the emulator MINTS locally from the caller's account id and the bucket record's own internal identifier, instead of the opaque support-lookup code AWS publishes. The HTTP status and the whole response structure are correct; only the member's VALUE is of a form AWS never serves, so the fixture's SHAPE assertion on that member fails.

Cause 1 of 1: GetBuckets publishes supportCode as '<account id>/<internal bucket record id>' (fixture lightsail-bucket-created-at-epoch-seconds, step task#2).
AWS: Smithy com.amazonaws.lightsail#Bucket.supportCode targets NonEmptyString (pattern \S) and is documented "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information." It is an OPAQUE support-lookup code issued by the service, not a composition of caller-visible identifiers. The fixture asserts this member's SHAPE rather than any literal (the expected side is the shape placeholder '<shaped-not-asserted>'), and the emulator's value fails that assertion, so AWS does not serve a bucket support code built from the account id and the resource's internal record id. Hypothesis: AWS issues an opaque support code unrelated to the account id; the recording states only that an '<account id>/<record id>' value is not that form.
Emulator: each listed bucket's supportCode is the caller's 12-digit account id, a '/', and the bucket's internal record identifier (this replay '142215705400/bucket-3b5e97386ce61fe64'). Both halves are per-run values — the account id and the generated record id differ every run — so the requirement at stake is the FORM of the code, not that literal. Status 200, no error code or message involved.
Why: a client that stores, displays or forwards a bucket's support code to AWS Support records a value in a form the service cannot look up, anything that treats the code as account-independent breaks when the same bucket is read from another account or environment, and the bucket record's internal identifier leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the lightsail service's state module, as used by the bucket record written by CreateBucket, must produce AWS's opaque support-code form; the GetBuckets read projection then serves it unchanged from the stored record (it serves the stored value verbatim today and is not itself at fault).
Traces: lightsail-bucket-created-at-epoch-seconds#task#2, and the same cluster's other members lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10.

This cluster is a 200 vs 200 body-value divergence: no HTTP status, error code or error message diverged for GetBuckets in this sweep, so no message-text requirement is at stake here.

Open issues that describe this fault family in prose but do NOT carry this replay key, so neither gates this step (the replay reports owned_by empty and stub_path empty for this cluster): 20261213T213856Z-lightsail-read-projections-mint-identity-codes-and-local.md (its cause 2/3/4/5/7 cover the same minted supportCode on GetDisks, GetKeyPairs, GetLoadBalancerTlsCertificates, GetDomain and GetRelationalDatabase, but its keys do not include GetBuckets) and 20261225T221656Z-lightsail-mutation-responses-mint-off-shape-supportcode-operationdetails.md (its cause 1 covers CreateBucket's $.bucket.supportCode on the WRITE path, not the GetBuckets list projection). Fixing the shared support-code helper closes this cause together with theirs, but this cluster must be re-replayed in its own right.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-702f76bee7a0402e9f08be55e0de68b6-1798312935347): 71 fixtures replayed, steps_total 561, steps_passed 543, steps_mismatched 18, steps_errored 0, steps_blocked 0, score_pct 96.8, emulator_up true ("/__admin/health answered 200 and the :36879 data listener accepts"), bootstrap_signal false. 13 divergence clusters, every one service=lightsail; 12 are reported owned by open issues and none is stub-blocked. The cluster below is the only net-new one (owned_by empty, stub_path empty).

GetBuckets — lightsail-bucket-created-at-epoch-seconds#task#2, expected 200 / actual 200, verdict mismatch, affected_count 4 (also lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8, #task#10). Divergence key: service=lightsail|GetBuckets|status=200->200|keys=$.buckets[0].supportCode. Detail: "$.buckets[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '142215705400/bucket-3b5e97386ce61fe64')".

Expected: a bucket read back through GetBuckets carries an opaque service-issued support code that satisfies the fixture's shape assertion for that member.
Actual: the account id, '/', and the bucket record's internal id — '142215705400/bucket-3b5e97386ce61fe64' in this replay, where both the account id and the record id are per-run values.

Model citation, from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bucket.supportCode -> NonEmptyString (pattern \S), "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket. This code enables our support team to look up your Lightsail information."; GetBuckets output buckets -> BucketList of Bucket.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect lightsail-bucket-created-at-epoch-seconds#task#2 (the same divergence also appears at lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10).
3. By hand: CreateBucket with a valid bundleId, then call GetBuckets — the listed bucket's supportCode is the caller's 12-digit account id, a '/', and the bucket's internal record identifier instead of an opaque service-issued support code.
4. Call GetBuckets again (or read the same bucket after SetResourceAccessForBucket) — the same minted value is served from state, confirming the code is minted when the bucket record is written rather than by the read projection.
5. The response is HTTP 200 with the correct structure; only the supportCode member's value diverges.
