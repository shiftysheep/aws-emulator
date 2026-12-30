Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-events-put-records-property-checks-before-dataset-lookup
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-events-put-records-property-checks-before-dataset-lookup
Issue-Shape-Id: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Key: personalize-events|PutUsers|4xx->4xx|$.message
Issue-Key: personalize-events|PutItems|4xx->4xx|$.message
Issue-Key: personalize-events|PutActions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Trace-Services: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 511b1d820617fb2826069ca12b2dbbfc2cd85776

# Metadata puts resolve datasetArn before validating record properties, so a record with no properties is refused "Invalid datasetArn"

> _Note: this issue was identified against the code base at commit `511b1d820617fb2826069ca12b2dbbfc2cd85776`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutUsers

## Description
All three Amazon Personalize Events metadata puts (PutUsers, PutItems, PutActions) share one ingestion pass that resolves the request's `datasetArn` against the dataset registry FIRST and only then looks at the records in the batch. Amazon Personalize validates the submitted RECORD first: a record that carries no `properties` is refused with a per-operation, record-level sentence regardless of whether the `datasetArn` resolves. Because the emulator asks the target question first, every such request is answered with the unrelated field-level refusal of `datasetArn`, so the caller is told its ARN is wrong when what is wrong is the record. The status (400) and the error class (`InvalidInputException`) agree; only the message diverges, and the message is the only thing that distinguishes these two faults, since both are 400 `InvalidInputException`. There are three causes below, one per operation — all three are the SAME ordering fault in the one shared pass, and all three messages must be fixed, since each operation words the record-level refusal after its own record type.

