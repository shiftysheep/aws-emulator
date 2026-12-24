Issue-Source: trace-sweep-divergence
Issue-Trace: network-security-manager-rule-tag-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-security-manager-rule-tag-lifecycle network-security-manager-scope-and-template-tag-lifecycle
Issue-Shape-Id: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Key: network-security-manager|ListTagsForResource|2xx->2xx|$.tags.sim2real
Issue-Key: network-security-manager|ListTagsForResource|2xx->2xx|$.tags.team
Issue-Finder-Service: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Trace-Services: com.amazonaws.networksecuritymanager#PiccoloCustomerAPIService
Issue-Commit: 24314592b79a92c4e07677de5cf4ca7c51c133b2

# network-security-manager tag writes never reach the entity record, so ListTagsForResource reports only create-time tags

> _Note: this issue was identified against the code base at commit `24314592b79a92c4e07677de5cf4ca7c51c133b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two net-new causes, both in the network-security-manager tag plane: a tag added to an existing entity after its create is never visible to a subsequent read, so ListTagsForResource answers 200 with a tag map that is missing every key the lifecycle added, for every taggable entity type this service holds (Rule, Template, Policy, Scope, Deployment). The emulator's ListTagsForResource handler itself is implemented and reads the entity record's own tags (services/service-com-amazonaws-networksecuritymanager-piccolocustomerapiservice/src/ops/list_tags_for_resource.rs via state::tags_of_resource); what is missing is any writer for that field other than the create handlers, so the map a read returns is frozen at whatever the create carried. The replay report separately marks this service's TagResource and UntagResource as unimplemented scaffold stubs and files those stub issues itself; this issue is the READ-side divergence those stubs leave behind, which the report flags as net-new and owned by nothing, and it is what must still be true once a writer exists: a tag written through the tag plane must be in the next read's map.

Cause 1 of 2: ListTagsForResource omits a tag added to an existing Rule.
  AWS: Smithy: TagResource (POST /tags/{resourceArn}, success 204) is documented "Adds or overwrites the specified tags on the given resource", with required members resourceArn (Arn, length 20..1010) and tags (TagMap, length ..200); ListTagsForResource (GET /tags/{resourceArn}, success 200) returns output member tags (TagMap). The two operations address the same resource by the same ARN, so after a successful TagResource the key/value it carried is present in the next ListTagsForResource tags map, alongside any tags the resource's create already held. AWS answers 200 with the complete tag set.
  Emulator: the recorded step reads the rule's tags after the lifecycle added one and the emulator answers 200 with the key absent: detail "$.tags.sim2real: missing (expected 'probe', got None)". Expected status 200, actual status 200 — only the body diverges; the added key is simply not in the map. No tag write ever lands on crate::state::Rule.tags, which CreateRule populates once (from input.tags) and nothing updates thereafter.
  Why: a client that tags a rule and then reads its tags back sees its own write missing. Tag-driven clients (cost allocation, tag-conditioned authorization, inventory reconciliation, any read-after-write assertion in a deploy script) conclude the tag was never applied and either retry forever or treat the resource as untagged, while the emulator reports the resource as existing and healthy.
  Fix: the tag plane's write path for this service — src/ops/tag_resource.rs (and src/ops/untag_resource.rs for the removal half) must mutate the resolved entity record's tags through the one store crate::state::tags_of_resource reads, so a write and the read agree on one copy of the tag set. No change is needed in list_tags_for_resource.rs itself.
  Traces: network-security-manager-rule-tag-lifecycle#task#3.

Cause 2 of 2: ListTagsForResource omits a tag added to an existing Scope and to an existing Template.
  AWS: same modeled contract as Cause 1 — TagResource/ListTagsForResource are bound to the generic resourceArn, not to one entity type, so the behavior holds identically for a Scope ARN and a Template ARN. After the tag plane accepts a write for either, the following read returns 200 with that key present.
  Emulator: the two recorded reads in this fixture — one per entity type — both answer 200 with the key absent: detail "$.tags.team: missing (expected 'sim2real-probe', got None)". This is the same omission as Cause 1 reached through two more of the five arms of state::tags_of_resource (scope_by_identifier, template_by_identifier), which confirms the gap is the absent writer and not one entity's resolution: every arm returns the record's create-time map.
  Why: as Cause 1, and additionally a client cannot work around it per entity type — no taggable entity in this service retains a post-create tag, so the whole tag plane reads as write-only-at-create.
  Fix: the same write path as Cause 1; whatever record resolution tags_of_resource performs for a read must be performed by the write so all five entity arms are covered by one implementation rather than one per op.
  Traces: network-security-manager-scope-and-template-tag-lifecycle#task#5, network-security-manager-scope-and-template-tag-lifecycle#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 84.3%, 83 steps, 13 mismatched) reported two mismatch clusters for service=network-security-manager, operation=ListTagsForResource, both with empty stub_path and empty owned_by:

1) fixture network-security-manager-rule-tag-lifecycle, step task#3
   divergence_key: service=network-security-manager|ListTagsForResource|status=200->200|keys=$.tags.sim2real
   expected_status 200, actual_status 200
   detail: $.tags.sim2real: missing (expected 'probe', got None)
   affected: network-security-manager-rule-tag-lifecycle#task#3

2) fixture network-security-manager-scope-and-template-tag-lifecycle, step task#5
   divergence_key: service=network-security-manager|ListTagsForResource|status=200->200|keys=$.tags.team
   expected_status 200, actual_status 200
   detail: $.tags.team: missing (expected 'sim2real-probe', got None)
   affected: network-security-manager-scope-and-template-tag-lifecycle#task#5, network-security-manager-scope-and-template-tag-lifecycle#task#7

Expected (AWS): 200 with the tags map containing every key the resource carries, including keys added after create — the key name and value come from the TagResource request, not from the recording.
Actual (emulator): 200 with a tags map that contains only the keys the entity's create carried; post-create keys are absent.

Supporting code in the checkout: src/ops/list_tags_for_resource.rs returns state.tags_of_resource(resourceArn) (implemented, 200/404 both correct); src/state/tags.rs reads Rule/Template/Policy/Scope/Deployment .tags; src/ops/create_rule.rs line 282 sets tags from input.tags; src/ops/tag_resource.rs and src/ops/untag_resource.rs are still '//! SCAFFOLDED, NOT IMPLEMENTED' and return Scaffolded::not_implemented, so no other site writes that field.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the corpus: replay_wire_corpus().
2. Cause 1 — replay fixture network-security-manager-rule-tag-lifecycle: create a rule, add a tag to it through the tag plane (POST /tags/{ruleArn}), then at step task#3 read GET /tags/{ruleArn}. The response is 200 but the added key is absent from $.tags.
3. Cause 2 — replay fixture network-security-manager-scope-and-template-tag-lifecycle: create a scope and a template, tag each through the tag plane, then read GET /tags/{scopeArn} at task#5 and GET /tags/{templateArn} at task#7. Both are 200 with the added key absent from $.tags.
4. In both cases a GET /tags/{arn} issued immediately after the entity's create returns exactly the create-time tags, confirming the read path works and only post-create writes are lost.
