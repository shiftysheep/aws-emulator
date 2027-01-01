Issue-Source: trace-sweep-divergence
Issue-Trace: fsx-create-file-cache-validation-precedence
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fsx-create-file-cache-validation-precedence
Issue-Shape-Id: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Key: fsx|CreateFileCache|4xx->4xx|$.Message
Issue-Key: fsx|CreateFileCache|4xx->4xx|$.__type
Issue-Key: fsx|CreateFileCache|4xx->4xx|$.InvalidSubnetId
Issue-Key: fsx|CreateFileCache|4xx->2xx|$.FileCache.DNSName
Issue-Key: fsx|CreateFileCache|4xx->2xx|$.Message
Issue-Key: fsx|CreateFileCache|4xx->2xx|$.__type
Issue-Key: fsx|CreateFileCache|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e

# fsx CreateFileCache validation is mis-ordered and incomplete: throughput tier and metadata capacity unchecked, capacity checked before network

> _Note: this issue was identified against the code base at commit `cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFileCache

## Description
CreateFileCache request validation in the fsx emulator diverges from AWS in four independent ways: two modelled checks are absent entirely, the surviving checks run in the wrong precedence relative to the network (subnet) check, and one check's message text is not AWS's. This issue bundles 4 causes; ALL FOUR must be closed.

Cause 1 of 4 — PerUnitStorageThroughput tier is never validated (fixture fsx-create-file-cache-validation-precedence, step task#3).
AWS: Smithy: CreateFileCache.LustreConfiguration -> CreateFileCacheLustreConfiguration.PerUnitStorageThroughput is @required, @range(min:12, max:1000), documented "The only supported value is 1000". A value inside the modelled range but not the supported tier is rejected at the application layer. Recorded behavior: HTTP 400, __type "BadRequest" (the model also binds InvalidPerUnitStorageThroughput, but the recording shows this class served as BadRequest), Message "Invalid throughput tier <PerUnitStorageThroughput> provided." — fixed text is "Invalid throughput tier " ... " provided."; the only variable part is the throughput value copied from the request's LustreConfiguration.PerUnitStorageThroughput (15 in this recording). This check runs BEFORE the subnet-existence check.
Emulator: returns HTTP 400 __type "InvalidNetworkSettings" with Message "The subnet ID '<id>' does not exist" for the same request — i.e. it has no throughput-tier check at all and falls through to the network check.
Why: a client that provisions with an unsupported throughput tier is told its networking is broken instead of its throughput, so it retries against a different subnet forever and never corrects the one field that is actually wrong; the error code it branches on (BadRequest vs InvalidNetworkSettings) is wrong too.
Fix: CreateFileCache's input validation, ahead of the network/subnet lookup.
Traces: fsx-create-file-cache-validation-precedence#task#3.

Cause 2 of 4 — the subnet-existence check runs AFTER the storage-capacity check (fixture fsx-create-file-cache-validation-precedence, step task#4).
AWS: Smithy: CreateFileCache errors include InvalidNetworkSettings, whose members are Message, InvalidSubnetId (pattern ^(subnet-[0-9a-f]{8,})$), InvalidSecurityGroupId, InvalidRouteTableId; doc "One or more network settings specified in the request are invalid." Recorded behavior: for a request naming a non-existent subnet AND an invalid StorageCapacity, AWS answers the network failure first: HTTP 400, __type "InvalidNetworkSettings", Message "The subnet ID '<SubnetId>' does not exist" (fixed text "The subnet ID '" ... "' does not exist", variable part is the subnet id taken from the request's SubnetIds), and the structured member InvalidSubnetId set to that same subnet id.
Emulator: returns __type "BadRequest" with the storage-capacity message and no InvalidSubnetId member — the capacity check pre-empts the network check, and the InvalidNetworkSettings payload member is never populated.
Why: callers that inspect InvalidSubnetId to point a user at the offending subnet get nothing, and validation order is observable contract: a client fixing errors in the order the service reports them fixes capacity first and then still fails on the subnet, doubling round trips and masking the real blocker.
Fix: CreateFileCache's handler — order the network/subnet resolution ahead of storage-capacity validation, and populate InvalidNetworkSettings.InvalidSubnetId in the serializer for that error.
Traces: fsx-create-file-cache-validation-precedence#task#4.

Cause 3 of 4 — the storage-capacity rejection message is not AWS's wording (fixture fsx-create-file-cache-validation-precedence, step task#5).
AWS: Smithy: CreateFileCache.StorageCapacity is @required @range(min:0,max:2147483647), so the real minimum is enforced at the application layer and reported as BadRequest. Recorded behavior: HTTP 400, __type "BadRequest", Message "Invalid storage capacity provided: <StorageCapacity> GiB. Minimum storage capacity for LUSTRE file systems with deployment type <DeploymentType>, per unit storage throughput <PerUnitStorageThroughput> and storage type <StorageType> is <minimum>." The fixed text is the two sentences and their connective wording; the variable parts are the requested StorageCapacity, the request's LustreConfiguration.DeploymentType, its PerUnitStorageThroughput, the resolved storage type, and the minimum those three imply (in this recording: 100, CACHE_1, 1000, SSD, 1200).
Emulator: same status and code but Message "Storage capacity 100 is invalid. Valid values are 1200 GiB, 2400 GiB, and increments of 2400 GiB." — different sentence, different structure, and it states a value-set rule rather than the deployment-type/throughput-derived minimum AWS reports.
Why: a message differing from AWS's wording breaks clients and operators that match on it, and it misstates the rule: AWS reports a minimum derived from deployment type, per-unit throughput and storage type, so a user told only about "increments of 2400" cannot reason about a different deployment configuration.
Fix: CreateFileCache's validation message template for storage capacity.
Traces: fsx-create-file-cache-validation-precedence#task#5.

Cause 4 of 4 — Lustre MetadataConfiguration.StorageCapacity is not validated; the cache is created instead (fixture fsx-create-file-cache-validation-precedence, step task#6).
AWS: Smithy: CreateFileCacheLustreConfiguration.MetadataConfiguration is @required and targets FileCacheLustreMetadataConfiguration, whose StorageCapacity is @required @range(min:0,max:2147483647) and documented "The only supported value is 2400 GiB." A value outside that is rejected. Recorded behavior: HTTP 400, __type "BadRequest", Message "Invalid Metadata storage capacity provided for LUSTRE cache type." — this message is entirely fixed text, with no variable part.
Emulator: answers HTTP 200 with a fully created FileCache (the replay also flags FileCache.DNSName as announcing a host the emulator is not reached on, which is a consequence of minting a cache that should never have existed). No error is raised.
Why: the most damaging class of divergence — an invalid request silently succeeds, so the emulator's state gains a cache AWS would have refused, and every later step of a client's workflow (describe, associate, delete, quota accounting) runs against a resource that cannot exist in AWS. A test suite asserting the rejection passes against AWS and fails against the emulator, or worse, passes here and breaks in production.
Fix: CreateFileCache's validation for LustreConfiguration.MetadataConfiguration.StorageCapacity, placed after the storage-capacity check per the recorded precedence, plus the BadRequest serializer path.
Traces: fsx-create-file-cache-validation-precedence#task#6.

No open issue covers these: the existing open fsx-related issues concern cloudformation resource registration, service-quotas rows, the DescribeStorageVirtualMachines stub, and backup recovery-point ARNs.

## Evidence
All four causes replayed from fixture fsx-create-file-cache-validation-precedence (service fsx, operation CreateFileCache).

task#3 — expected 400 __type 'BadRequest', Message 'Invalid throughput tier 15 provided.'; actual 400 __type 'InvalidNetworkSettings', Message "The subnet ID 'subnet-0a71c3d9e5b4f8206' does not exist".

task#4 — expected 400 __type 'InvalidNetworkSettings', Message "The subnet ID 'subnet-0a71c3d9e5b4f8206' does not exist", InvalidSubnetId 'subnet-0a71c3d9e5b4f8206'; actual 400 __type 'BadRequest', Message 'Storage capacity 100 is invalid. Valid values are 1200 GiB, 2400 GiB, and increments of 2400 GiB.', InvalidSubnetId absent (None).

task#5 — expected 400 __type 'BadRequest', Message 'Invalid storage capacity provided: 100 GiB. Minimum storage capacity for LUSTRE file systems with deployment type CACHE_1, per unit storage throughput 1000 and storage type SSD is 1200.'; actual 400 __type 'BadRequest', Message 'Storage capacity 100 is invalid. Valid values are 1200 GiB, 2400 GiB, and increments of 2400 GiB.'

task#6 — expected 400 __type 'BadRequest', Message 'Invalid Metadata storage capacity provided for LUSTRE cache type.'; actual 200 with a created FileCache (no __type, no Message; FileCache.DNSName flagged host_not_own).

Model basis (services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json): CreateFileCache errors = BadRequest, IncompatibleParameterError, InternalServerError, InvalidNetworkSettings, InvalidPerUnitStorageThroughput, MissingFileCacheConfiguration, ServiceLimitExceeded (all client errors at HTTP 400); InvalidNetworkSettings members Message/InvalidSubnetId/InvalidSecurityGroupId/InvalidRouteTableId; CreateFileCacheLustreConfiguration.PerUnitStorageThroughput @required @range(12,1000) 'only supported value is 1000'; FileCacheLustreMetadataConfiguration.StorageCapacity @required 'only supported value is 2400 GiB'.

Recorded precedence (AWS): throughput tier -> subnet existence -> storage capacity -> metadata storage capacity. Emulator precedence: storage capacity -> subnet existence, with no throughput-tier and no metadata-capacity check.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture fsx-create-file-cache-validation-precedence and compare steps task#3, task#4, task#5 and task#6 against the recorded responses.
3. task#3: POST CreateFileCache (FileCacheType LUSTRE) with LustreConfiguration.PerUnitStorageThroughput = 15 and a subnet id that does not exist -> expect 400 BadRequest 'Invalid throughput tier 15 provided.'; the emulator returns 400 InvalidNetworkSettings about the subnet.
4. task#4: POST CreateFileCache with a valid throughput tier (1000), a non-existent subnet id, and StorageCapacity 100 -> expect 400 InvalidNetworkSettings with Message "The subnet ID '<id>' does not exist" and InvalidSubnetId = '<id>'; the emulator returns 400 BadRequest about storage capacity with no InvalidSubnetId.
5. task#5: POST CreateFileCache with valid throughput and an existing subnet but StorageCapacity 100 -> expect 400 BadRequest with the 'Invalid storage capacity provided: ... Minimum storage capacity for LUSTRE file systems with deployment type ..., per unit storage throughput ... and storage type ... is ....' message; the emulator returns its own 'Storage capacity ... Valid values are ...' wording.
6. task#6: POST CreateFileCache with every other field valid but LustreConfiguration.MetadataConfiguration.StorageCapacity set to an unsupported value -> expect 400 BadRequest 'Invalid Metadata storage capacity provided for LUSTRE cache type.'; the emulator returns 200 and creates the cache.
7. Re-replay all four steps after the fix; all four must pass.
