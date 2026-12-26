Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-auto-snapshot-add-on lightsail-disk-created-at-epoch-seconds lightsail-disk-snapshot-restore-lifecycle lightsail-disk-tag-resource-merge-and-overwrite lightsail-disk-snapshot-copy lightsail-bucket-created-at-epoch-seconds lightsail-bucket-instance-access-grant-and-revoke lightsail-certificate-alternative-name-count-limit lightsail-certificate-lifecycle lightsail-certificate-wildcard-alternative-name lightsail-instance-alarm-put-update-delete lightsail-instance-reboot-returns-to-running lightsail-instance-stop-reaches-stopped lightsail-static-ip-attach-detach-instance lightsail-stopped-instance-start-reaches-running lightsail-key-pair-created-at-epoch-seconds lightsail-key-pair-untag-resource lightsail-static-ip-account-listing-membership
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDisk|2xx->2xx|$.disk.supportCode
Issue-Key: lightsail|GetDiskSnapshot|2xx->2xx|$.diskSnapshot.supportCode
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-15794667"].supportCode
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].supportCode
Issue-Key: lightsail|GetCertificates|2xx->2xx|$.certificates[*].certificateDetail.supportCode
Issue-Key: lightsail|GetAlarms|2xx->2xx|$.alarms[*].supportCode
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.supportCode
Issue-Key: lightsail|GetKeyPair|2xx->2xx|$.keyPair.supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-764ba95d"].supportCode
Issue-Key: lightsail|GetStaticIp|2xx->2xx|$.staticIp.supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: f758111bfb83c70845fab9a93f537c64bcee5c35

# lightsail resource read projections publish a bare uuid as supportCode

