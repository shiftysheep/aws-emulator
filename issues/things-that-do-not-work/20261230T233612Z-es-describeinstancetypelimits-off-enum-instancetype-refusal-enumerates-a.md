Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-engine-version-and-instance-catalog
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeInstanceTypeLimits|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 13b30d66ce05f8348fb257221fc0e0b34b03c504

# es DescribeInstanceTypeLimits off-enum instanceType refusal enumerates a value set AWS does not publish

> _Note: this issue was identified against the code base at commit `13b30d66ce05f8348fb257221fc0e0b34b03c504`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypeLimits

## Description
On the es surface, the DescribeInstanceTypeLimits framework validation refusal for an instanceType that is not a member of the accepted instance-type set renders the right status, the right error class and the right sentence form, but the bracketed accepted-value set it enumerates is not the one the service publishes. 1 cause.

Cause 1 of 1: the off-enum `instanceType` label refusal enumerates the emulator's generated instance-type catalog instead of the service's accepted-value set.
  AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService): DescribeInstanceTypeLimits GET /2021-01-01/opensearch/instanceTypeLimits/{EngineVersion}/{InstanceType}, code 200; InstanceType is @httpLabel @required targeting the OpenSearchPartitionInstanceType enum, so a label that is not a member of that set is refused by request validation before the operation runs, with HTTP 400 and the framework constraint sentence "<N> validation error<s> detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<the service's accepted values>]". Fixed text: "validation error" / "detected: Value" / "failed to satisfy constraint: Member must satisfy enum value set:" and the bracketing. Variable parts taken from the request: the error count, the rejected value and the member name (here the input member bound to the label, reported as 'instanceType'). The bracketed list is NOT request-derived: it is the service's own accepted set. For that set's membership this is recorded behavior only — the on-disk model's OpenSearchPartitionInstanceType enum is a stale subset (it stops at the sixth-generation Graviton and t4g families and names no storage/compute-optimized OpenSearch families beyond or1), while the recorded refusal enumerates the families the service accepts today, so the recording, not the checked-in enum, is the authority for membership here.
  Emulator: HTTP 400 and the sentence's fixed text and request-derived parts are correct, but $.message diverges because the bracketed value set is the emulator's generated instance-type catalog rather than the service's published accepted set — it names types the service does not accept for the member and omits/reorders others. The divergence is reported on every off-enum instanceType, under replay key `service=es|DescribeInstanceTypeLimits|status=400->400|keys=$.message`.
  Why: the refusal is the only machine-readable statement of which instance types the call will accept. A client (or an operator) that parses the bracketed set to discover legal values, to build a retry with a supported type, or to validate a CreateDomain/UpdateDomainConfig sizing choice, is handed types the service will reject and is not shown types it would have accepted; any assertion on the refusal text fails.
  Fix: the es/opensearch DescribeInstanceTypeLimits request-validation refusal and the accepted-value set it renders — the instance-type catalog behind it in services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/instance_types.rs, which the refusal enumerates.
  Traces: es-engine-version-and-instance-catalog#task#5.

Previously-filed issues that do NOT cover this cluster: 20261220T042237Z-es-instance-type-catalog-diverges-listinstancetypedetails-rows-and.md is RESOLVED and its own resolution note records this replay key as residual and still diverging, so it covers nothing here; 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md is open but is about the or1/om2/or2/oi2 families being offered on every OpenSearch release in the catalog listings, not about the value set this refusal renders.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 811 steps, 123 mismatched):
- es-engine-version-and-instance-catalog#task#5 — DescribeInstanceTypeLimits, expected_status 400, actual_status 400, verdict mismatch, divergence_key `service=es|DescribeInstanceTypeLimits|status=400->400|keys=$.message`, owned_by [] (no open issue carries this replay key), stub_path "" (not a stub).
- detail: `$.message: value_mismatch (expected "1 validation error detected: Value 't9.nonexistent.search' at 'instanceType' failed to satisfy constraint: Member must satisfy enum value set: [m6g.xlarge.search, im4gn.8xlarge.search, m3.xlarge.search, r4.16xlarge.search, c6g.4xlarge.search, m5.xlarge.search, ... i8ge.12xlarge.search, oi2.4xlarge.search, om2.2xlarge.search, r8gd.medium.search, c8g.16xlarge.search, ...]")` — the recorded set is truncated by the replay reporter, and the emulator's rendered set is not disclosed; what the key states is that the status (400) and the error class match and ONLY $.message diverges, i.e. only the bracketed accepted-value set.
- Status 400, the sentence's fixed text, the echoed value and the member name 'instanceType' all agree with the recording; the single diverging element is the enumerated set.
- The rejected value in the recording ('t9.nonexistent.search') and the individual family names quoted above are the recording's values filling the message template; the requirement is the template plus the service's accepted-value set, not these literals.
- Model cross-check: smithy_query(operation="DescribeInstanceTypeLimits") confirms InstanceType @httpLabel @required -> OpenSearchPartitionInstanceType (enum) and errors BaseException(400)/ValidationException(400); smithy_query(shape="OpenSearchPartitionInstanceType") returns 103 values ending at t4g.medium.search, which does not include im4gn/i8ge/oi2/om2/r8gd/c8g families the recorded refusal enumerates — hence "recorded behavior only" for set membership.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from this checkout (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay wire fixture `es-engine-version-and-instance-catalog`, step `task#5`: GET /2021-01-01/opensearch/instanceTypeLimits/<EngineVersion>/<an instanceType that is not an accepted member, e.g. the recording's t9.nonexistent.search> against the es endpoint.
3. Observe HTTP 400 with the framework constraint sentence, then diff $.message against the recorded refusal: the fixed text, the echoed value and the member name 'instanceType' agree; the bracketed accepted-value set does not.
4. Repeat with any other off-enum instanceType — the same key `service=es|DescribeInstanceTypeLimits|status=400->400|keys=$.message` diverges, confirming the set, not the request echo, is the defect.
