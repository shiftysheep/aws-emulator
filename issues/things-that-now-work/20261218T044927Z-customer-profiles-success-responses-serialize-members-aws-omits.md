Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-ccp-traj-create-input-mistakes
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-ccp-traj-create-input-mistakes customer-profiles-ccp-traj-duplicate-then-dedupe customer-profiles-ccp-traj-search-request-mistakes customer-profiles-ccp-traj-search-then-create customer-profiles-ccp-traj-wrong-field-then-update customer-profiles-ccp-traj-wrong-region customer-profiles-ccp-traj-wrong-search-key customer-profiles-get-profile-recommendations-refuses-a-recommender-the-domain-never-held customer-profiles-profile-key-add-is-searchable-and-delete-removes-it customer-profiles-search-recommendations-refuses-a-recommender-the-domain-never-held customer-profiles-batch-get-profile-mixed-valid-invalid customer-profiles-segment-definition-list-membership-and-delete customer-profiles-create-event-trigger-roundtrip customer-profiles-segment-definition-created-at-as-epoch-seconds customer-profiles-segment-definition-delete-and-not-found customer-profiles-segment-definition-delete-lifecycle
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|SearchProfiles|2xx->2xx|$.Items[*].Attributes
Issue-Key: customer-profiles|BatchGetProfile|2xx->2xx|$.Profiles[*].Attributes
Issue-Key: customer-profiles|GetSegmentMembership|2xx->2xx|$.Profiles[*].Profile.Attributes
Issue-Key: customer-profiles|CreateEventTrigger|2xx->2xx|$.EventTriggerLimits
Issue-Key: customer-profiles|GetEventTrigger|2xx->2xx|$.EventTriggerLimits
Issue-Key: customer-profiles|DeleteSegmentDefinition|2xx->2xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 3a0e71c2c5937ff3987ce6f4c549e90663f1e306

# customer-profiles success responses serialize members AWS omits and drop members AWS returns

