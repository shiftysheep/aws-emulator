Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/1ecc5c1e-3d63-f749-024a-0d55cb0d7ebe"].location.availabilityZone
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-f64b2138"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b48ebc6c"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b48ebc6c"].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 5649e43a0b1c41d311eba788beee1ad0afaa8611

# lightsail GetDiskSnapshots, GetDisks and GetKeyPairs serve a zonal snapshot location and locally minted identity codes

> _Note: this issue was identified against the code base at commit `5649e43a0b1c41d311eba788beee1ad0afaa8611`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiskSnapshots, GetDisks, GetKeyPairs

## Description
3 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body-value divergences that share ONE fault: a lightsail list-read projection publishes an identity/location member whose VALUE the emulator synthesises locally (a support code assembled from the account id and the record's internal uuid, a key fingerprint rendered as a colon-separated hex digest) or copies from the wrong record (a disk snapshot's location zone copied from its source disk), so the status and the response shape are right but the member carries a value of a form AWS never publishes. A fixer MUST close all 3 causes below before submitting.

Cause 1 of 3 - GetDiskSnapshots reports the source disk's Availability Zone instead of the snapshot's regional scope (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7).
AWS: Smithy DiskSnapshot.location targets ResourceLocation, documented "The AWS Region and Availability Zone where the disk snapshot was created"; ResourceLocation.availabilityZone (target string) is documented "The Availability Zone. Follows the format us-east-2a (case-sensitive)" and regionName targets the RegionName enum. Recorded behavior: a Lightsail disk snapshot read back through GetDiskSnapshots carries location.availabilityZone = the fixed non-zonal token 'all', with regionName the Region the request was signed for. A disk snapshot is Region-scoped rather than zone-pinned, so 'all' is AWS's fixed token for that scope and is not a per-run value; the Region in the recording is this run's Region.
Emulator: location.availabilityZone is the zone of the disk the snapshot was taken from (this replay: 'us-west-2a', that run's disk zone). The snapshot record inherits the source disk's location when it is written and the list read serves the stored record verbatim.
Why: a client that reasons about where a snapshot can be restored sees a Region-wide snapshot as pinned to a single Availability Zone, so cross-zone restore and placement logic wrongly excludes it, and inventory that groups resources by zone files the snapshot under a zone AWS never reports for it.
Fix: the disk-snapshot record written by CreateDiskSnapshot (and the snapshot-copy path) in the lightsail service's state module must set location.availabilityZone to the regional token instead of copying the source disk's zone, and the snapshot read view behind GetDiskSnapshots/GetDiskSnapshot must serve that stored value.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7.

Cause 2 of 3 - GetDisks publishes supportCode as '<account id>/<resource uuid>' (fixture lightsail-disk-created-at-epoch-seconds, step task#4).
AWS: Smithy Disk.supportCode (target string) - "The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information." It is an OPAQUE support-lookup code. The fixture asserts this member's SHAPE rather than any literal (expected side is the shape placeholder '<shaped-not-asserted>'), and the emulator's value fails that shape assertion: AWS's code is not a composition of the caller's account id and the resource's own internal identifier.
Emulator: the listed disk's supportCode is the caller's 12-digit account id, a '/', and the disk's internal uuid (this replay: '000000000000/7e9c8be3-2bd6-d256-496e-41a773946a93'). The account id, the disk name in the assertion path and the uuid are all per-run values - the requirement is the FORM of the code, not that literal.
Why: a client that stores, displays or forwards the support code records a value in the wrong form; anything that treats the code as account-independent breaks; and the resource's internal uuid leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the lightsail state module (shared by every resource record) must produce AWS's opaque support-code form; the GetDisks projection then serves it unchanged from the stored record.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 3 of 3 - GetKeyPairs publishes an off-shape fingerprint alongside the same minted supportCode (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3).
AWS: Smithy KeyPair.fingerprint targets Base64 and is documented "The RSA fingerprint of the key pair"; KeyPair.supportCode is the same opaque support code as cause 2. The fixture asserts both members' SHAPE (expected side is the shape placeholder for each); AWS publishes the fingerprint in the modelled Base64 form, not as a hex digest with separators.
Emulator: fingerprint is a colon-separated hex digest (this replay: '5f:3a:f6:7b:a5:8e:e2:57:ea:2b:49:12:ba:3e:cc:29') and supportCode is '<account id>/<uuid>' (this replay: '000000000000/4e6225c6-f331-a25b-511a-571cb3e94fb8'); both fail the shape assertion. Both literals are per-run values - the requirement is the form.
Why: a client that compares the reported fingerprint against the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified; the support code is wrong exactly as in cause 2.
Fix: the key-pair record in the lightsail state module, as written by CreateKeyPair/ImportKeyPair, must store the fingerprint in the modelled Base64 form and use the corrected support-code helper; the GetKeyPairs projection serves both members from that record.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

All 3 clusters are 200 vs 200 body divergences: no HTTP status, error code or error message diverged for these three operations in this sweep, so no message-text requirement is at stake here.

Open issues that describe this fault family in prose but do NOT carry these replay keys, so none of them gates these three steps (every one of the three clusters is reported with owned_by empty): 20261212T164741Z-lightsail-response-projections-serve-locally-minted-member-values.md, 20261211T181217Z-lightsail-list-read-projections-mint-off-shape-supportcode.md, 20261211T140207Z-lightsail-disk-snapshot-zone-supportcode-and-key-pair.md, 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md and 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md - their recorded keys embed an EARLIER run's generated resource names and snapshot ARNs, which differ every run, so these clusters resolve to no owner and would otherwise be closed without being re-run. 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md concerns Operation.location on operation records (a different member on a different shape) and does not cover cause 1. Fixing the snapshot-location write and the support-code/fingerprint helpers closes those issues' corresponding causes too.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-86797966452a459cbef33c9ba1a324c4-1797111448320): steps_total 561, steps_passed 433, steps_mismatched 127, steps_errored 1, steps_blocked 0, score_pct 77.2, emulator_up true ("/__admin/health answered 200 and the :40671 data listener accepts"), bootstrap_signal false. 91 divergence clusters, every one service=lightsail; 88 are reported owned by open issues, none is stub-blocked, and the 3 below are net-new (owned_by empty, stub_path empty).

1. GetDiskSnapshots - fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7, expected 200 / actual 200, verdict mismatch. Detail: "$.diskSnapshots[arn=\"arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/1ecc5c1e-3d63-f749-024a-0d55cb0d7ebe\"].location.availabilityZone: value_mismatch (expected 'all', got 'us-west-2a')". The ARN and the zone literal are this run's values; the requirement is that a disk snapshot's location.availabilityZone is the regional token 'all' while regionName stays the request's Region.

2. GetDisks - fixture lightsail-disk-created-at-epoch-seconds, step task#4, expected 200 / actual 200, verdict mismatch. Detail: "$.disks[name=\"sim2real-probe-lsdk-f64b2138\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/7e9c8be3-2bd6-d256-496e-41a773946a93')" - the fixture asserts the member's SHAPE (hence the placeholder on the expected side) and the emulator's '<account id>/<uuid>' value fails it.

3. GetKeyPairs - fixture lightsail-key-pair-created-at-epoch-seconds, step task#3, expected 200 / actual 200, verdict mismatch. Detail: "$.keyPairs[name=\"sim2real-probe-lskp-b48ebc6c\"].fingerprint: value_mismatch (expected '<shaped-not-asserted>', got '5f:3a:f6:7b:a5:8e:e2:57:ea:2b:49:12:ba:3e:cc:29')" and "$.keyPairs[name=\"sim2real-probe-lskp-b48ebc6c\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/4e6225c6-f331-a25b-511a-571cb3e94fb8')".

Model citations, all from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: DiskSnapshot.location -> ResourceLocation ("The AWS Region and Availability Zone where the disk snapshot was created"), ResourceLocation.availabilityZone (string, "Follows the format us-east-2a (case-sensitive)") and ResourceLocation.regionName (RegionName enum); Disk.supportCode (string, opaque support-lookup code); KeyPair.supportCode (same) and KeyPair.fingerprint (target Base64, "The RSA fingerprint of the key pair").

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the three steps under Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-key-pair-created-at-epoch-seconds#task#3.
3. Cause 1 by hand: CreateDisk in an Availability Zone (e.g. us-west-2a), CreateDiskSnapshot from that disk, wait until the snapshot reaches available, then call GetDiskSnapshots - the snapshot's location.availabilityZone is the source disk's zone instead of the regional token 'all'. GetDiskSnapshot on the same snapshot shows the same value.
4. Cause 2 by hand: CreateDisk, then GetDisks - the listed disk's supportCode is the caller's account id, '/', and the disk's internal uuid rather than an opaque support code.
5. Cause 3 by hand: CreateKeyPair, then GetKeyPairs - the listed key pair's fingerprint is a colon-separated hex digest rather than the modelled Base64 form, and its supportCode has the same '<account id>/<uuid>' form; computing the RSA fingerprint of the returned public key never matches the reported value.
