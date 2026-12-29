Issue-Source: trace-sweep-divergence
Issue-Trace: s3-configuration-deletes-and-low-coverage-writes
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-configuration-deletes-and-low-coverage-writes
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|status
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 configuration deletes swap NoSuchConfiguration and InvalidConfigurationId

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucketInventoryConfiguration

## Description
This bundle carries 4 causes sharing one fault: the bucket sub-configuration delete handlers have the two refusal classes exactly inverted — a well-formed id that names no configuration is answered as a malformed id, and a malformed id is answered as a missing configuration. The same inversion appears for both the inventory and the intelligent-tiering configuration deletes, so it is one shared classifier used by both.

AWS (shared by all four causes): Smithy: DeleteBucketInventoryConfiguration, DELETE /{Bucket}?inventory with required httpQuery 'id' -> InventoryId; success code 204. DeleteBucketIntelligentTieringConfiguration is bound the same way on ?intelligent-tiering. Recorded behavior distinguishes two refusals: (a) an id that is syntactically acceptable but names no stored configuration -> 404 with Error.Code 'NoSuchConfiguration' and Error.Message 'The specified configuration does not exist.'; (b) an id that is not a legal configuration id -> 400 with Error.Code 'InvalidConfigurationId' and Error.Message 'The specified configuration id is invalid.' Both messages are entirely fixed text with no request- or state-derived parts.

Cause 1 of 4: DeleteBucketInventoryConfiguration for an absent configuration returns 400 InvalidConfigurationId instead of 404 NoSuchConfiguration.
Emulator: status 400 with Error.Code 'InvalidConfigurationId' / 'The specified configuration id is invalid.' where 404 NoSuchConfiguration / 'The specified configuration does not exist.' is required.
Why: 'absent' and 'malformed' demand opposite client actions. A delete-if-exists flow that treats 404 as success (the normal idempotent teardown) sees a 4xx client error it must surface, so cleanup code fails; and a caller told its id is invalid will rewrite a perfectly legal id.
Fix: the DeleteBucketInventoryConfiguration handler's id resolution — look the id up in the bucket's inventory-configuration state and classify a miss as 404 NoSuchConfiguration.
Traces: s3-configuration-deletes-and-low-coverage-writes#task#14.

Cause 2 of 4: DeleteBucketInventoryConfiguration for a malformed id returns 404 NoSuchConfiguration instead of 400 InvalidConfigurationId.
Emulator: status 404 with Error.Code 'NoSuchConfiguration' / 'The specified configuration does not exist.' where 400 InvalidConfigurationId / 'The specified configuration id is invalid.' is required.
Why: this is the mirror image and is the more damaging direction — a client that treats 404 as 'already gone' silently accepts a request it never validated, so a typo'd or injected configuration id is reported as a successful teardown.
Fix: same handler — validate the id's form before the lookup and refuse 400 InvalidConfigurationId.
Traces: s3-configuration-deletes-and-low-coverage-writes#task#16.

Cause 3 of 4: DeleteBucketIntelligentTieringConfiguration for an absent configuration returns 400 InvalidConfigurationId instead of 404 NoSuchConfiguration.
Emulator: identical inversion to Cause 1 on the intelligent-tiering sub-resource.
Why: as Cause 1, for intelligent-tiering teardown.
Fix: the DeleteBucketIntelligentTieringConfiguration handler's id resolution (same shared classifier as the inventory path).
Traces: s3-configuration-deletes-and-low-coverage-writes#task#29.

Cause 4 of 4: DeleteBucketIntelligentTieringConfiguration for a malformed id returns 404 NoSuchConfiguration instead of 400 InvalidConfigurationId.
Emulator: identical inversion to Cause 2 on the intelligent-tiering sub-resource.
Why: as Cause 2 — a malformed id is reported as an already-absent configuration.
Fix: the DeleteBucketIntelligentTieringConfiguration handler's id-form validation.
Traces: s3-configuration-deletes-and-low-coverage-writes#task#31.

## Evidence
Cause 1 — DeleteBucketInventoryConfiguration, fixture s3-configuration-deletes-and-low-coverage-writes step task#14: status expected 404, got 400; $.Error.Code expected 'NoSuchConfiguration', got 'InvalidConfigurationId'; $.Error.Message expected 'The specified configuration does not exist.', got 'The specified configuration id is invalid.'

Cause 2 — DeleteBucketInventoryConfiguration, same fixture step task#16: status expected 400, got 404; $.Error.Code expected 'InvalidConfigurationId', got 'NoSuchConfiguration'; $.Error.Message expected 'The specified configuration id is invalid.', got 'The specified configuration does not exist.'

Cause 3 — DeleteBucketIntelligentTieringConfiguration, same fixture step task#29: status expected 404, got 400; $.Error.Code expected 'NoSuchConfiguration', got 'InvalidConfigurationId'; $.Error.Message expected 'The specified configuration does not exist.', got 'The specified configuration id is invalid.'

Cause 4 — DeleteBucketIntelligentTieringConfiguration, same fixture step task#31: status expected 400, got 404; $.Error.Code expected 'InvalidConfigurationId', got 'NoSuchConfiguration'; $.Error.Message expected 'The specified configuration id is invalid.', got 'The specified configuration does not exist.'

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Causes 1 and 2: fixture s3-configuration-deletes-and-low-coverage-writes, steps task#14 and task#16 — DELETE /{Bucket}?inventory&id=<legal-but-unknown-id> then with <malformed-id>; compare status, Error.Code and Error.Message against the recorded 404 NoSuchConfiguration / 400 InvalidConfigurationId pair.
3. Causes 3 and 4: same fixture, steps task#29 and task#31 — the same two requests against ?intelligent-tiering.
