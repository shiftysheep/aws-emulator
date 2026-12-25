Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.dedicated-ip-pool-name-outside-lowercase-charset-rejected sesv2.dedicated-ip-pool-name-over-64-characters-rejected sesv2.dedicated-ip-pool-reserved-default-name-rejected sesv2.cloudwatch-dimension-name-with-period-rejected sesv2.event-destination-ceiling-per-configuration-set-rejected
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.dedicated-ip-pool-name-outside-lowercase-charset-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: sesv2.dedicated-ip-pool-name-over-64-characters-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: sesv2.dedicated-ip-pool-reserved-default-name-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: sesv2.cloudwatch-dimension-name-with-period-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected the update to be refused, but it succeeded: {result!r}")
Issue-Key: sesv2.event-destination-ceiling-per-configuration-set-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: five control-plane validations accept input AWS refuses (dedicated IP pool name rules and reserved name, CloudWatch dimension name charset, event-destination ceiling)

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDedicatedIpPool

## Description
This issue bundles 5 net-new causes; all five must be closed before submitting. In every one the emulator answers HTTP 200 with an empty body where AWS refuses with 400, and the illegal resource is then persisted.

Cause 1 of 5: CreateDedicatedIpPool accepts a PoolName outside the lowercase charset.
AWS: Smithy CreateDedicatedIpPool POST /v2/email/dedicated-ip-pools, input {PoolName @required -> PoolName (string, no modelled pattern), Tags, ScalingMode}, errors AlreadyExistsException(400), BadRequestException(400), ConcurrentModificationException(500), LimitExceededException(400), TooManyRequestsException(429). The charset rule is service-side (recorded behavior only): a PoolName containing an upper-case letter or any character outside [a-z0-9_-] is refused HTTP 400 BadRequestException with the fixed message 'Pool names can contain lowercase letters, numbers, underscores (_) and hyphens (-). They can contain up to 64 characters.' - the sentence carries no request value - and no pool is created, while a lower-case name and a name containing '_' are accepted and appear in ListDedicatedIpPools.
Emulator: the create answers HTTP 200, empty body, and the illegal pool exists.
Why: a client validating pool naming through the API is told its name is fine and then fails against AWS; worse, a pool AWS cannot name ends up in state and can be referenced by a configuration set's SendingPoolName.
Fix: the CreateDedicatedIpPool handler's PoolName validation, ahead of inserting the pool into state.
Traces: sesv2.dedicated-ip-pool-name-outside-lowercase-charset-rejected.

Cause 2 of 5: CreateDedicatedIpPool accepts a PoolName longer than 64 characters.
AWS: the same recorded rule bounds the length: a 64-character name is accepted and listed, a 65-character name is refused HTTP 400 BadRequestException with the identical fixed sentence 'Pool names can contain lowercase letters, numbers, underscores (_) and hyphens (-). They can contain up to 64 characters.', creating nothing.
Emulator: the 65-character create answers HTTP 200, empty body, and the pool is created.
Why: same as Cause 1 - an over-long pool name is accepted here and rejected on AWS.
Fix: the same PoolName validation in the CreateDedicatedIpPool handler (length bound of 64 alongside the charset rule).
Traces: sesv2.dedicated-ip-pool-name-over-64-characters-rejected.

Cause 3 of 5: the reserved default pool name is accepted as a creatable pool, and reads back as one.
AWS: 'ses-default-dedicated-pool' is the pool SES routes standard dedicated IPs through when no pool is named; it is reserved. CreateDedicatedIpPool on that name is refused HTTP 400 BadRequestException 'Pool name describes either a shared or a default dedicated pool.' (fixed text, no request value), and GetDedicatedIpPool on it is refused with the SAME code and message. A neighbouring ordinary pool created in the same probe is unaffected and reads back with its own ScalingMode.
Emulator: CreateDedicatedIpPool on the reserved name answers HTTP 200, empty body, and the name becomes an ordinary pool.
Why: the emulator lets a caller shadow SES's own default routing pool, and a client probing whether the default pool is addressable gets the opposite answer.
Fix: the CreateDedicatedIpPool and GetDedicatedIpPool handlers - reject the reserved default/shared pool names before touching state.
Traces: sesv2.dedicated-ip-pool-reserved-default-name-rejected.