> _Note: this issue was identified against the code base at commit `f758111bfb83c70845fab9a93f537c64bcee5c35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDisk, GetDiskSnapshot, GetDisks, GetBuckets, GetCertificates, GetAlarms, GetInstance, GetKeyPair, GetKeyPairs, GetStaticIp

## Description
10 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body-value divergences that share ONE fault: every lightsail resource read projection fills the modelled `supportCode` member with the record's own internal uuid instead of the opaque support-lookup code AWS issues. In each case the HTTP status and the whole response structure are correct and only that member's VALUE is of a form AWS never serves, so each fixture's SHAPE assertion on the member (the expected side is the placeholder '<shaped-not-asserted>', i.e. the recording pins the member's form rather than any literal) fails. The code is minted once per record in the service's state and then copied verbatim into every projection, which is why the same wrong value appears under ten different operations and why all ten are one fix. A fixer MUST close ALL 10 causes below before submitting; each is a separate replay cluster on its own fixture/step and must be re-replayed.

Shared AWS statement for all ten causes: Smithy com.amazonaws.lightsail#Disk.supportCode, DiskSnapshot.supportCode, Bucket.supportCode (target NonEmptyString, pattern \S), Certificate.supportCode, Alarm.supportCode, Instance.supportCode, KeyPair.supportCode and StaticIp.supportCode (target string) are all documented with the same sentence: "The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information." (Bucket/Alarm/LoadBalancerTlsCertificate word the middle clause for their own resource.) It is an OPAQUE support-lookup code minted by the support system, not a projection of the resource's internal identity. The fixtures assert the member's SHAPE on every one of these resources and the emulator's value fails it, so a uuid is not that form. Hypothesis: AWS serves an opaque alphanumeric support code unrelated to the resource's own id; the recording states only that the served form is not a bare uuid. Shared Emulator statement: the value is the record's internal uuid in canonical 8-4-4-4-12 form (this replay e.g. '72849343-85a7-244a-bbc4-1b6446365f72' on the disk, '19ba6b6c-d630-08ed-9622-2ae478aae177' on the bucket) — the uuid literals and the generated resource names in the assertion paths are per-run values, the requirement is the FORM of the code. Shared Why statement: a client that stores, displays or forwards the support code to support records a value in a form AWS never issues, and the resource's internal uuid leaks into a member AWS does not key that way, so correlating a resource with the code it reports is impossible. Shared Fix statement: the support-code minting helper in the lightsail service's state module — shared by every resource record at create time — must produce AWS's opaque support-code form; each read projection below then serves it unchanged from the stored record. Status/codes: 200 throughout, no error code or message is involved.

Cause 1 of 10: GetDisk serves the disk record's uuid as supportCode (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#3). AWS/Emulator/Why/Fix: as the shared statements, for Disk.supportCode on the single-disk read. Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#3 (cluster also covers lightsail-disk-auto-snapshot-add-on#task#5 and #task#8, lightsail-disk-created-at-epoch-seconds#task#2, lightsail-disk-snapshot-restore-lifecycle#task#2 and #task#7, lightsail-disk-tag-resource-merge-and-overwrite#task#2, #task#4, #task#6 and #task#8).

Cause 2 of 10: GetDiskSnapshot serves the snapshot record's uuid as supportCode (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#6). AWS/Emulator/Why/Fix: as the shared statements, for DiskSnapshot.supportCode. Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#6 (cluster also covers lightsail-disk-snapshot-copy#task#6 and lightsail-disk-snapshot-restore-lifecycle#task#4).

Cause 3 of 10: GetDisks serves the same uuid supportCode on the list projection (fixture lightsail-disk-created-at-epoch-seconds, step task#4). AWS/Emulator/Why/Fix: as the shared statements; the list view reads the same stored record as cause 1. Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 4 of 10: GetBuckets serves the bucket record's uuid as supportCode (fixture lightsail-bucket-created-at-epoch-seconds, step task#2). AWS: Bucket.supportCode targets NonEmptyString (pattern \S) and is documented "The support code for a bucket. Include this code in your email to support when you have questions about a Lightsail bucket." Emulator/Why/Fix: as the shared statements. Traces: lightsail-bucket-created-at-epoch-seconds#task#2 (cluster also covers lightsail-bucket-instance-access-grant-and-revoke#task#6, #task#8 and #task#10).

Cause 5 of 10: GetCertificates serves the certificate record's uuid as supportCode (fixture lightsail-certificate-alternative-name-count-limit, step task#4). AWS/Emulator/Why/Fix: as the shared statements, for Certificate.supportCode inside CertificateSummary.certificateDetail. Traces: lightsail-certificate-alternative-name-count-limit#task#4 (cluster also covers lightsail-certificate-lifecycle#task#2 and lightsail-certificate-wildcard-alternative-name#task#2).

Cause 6 of 10: GetAlarms serves the alarm record's uuid as supportCode (fixture lightsail-instance-alarm-put-update-delete, step task#5). AWS: Alarm.supportCode (target string) — "The support code. Include this code in your email to support when you have questions about your Lightsail alarm." Emulator/Why/Fix: as the shared statements. Traces: lightsail-instance-alarm-put-update-delete#task#5 (cluster also covers #task#7 of the same fixture).

Cause 7 of 10: GetInstance serves the instance record's uuid as supportCode (fixture lightsail-instance-reboot-returns-to-running, step task#7). AWS/Emulator/Why/Fix: as the shared statements, for Instance.supportCode. Traces: lightsail-instance-reboot-returns-to-running#task#7 (cluster also covers lightsail-instance-stop-reaches-stopped#task#7, lightsail-static-ip-attach-detach-instance#task#8 and lightsail-stopped-instance-start-reaches-running#task#9).

Cause 8 of 10: GetKeyPair serves the key-pair record's uuid as supportCode (fixture lightsail-key-pair-created-at-epoch-seconds, step task#2). AWS/Emulator/Why/Fix: as the shared statements, for KeyPair.supportCode. Traces: lightsail-key-pair-created-at-epoch-seconds#task#2 (cluster also covers lightsail-key-pair-untag-resource#task#4).

Cause 9 of 10: GetKeyPairs serves the same uuid supportCode on the list projection (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3). AWS/Emulator/Why/Fix: as the shared statements; same stored record as cause 8. Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

Cause 10 of 10: GetStaticIp serves the static-IP record's uuid as supportCode (fixture lightsail-static-ip-account-listing-membership, step task#2). AWS/Emulator/Why/Fix: as the shared statements, for StaticIp.supportCode. Traces: lightsail-static-ip-account-listing-membership#task#2 (cluster also covers lightsail-static-ip-attach-detach-instance#task#7 and #task#10).

All 10 clusters are 200 vs 200 body-value divergences: no HTTP status, error code or error message diverged, so no message-text requirement is at stake here.

Open issues that describe this fault family in prose but do NOT carry these replay keys, so none of them gates these steps (the replay reports owned_by empty for all 10 clusters): 20261213T213856Z-lightsail-read-projections-mint-identity-codes-and-local.md (it owns five OTHER clusters in this same sweep — SetResourceAccessForBucket, GetDomain, GetLoadBalancerTlsCertificates and two GetRelationalDatabase clusters — which are therefore NOT filed here, and it describes the support code as '<account id>/<uuid>', the form the emulator served before; it now serves a bare uuid, which still fails the shape assertion) and 20261212T221239Z-lightsail-getdisksnapshots-getdisks-and-getkeypairs-serve-a-zonal.md. Their recorded keys embed earlier runs' generated resource names, which differ every run, so these ten clusters resolve to no owner and would otherwise be closed without being re-run. Fixing the shared support-code helper closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 71 fixtures replayed, steps_total 561, steps_passed 514, steps_mismatched 47, steps_errored 0, steps_blocked 0, score_pct 91.6, emulator_up true ("/__admin/health answered 200 and the :43481 data listener accepts"), bootstrap_signal false. 21 divergence clusters, every one service=lightsail; 5 are owned by an open issue, none is stub-blocked. The 10 clusters below are net-new (owned_by empty, stub_path empty), each expected 200 / actual 200, verdict mismatch.

1. GetDisk — lightsail-disk-and-snapshot-listing-lifecycle#task#3, affected_count 10. Detail: "$.disk.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '72849343-85a7-244a-bbc4-1b6446365f72')". Divergence key: service=lightsail|GetDisk|status=200->200|keys=$.disk.supportCode.
2. GetDiskSnapshot — lightsail-disk-and-snapshot-listing-lifecycle#task#6, affected_count 3. Detail: "$.diskSnapshot.supportCode: value_mismatch (expected '<shaped-not-asserted>', got 'eb5c3bc4-3d6f-4913-f87e-8a060831ba48')".
3. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4. Detail: "$.disks[name=\"sim2real-probe-lsdk-15794667\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got 'bd254d78-8afe-8b89-d6ec-b96427c9f2e2')" — the disk name in the path is this run's generated name.
4. GetBuckets — lightsail-bucket-created-at-epoch-seconds#task#2, affected_count 4. Detail: "$.buckets[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '19ba6b6c-d630-08ed-9622-2ae478aae177')".
5. GetCertificates — lightsail-certificate-alternative-name-count-limit#task#4, affected_count 3. Detail: "$.certificates[0].certificateDetail.supportCode: value_mismatch (expected '<shaped-not-asserted>', got 'acb791f6-8a37-46b3-116a-4838317fd79c')".
6. GetAlarms — lightsail-instance-alarm-put-update-delete#task#5, affected_count 2. Detail: "$.alarms[0].supportCode: value_mismatch (expected '<shaped-not-asserted>', got 'ea53ea4c-92dd-1f39-d8ea-ce0883a85f58')".
7. GetInstance — lightsail-instance-reboot-returns-to-running#task#7, affected_count 4. Detail: "$.instance.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '63ac1b54-f37c-b18d-649a-070843dde6d1')".
8. GetKeyPair — lightsail-key-pair-created-at-epoch-seconds#task#2, affected_count 2. Detail: "$.keyPair.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '78c85796-fccc-11ff-7838-aa2fc692d2c1')".
9. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3. Detail: "$.keyPairs[name=\"sim2real-probe-lskp-764ba95d\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '78c85796-fccc-11ff-7838-aa2fc692d2c1')" — the same stored record as cluster 8, confirming the value is minted once in state and copied into both projections.
10. GetStaticIp — lightsail-static-ip-account-listing-membership#task#2, affected_count 3. Detail: "$.staticIp.supportCode: value_mismatch (expected '<shaped-not-asserted>', got '2d74292e-be4d-bcd6-4a34-9148c9aaec22')".

Every uuid above is this run's value; the requirement the recordings assert is the member's form. Model citations, all from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Bucket.supportCode (NonEmptyString, pattern \S, "The support code for a bucket..."), Alarm.supportCode, KeyPair.supportCode, StaticIp.supportCode (string, "The support code. Include this code in your email to support..."), plus the matching supportCode members on Disk, DiskSnapshot, Instance and Certificate.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the ten steps under Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#3 and #task#6, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-bucket-created-at-epoch-seconds#task#2, lightsail-certificate-alternative-name-count-limit#task#4, lightsail-instance-alarm-put-update-delete#task#5, lightsail-instance-reboot-returns-to-running#task#7, lightsail-key-pair-created-at-epoch-seconds#task#2 and #task#3, lightsail-static-ip-account-listing-membership#task#2.
3. Causes 1-3 by hand: CreateDisk, CreateDiskSnapshot from it, then GetDisk, GetDiskSnapshot and GetDisks — each record's supportCode is the record's own internal uuid.
4. Cause 4 by hand: CreateBucket, then GetBuckets — the bucket's supportCode is the bucket record's uuid.
5. Cause 5 by hand: CreateCertificate, then GetCertificates — certificateDetail.supportCode is the certificate record's uuid.
6. Cause 6 by hand: CreateInstances, PutAlarm against it, then GetAlarms — the alarm's supportCode is the alarm record's uuid.
7. Cause 7 by hand: CreateInstances, then GetInstance — instance.supportCode is the instance record's uuid.
8. Causes 8-9 by hand: CreateKeyPair, then GetKeyPair and GetKeyPairs — both views serve the same uuid as supportCode.
9. Cause 10 by hand: AllocateStaticIp, then GetStaticIp — staticIp.supportCode is the static-IP record's uuid.
10. In every case the response is HTTP 200 with the correct structure; only the supportCode value is of a form AWS never serves.
