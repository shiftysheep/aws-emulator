Issue-Source: trace-sweep-divergence
Issue-Trace: iot-thing-type-list-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-thing-type-list-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|ListThingTypes|2xx->2xx|$.thingTypes[*]
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 2accf9b3c323cd03545f884cf35a996da61ec6b3

# iot ListThingTypes reports a thing type's searchableAttributes in request order instead of the order AWS reports

> _Note: this issue was identified against the code base at commit `2accf9b3c323cd03545f884cf35a996da61ec6b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListThingTypes

## Description
ONE net-new cause in an iot SUCCESS response (HTTP 200 on both sides, no error path involved). Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

=== Cause 1 of 1: the thingTypes entry's thingTypeProperties.searchableAttributes is served in a different order than AWS reports ===

AWS: Smithy ListThingTypes (GET /thing-types, @paginated over thingTypes -> ThingTypeList of ThingTypeDefinition). ThingTypeDefinition.thingTypeProperties -> ThingTypeProperties, whose searchableAttributes -> SearchableAttributes is a plain list (member AttributeName, len 0..128, pattern ^[a-zA-Z0-9_.,@/:#-]+$); the list carries no @uniqueItems and the model documents it only as "A list of searchable thing attribute names", so the model states nothing about ordering — recorded behavior only. The recording shows AWS listing a thing type's searchable attributes in an order that is NOT the order the CreateThingType request supplied them in: for the probe type created in this fixture AWS reports them ascending by attribute name (['model','serial']) while the create request's order is the reverse. Hypothesis: AWS normalizes searchableAttributes into a canonical (name-ascending) order when it stores a thing type, and reports that normalized order from every reader. The attribute NAMES are request values; the ORDER is the service's own normalization and is what diverges.

Emulator: returns 200 with the same attribute names in the order the create request listed them (['serial','model'] for this fixture), i.e. untouched insertion order, so the listed entry does not equal AWS's ThingTypeDefinition for the same type. The order comes from state: ThingTypeConfiguration.searchable_attributes is a Vec populated straight from ThingTypeProperties.searchable_attributes on create, and RegisteredThingType::properties() clones it as-is.

Why: a client that compares the thing type it reads back against the configuration it declared — drift detection in CDK/CloudFormation/Terraform-style tooling, or any assertion that the searchable-attribute list equals the intended list — sees an inequality on every read, because list order is part of JSON list equality. A client that indexes searchableAttributes positionally reads a different attribute than AWS would hand it.

Fix: the thing-type state (services/service-com-amazonaws-iot-awsiotservice/src/state.rs, ThingTypeConfiguration/From<ThingTypeProperties> and RegisteredThingType::properties) must normalize a thing type's searchable attributes to the order AWS reports them in when the record is written, so that every reader answers that order. The ordering must be applied in state, not in the ListThingTypes handler alone: ops/list_thing_types.rs::thing_type_definition and DescribeThingType read the same properties() accessor, and the two must not drift.

Traces: iot-thing-type-list-lifecycle#task#3 (only member of the cluster).

No open issue owns this cluster (replay reports owned_by empty, stub_path empty). The open iot read-response issue 20261217T153115Z-iot-read-responses-diverge-getcommand-omits-namespace-job.md covers other 200-response members (GetCommand.namespace, DescribeJob counters, GetTopicRuleDestination.statusReason) and carries no replay key for this fixture/step; 20261217T122250Z-iot-listthingtypes-stub.md is resolved (it only stood the operation up) and does not cover its fidelity.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 1461 passed, 97 mismatched, 23 divergence clusters, score 93.8%. This cluster is verdict=mismatch, expected_status 200 / actual_status 200, affected_count 1, stub_path empty, owned_by empty.

iot-thing-type-list-lifecycle#task#3, ListThingTypes, 200 vs 200, key $.thingTypes[0]:
  $.thingTypes[0]: missing (expected {'thingTypeArn': 'arn:aws:iot:<region>:<account>:thingtype/<name>', 'thingTypeMetadata': {'creationDate': '<shaped-not-asserted>', 'deprecated': False, 'deprecationDate': None}, 'thingTypeName': '<name>', 'thingTypeProperties': {'mqtt5Configuration': None, 'searchableAttributes': ['model', 'serial'], 'thingTypeDescription': 'sim2real probe thing type'}}, got {'thingTypeName': '<name>', 'thingTypeArn': 'arn:aws:iot:<region>:<account>:thingtype/<name>', 'thingTypeProperties': {'thingTypeDescription': 'sim2real probe thing type', 'searchableAttributes': ['serial', 'model']}, 'thingTypeMetadata': {'deprecated': False, 'creationDate': <epoch seconds>}})
  $.thingTypes[0]: extra (same pair, reported from the other side)

thingTypes is a list, so the harness diffs the whole element rather than per member; reading the element member by member, the ONLY wire difference is the searchableAttributes order:
  expected searchableAttributes = ['model', 'serial']   (AWS)
  actual   searchableAttributes = ['serial', 'model']   (emulator, the create request's order)
thingTypeName and thingTypeArn are identical; thingTypeDescription is identical; thingTypeMetadata.deprecated is False on both sides; creationDate is a per-run timestamp the fixture asserts by shape only. The expectation's 'deprecationDate': None and 'mqtt5Configuration': None are the SDK's rendering of members AWS did not emit for a non-deprecated type with no MQTT 5 configuration — restJson1 omits absent optional members, which is what the emulator does, so those keys are NOT a divergence and the emulator must not start emitting explicit nulls for them.

## Steps to Reproduce
Against the emulator's data listener with any sigv4 credentials (replay iot-thing-type-list-lifecycle#task#3 to confirm):
1. iot.create_thing_type(thingTypeName=<name>, thingTypeProperties={'thingTypeDescription': <text>, 'searchableAttributes': ['serial', 'model']}) — note the attribute order given, reverse-alphabetical.
2. iot.list_thing_types(thingTypeName=<name>) -> 200. Read thingTypes[0].thingTypeProperties.searchableAttributes: the emulator answers ['serial', 'model'] (the request's order). AWS answers ['model', 'serial'] for the same create.
3. iot.describe_thing_type(thingTypeName=<name>) reads the same stored record through the same accessor, so a fix applied only in the listing would make the two readers disagree — check both after fixing.