Cause 1 of 4 — PutUsers (fixture personalize-events-put-records-property-checks-before-dataset-lookup, step task#1; same cluster also covers task#5 and task#6).
AWS: Smithy (com.amazonaws.personalizeevents) PutUsers input = {datasetArn: Arn @required @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$, users: UserList @required @length 1..10}; User = {userId @required @length 1..256, properties: SynthesizedJsonUserProperties @mediaType application/json @length 1..24000 @sensitive}; errors InvalidInputException(400), ResourceInUseException(409), ResourceNotFoundException(404). The model does not state refusal wording or refusal ORDER, so for those: recorded behavior only — the recording shows HTTP 400 with message "User properties needs to be specified." for a PutUsers whose submitted user carries no properties, answered WITHOUT regard to whether the `datasetArn` resolves. That message is wholly FIXED text ("User properties needs to be specified.") — it interpolates nothing from the request or from state, and in particular it does not echo the submitted ARN, the userId, or the member path.
Emulator: answers HTTP 400 with message "Invalid datasetArn" (the crate's INVALID_DATASET_ARN_MESSAGE), because the pass resolves the dataset before it ever reads the records. It also has no presence rule for `properties` at all: a record whose properties are absent is carried as `None` through the pass, so once the ARN does resolve such a record is accepted instead of refused.
Why: a client that sent a well-formed, resolvable ARN and an incomplete user record is told its `datasetArn` is invalid. It retries or rebuilds the ARN, which can never fix the call, and never learns that the user record is missing its metadata map; conversely, once the ARN resolves, an empty user is silently ingested and the dataset gains a row AWS would have rejected.
Fix: the shared ingestion pass, `ingest_metadata_records` / `put_metadata_records` in the service's state module — the record-level `properties` check must run before `state.dataset_mut(dataset_arn)`, and the missing presence rule for `properties` must be added with the operation's own wording.

Cause 2 of 4 — PutItems (fixture personalize-events-put-records-property-checks-before-dataset-lookup, step task#2).
AWS: Smithy PutItems input = {datasetArn @required, items: ItemList @required @length 1..10}; Item = {itemId @required, properties: SynthesizedJsonItemProperties @mediaType application/json @length 1..32000 @sensitive}; same three modeled errors. Recorded behavior only for wording/order: HTTP 400, message "Item properties needs to be specified." — fixed text, nothing interpolated — answered before any dataset resolution.
Emulator: HTTP 400 with "Invalid datasetArn".
Why: same as Cause 1, for an item batch: the caller is pointed at the ARN member instead of the item record it must repair.
Fix: same shared ingestion pass; the Items kind renders "Item properties needs to be specified."

Cause 3 of 4 — PutActions (fixture personalize-events-put-records-property-checks-before-dataset-lookup, step task#3).
AWS: Smithy PutActions input = {datasetArn @required, actions: ActionList @required @length 1..10}; Action = {actionId @required, properties: SynthesizedJsonActionProperties @mediaType application/json @length 1..32000 @sensitive}; same three modeled errors. Recorded behavior only for wording/order: HTTP 400, message "Action properties needs to be specified." — fixed text — answered before any dataset resolution.
Emulator: HTTP 400 with "Invalid datasetArn".
Why: same as Cause 1, for an action batch.
Fix: same shared ingestion pass; the Actions kind renders "Action properties needs to be specified."

Cause 4 of 4 — the documented ordering rule the pass states is itself wrong, which is what makes Causes 1-3 one root cause rather than three message typos. The crate's own doc comment on the shared pass asserts "The target is resolved FIRST, so a request that names an unusable (or busy) dataset and also carries an unusable record answers for the target rather than for the record: the stronger, more specific fault is the one the caller has to fix." The recording contradicts that for the properties-presence fault: Amazon Personalize answers for the RECORD. Fixing only the three messages while leaving the resolve-first rule in place reintroduces the divergence for every mixed request, so the rule and its comment must change with the code. (Representative replay binding for this cause is Cause 1's, task#1; its sibling steps task#5 and task#6 exercise the same ordering through PutUsers.)

Not covered by any open issue: 20261227T143705Z-personalize-events-putactions-validation--r2.md concerns how a dataset's TYPE is derived from an ARN segment, and 20261227T174752Z-personalize-events-putusers-maintainability.md concerns duplicated property-parsing code; neither states the order in which a metadata put asks its record question versus its target question, and neither carries these replay keys (the replay reports owned_by = [] for all three clusters).

## Evidence
Replay of trace set simparity-wire-aws-v1 (13 fixtures, 140 steps, 135 passed, 5 mismatched, 0 blocked, 0 errored; emulator_up = true, bootstrap_signal = false). Three mismatch clusters, all service "personalize-events", all on fixture personalize-events-put-records-property-checks-before-dataset-lookup, all with stub_path = "" and owned_by = []:

1. step task#1 (PutUsers), expected_status 400 / actual_status 400, detail: "$.message: value_mismatch (expected 'User properties needs to be specified.', got 'Invalid datasetArn')"; affected_count 3 — task#1, task#5, task#6.
2. step task#2 (PutItems), expected_status 400 / actual_status 400, detail: "$.message: value_mismatch (expected 'Item properties needs to be specified.', got 'Invalid datasetArn')".
3. step task#3 (PutActions), expected_status 400 / actual_status 400, detail: "$.message: value_mismatch (expected 'Action properties needs to be specified.', got 'Invalid datasetArn')".

Expected vs actual, per operation (status and error class match; only $.message diverges):
  PutUsers   expected 400 InvalidInputException "User properties needs to be specified."   / actual 400 "Invalid datasetArn"
  PutItems   expected 400 InvalidInputException "Item properties needs to be specified."   / actual 400 "Invalid datasetArn"
  PutActions expected 400 InvalidInputException "Action properties needs to be specified." / actual 400 "Invalid datasetArn"
Each expected message is entirely fixed text with no variable part; the actual message is the crate's fixed field-level refusal of a different member.

Code the behavior comes from — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:891-939, the single pass behind all three puts: line 900-902 resolves the target first ("let dataset = state.dataset_mut(dataset_arn).ok_or_else(|| MetadataPutError::InvalidInput(INVALID_DATASET_ARN_MESSAGE.to_string()))?"), with the records only read at lines 921-939, where an absent `properties` is passed through as `None` (lines 929-934) and no presence rule is applied. The refusal text is the constant at state.rs:754 ("pub const INVALID_DATASET_ARN_MESSAGE: &str = \"Invalid datasetArn\""). The order is stated deliberately in the doc comment at state.rs:848-853 ("The target is resolved FIRST ..."), and the suite pinning refusal order, src/state/metadata_put_target_refusal_order.rs, has no row in which a record-level properties fault meets an unresolvable ARN, so nothing in the crate pins the recorded order. Smithy evidence cited above comes from smithy_query on services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/smithy-model/com-amazonaws-personalizeevents-amazonpersonalizeevents.json (query="operation" for PutUsers,PutItems,PutActions and query="shape" for User,Item,Action).

## Steps to Reproduce
1. Boot the emulator and replay fixture personalize-events-put-records-property-checks-before-dataset-lookup (steps task#1, task#2, task#3; task#5 and task#6 exercise the PutUsers cluster again).
2. Or by hand, with NO dataset registered for the ARN: POST /users with {"datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/demo/USERS", "users": [{"userId": "user-1"}]} (a user carrying no `properties`). The emulator answers 400 InvalidInputException with message "Invalid datasetArn"; AWS answers 400 InvalidInputException with "User properties needs to be specified."
3. POST /items with {"datasetArn": "<same unregistered ARN with a /ITEMS segment>", "items": [{"itemId": "item-1"}]} -> emulator "Invalid datasetArn", AWS "Item properties needs to be specified."
4. POST /actions with {"datasetArn": "<same unregistered ARN with an /ACTIONS segment>", "actions": [{"actionId": "action-1"}]} -> emulator "Invalid datasetArn", AWS "Action properties needs to be specified."
5. Now register the dataset so the ARN resolves (state.lock().register_dataset(<arn>)) and repeat step 2: the emulator answers 200 and stores a user with no properties, where AWS still answers 400 "User properties needs to be specified." — showing the presence rule is absent, not merely ordered late.