> _Note: this issue was identified against the code base at commit `3a0e71c2c5937ff3987ce6f4c549e90663f1e306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProfiles

## Description
Six net-new causes in the customer-profiles response serializers/state: three operations emit an empty map for an unset optional member, two drop a modeled structure the request supplied, and one invents an output member AWS leaves unset. This issue bundles 6 causes; all six must be closed before submitting.

Cause 1 of 6 — SearchProfiles emits Attributes as {} for profiles that have no attributes (fixture customer-profiles-ccp-traj-create-input-mistakes, step task#8).
AWS: a Profile with no custom attributes omits the `Attributes` member from the serialized Profile entirely; the member is absent, not an empty object. Smithy: Profile.Attributes targets the `Attributes` map, optional with no default and no @required, so an unset map is not serialized (restJson1 omits unset optional members).
Emulator: serializes "Attributes": {} on every profile in $.Items.
Why: a client that distinguishes "attributes never set" (member absent / null after deserialization) from "attributes present but empty" gets the wrong answer, and strict response-shape comparisons see a member AWS never sends.
Fix: the Profile serializer used by the SearchProfiles handler — omit empty/unset optional maps instead of emitting {}.
Traces: customer-profiles-ccp-traj-create-input-mistakes#task#8 plus 12 further steps across customer-profiles-ccp-traj-duplicate-then-dedupe, -search-request-mistakes, -search-then-create, -wrong-field-then-update, -wrong-region, -wrong-search-key, customer-profiles-get-profile-recommendations-refuses-a-recommender-the-domain-never-held#task#3, customer-profiles-profile-key-add-is-searchable-and-delete-removes-it#task#4, customer-profiles-search-recommendations-refuses-a-recommender-the-domain-never-held#task#3.

Cause 2 of 6 — BatchGetProfile emits Attributes as {} (fixture customer-profiles-batch-get-profile-mixed-valid-invalid, step task#3).
AWS: same rule as cause 1 — $.Profiles[*].Attributes is absent when the profile has no attributes. Smithy: BatchGetProfile output Profiles targets ProfileList (the same Profile shape).
Emulator: emits "Attributes": {} in $.Profiles[0].
Why: as cause 1; the defect is in a second code path, so fixing SearchProfiles alone does not close it.
Fix: the Profile serializer used by the BatchGetProfile handler.
Traces: customer-profiles-batch-get-profile-mixed-valid-invalid#task#3.

Cause 3 of 6 — GetSegmentMembership emits Profile.Attributes as {} (fixture customer-profiles-segment-definition-list-membership-and-delete, step task#6).
AWS: same rule — $.Profiles[*].Profile.Attributes is absent for an attribute-less profile. Smithy: GetSegmentMembership output Profiles targets Profiles, whose members embed the same Profile shape.
Emulator: emits "Attributes": {} inside each nested Profile.
Why: as cause 1, on the segment-membership path.
Fix: the nested Profile serializer used by the GetSegmentMembership handler.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#6, customer-profiles-segment-definition-list-membership-and-delete#task#7.

Cause 4 of 6 — CreateEventTrigger drops EventTriggerLimits from its response (fixture customer-profiles-create-event-trigger-roundtrip, step task#3).
AWS: the CreateEventTrigger response echoes the EventTriggerLimits the request supplied, as a structure with `Periods` (each period carrying Unit, Value, MaxInvocationsPerProfile and Unlimited) and `EventExpiration`. Smithy: CreateEventTrigger input and output BOTH bind EventTriggerLimits -> EventTriggerLimits{EventExpiration: optionalLong, Periods: Periods @length 1..4}.
Emulator: omits $.EventTriggerLimits from the 200 response even though the request set it.
Why: a client that reads back the limits it just configured (to confirm, render or diff them) sees none, and concludes the trigger is unlimited.
Fix: the CreateEventTrigger handler's state write plus its response serializer — EventTriggerLimits must be persisted and echoed.
Traces: customer-profiles-create-event-trigger-roundtrip#task#3.

Cause 5 of 6 — GetEventTrigger drops EventTriggerLimits (fixture customer-profiles-create-event-trigger-roundtrip, step task#4).
AWS: GetEventTrigger returns the stored EventTriggerLimits structure for a trigger created with limits. Smithy: GetEventTrigger output binds EventTriggerLimits -> EventTriggerLimits.
Emulator: omits $.EventTriggerLimits, confirming the limits are not held in state at all rather than merely missing from the create response.
Why: the configured invocation limits are unreadable for the lifetime of the trigger, so any client driving trigger configuration round-trips loses them.
Fix: the event-trigger state record (store EventTriggerLimits) and the GetEventTrigger response serializer.
Traces: customer-profiles-create-event-trigger-roundtrip#task#4.

Cause 6 of 6 — DeleteSegmentDefinition returns a Message AWS does not set (fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#5).
AWS: a successful DeleteSegmentDefinition returns 200 with no `Message` member. Smithy: DeleteSegmentDefinitionResponse.Message is an OPTIONAL string1To1000 (@length 1..1000) — modeled but, per the recording, left unset for this operation (recorded behavior only).
Emulator: returns "Message": "Deleted".
Why: a client that treats a present Message as a service remark, or compares the response shape strictly, sees a field AWS never sends on this path.
Fix: the DeleteSegmentDefinition handler's response construction — leave Message unset.
Traces: customer-profiles-segment-definition-created-at-as-epoch-seconds#task#5, customer-profiles-segment-definition-delete-and-not-found#task#4, customer-profiles-segment-definition-delete-lifecycle#task#5, customer-profiles-segment-definition-list-membership-and-delete#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator:

1) SearchProfiles, 200 vs 200: $.Items[0].Attributes type_mismatch (expected None, got {}) — 13 affected steps.
2) BatchGetProfile, 200 vs 200: $.Profiles[0].Attributes type_mismatch (expected None, got {}).
3) GetSegmentMembership, 200 vs 200: $.Profiles[0].Profile.Attributes type_mismatch (expected None, got {}) — 2 affected steps.
4) CreateEventTrigger, 200 vs 200: $.EventTriggerLimits missing — expected {'EventExpiration': None, 'Periods': [{'MaxInvocationsPerProfile': 10, 'Unit': 'DAYS', 'Unlimited': False, 'Value': 1}]}, got None.
5) GetEventTrigger, 200 vs 200: $.EventTriggerLimits missing — same expected structure, got None.
6) DeleteSegmentDefinition, 200 vs 200: $.Message type_mismatch (expected None, got 'Deleted') — 4 affected steps.

(The Periods values above are the request's own limit configuration echoed back; the requirement is that the structure supplied in the request is stored and returned, not these particular numbers.)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: customer-profiles-ccp-traj-create-input-mistakes step task#8 — POST /domains/{d}/profiles/search for a profile created without attributes; inspect $.Items[0] for an "Attributes": {} member.
4. Cause 2: customer-profiles-batch-get-profile-mixed-valid-invalid step task#3 — POST /domains/{d}/batch-get-profiles; inspect $.Profiles[0].Attributes.
5. Cause 3: customer-profiles-segment-definition-list-membership-and-delete step task#6 — POST /domains/{d}/segments/{name}/membership; inspect $.Profiles[0].Profile.Attributes.
6. Causes 4 and 5: customer-profiles-create-event-trigger-roundtrip steps task#3 and task#4 — POST /domains/{d}/event-triggers/{name} with EventTriggerLimits.Periods set, then GET the same trigger; $.EventTriggerLimits is absent from both responses.
7. Cause 6: customer-profiles-segment-definition-created-at-as-epoch-seconds step task#5 — DELETE /domains/{d}/segment-definitions/{name}; the 200 body carries "Message": "Deleted".