Cause 4 of 5: UpdateConfigurationSetEventDestination accepts a CloudWatch DimensionName containing a period.
AWS: Smithy CloudWatchDimensionConfiguration {DimensionName @required, DimensionValueSource @required, DefaultDimensionValue @required}; the DimensionName doc restricts it to ASCII letters, numbers, underscores and dashes. Recorded behavior: an update whose DimensionName is 'campaign.id' is refused HTTP 400 BadRequestException with the message 'Invalid dimension name <campaign.id>: only alphanumeric ASCII characters, "_", and "-" are allowed.' - the text outside the angle brackets is fixed, the bracketed token is the rejected DimensionName from the request - and the previously stored legal dimension name is left in place.
Emulator: the update answers HTTP 200 with an empty body and overwrites the stored destination with the illegal dimension name.
Why: a rejected update silently mutates live state, and metric dimensions AWS would never publish enter the emulator's event-publishing path.
Fix: the UpdateConfigurationSetEventDestination handler's EventDestinationDefinition validation, run before any mutation.
Related but not covering: open issue 20261217T072917Z-sesv2-cloudwatch-event-destination-dimension-validation-is-not.md describes the same family from the wire corpus; it does not carry this behavioral check id, which the suite reports as unowned.
Traces: sesv2.cloudwatch-dimension-name-with-period-rejected.

Cause 5 of 5: the ceiling of 10 event destinations per configuration set is not enforced.
AWS: CreateConfigurationSetEventDestination models LimitExceededException(400). Recorded behavior: a configuration set holds at most 10 event destinations (non-adjustable); the 11th create is refused HTTP 400 LimitExceededException with the fixed message 'Configuration set event destination limit exceeded.', the set still holds exactly the ten accepted destinations, and once one is deleted the previously refused destination is accepted.
Emulator: the 11th create answers HTTP 200 with an empty body and the destination is stored, so the set holds 11.
Why: a client that relies on the limit to size its event fan-out gets no error and builds an estate AWS will refuse; the wrong error class (none at all) also breaks limit-specific retry/backoff handling.
Fix: the CreateConfigurationSetEventDestination handler - count the set's existing destinations and refuse past the ceiling with LimitExceededException before inserting.
Traces: sesv2.event-destination-ceiling-per-configuration-set-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 - sesv2.dedicated-ip-pool-name-outside-lowercase-charset-rejected: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}}. Expected ('BadRequestException', 'Pool names can contain lowercase letters, numbers, underscores (_) and hyphens (-). They can contain up to 64 characters.').

Cause 2 - sesv2.dedicated-ip-pool-name-over-64-characters-rejected: AssertionError: the call was expected to be refused but returned {'HTTPStatusCode': 200, 'content-length': '2'}. Expected the same ('BadRequestException', 'Pool names can contain lowercase letters, numbers, underscores (_) and hyphens (-). They can contain up to 64 characters.') for a 65-character name; the 64-character name must be accepted and listed.

Cause 3 - sesv2.dedicated-ip-pool-reserved-default-name-rejected: AssertionError: the call was expected to be refused but returned {'HTTPStatusCode': 200, 'content-length': '2'}. Expected ('BadRequestException', 'Pool name describes either a shared or a default dedicated pool.') from CreateDedicatedIpPool(PoolName='ses-default-dedicated-pool') and the identical refusal from GetDedicatedIpPool on that name.

Cause 4 - sesv2.cloudwatch-dimension-name-with-period-rejected: AssertionError: expected the update to be refused, but it succeeded: {'HTTPStatusCode': 200, 'content-length': '2'}. Expected ('BadRequestException', 'Invalid dimension name <campaign.id>: only alphanumeric ASCII characters, "_", and "-" are allowed.') and the stored dimension name left at the legal value.

Cause 5 - sesv2.event-destination-ceiling-per-configuration-set-rejected: AssertionError: the call was expected to be refused but returned {'HTTPStatusCode': 200, 'content-length': '2'}. Expected ('LimitExceededException', 'Configuration set event destination limit exceeded.') for the 11th destination, the set still holding its ten, and the create succeeding after one slot is freed.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. Cause 1: CreateDedicatedIpPool(PoolName='SIM2REAL-Upper', ScalingMode='STANDARD') -> expect 400 BadRequestException with the pool-name rule sentence; also confirm an all-lowercase name and a name containing '_' are accepted and listed.
3. Cause 2: CreateDedicatedIpPool with a 64-character lowercase name (accepted, listed) and with a 65-character one (expect 400 BadRequestException, same sentence, nothing created).
4. Cause 3: CreateDedicatedIpPool(PoolName='ses-default-dedicated-pool') -> expect 400 BadRequestException 'Pool name describes either a shared or a default dedicated pool.'; GetDedicatedIpPool on the same name -> expect the identical refusal.
5. Cause 4: create a configuration set with a CloudWatch event destination whose DimensionName is 'campaign_id'; then UpdateConfigurationSetEventDestination with DimensionName 'campaign.id' -> expect 400 BadRequestException 'Invalid dimension name <campaign.id>: only alphanumeric ASCII characters, "_", and "-" are allowed.' and GetConfigurationSetEventDestinations still reporting 'campaign_id'.
6. Cause 5: create 10 event destinations on one configuration set (all accepted), then an 11th -> expect 400 LimitExceededException 'Configuration set event destination limit exceeded.' and the set unchanged; delete one and retry the 11th -> accepted.
