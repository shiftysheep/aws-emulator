Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-dataset-group-tag-set-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-dataset-group-tag-set-lifecycle personalize-dataset-group-tag-untag-round-trip personalize-solution-version-stop-and-delete
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListTagsForResource|2xx->2xx|$.tags[*]
Issue-Key: personalize|ListSolutionVersions|2xx->2xx|$.solutionVersions[*].status
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: d8f0926dcb1ba40c2ed7a5181aea334cd1fb5040

# Personalize tag and solution-version reads serve pre-mutation state

> _Note: this issue was identified against the code base at commit `d8f0926dcb1ba40c2ed7a5181aea334cd1fb5040`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
A mutation that the fixture accepts is never reflected in the LIST read that follows it: the list operation keeps serving the resource exactly as it was created. Two read paths are affected — ListTagsForResource (tag set) and ListSolutionVersions (solution-version status). 4 causes, each with its own fixture and step.

Cause 1 of 4: ListTagsForResource after a TagResource that both OVERWRITES an existing tag key and ADDS a new one.
AWS: TagResource takes resourceArn + tags and applies them as an upsert onto the resource's existing tag set — a key already present takes the submitted value, a key not present is added (Smithy: TagResource input resourceArn (Arn, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) + tags (Tags, len 0..200), output is empty; ListTagsForResource output member `tags` (Tags)). The following ListTagsForResource therefore reports the MERGED set: every key the resource was created with, with any value the tag call replaced, plus every key the tag call added.
Emulator: ListTagsForResource answers HTTP 200 with only the tag set the dataset group was created with — the overwritten key still carries its create-time value and the newly added key is absent entirely. In the replayed step the key the tag call re-valued came back with the create-time value instead of the submitted one, and the added key came back missing. The cause is that TagResource is still an unimplemented scaffold answering HTTP 501 NotImplemented, so no tag write ever reaches the store ListTagsForResource reads.
Why: a client cannot tag a Personalize resource at all after creation. Tag-driven cost allocation, access control and inventory all read back the creation-time tags, so a caller that re-tags a dataset group and then re-reads it sees its change silently discarded rather than refused.
Fix: implement the TagResource handler so it upserts into the per-resource tag map in the Personalize state store that ListTagsForResource reads.
Traces: personalize-dataset-group-tag-set-lifecycle#task#5. Handler: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/tag_resource.rs (SCAFFOLDED marker at line 4; handle returns Scaffolded::not_implemented at line 158), read path services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_tags_for_resource.rs.

Cause 2 of 4: ListTagsForResource re-read later in the same tag lifecycle, after the tag set has been narrowed to the pair the caller set.
AWS: the second read of the same resource reports exactly the tag set the last accepted TagResource/UntagResource pair left behind — the re-valued key plus the added key, and nothing the caller removed.
Emulator: HTTP 200 carrying the create-time tag set unchanged (the create-time value for the key the caller re-valued, and the create-time companion key the caller removed in place of the key it added). Same root cause as Cause 1 — the tag mutations are 501 scaffolds.
Why: the divergence is not transient; it persists for the whole lifecycle, so no amount of polling lets a client observe its own tag state.
Fix: same as Cause 1, plus the UntagResource handler (below).
Traces: personalize-dataset-group-tag-set-lifecycle#task#7 (cluster also covers personalize-dataset-group-tag-untag-round-trip#task#5).

Cause 3 of 4: ListTagsForResource after UntagResource removes the create-time keys.
AWS: UntagResource takes resourceArn + tagKeys and deletes exactly those keys from the resource's tag set (Smithy: UntagResource input resourceArn + tagKeys (TagKeys, len 0..200), output empty; errors InvalidInputException 400, ResourceInUseException 409, ResourceNotFoundException 404, TooManyTagKeysException 400). The following ListTagsForResource reports only the keys that survive — in this round trip, only the single key the caller added after the removal.
Emulator: HTTP 200 still reporting the create-time key/value, with the surviving added key absent. UntagResource is likewise an unimplemented scaffold answering HTTP 501 NotImplemented, so no key is ever removed.
Why: a tag can never be removed from a Personalize resource; a caller that untags a key to drop an environment or cost-center marker keeps the old marker forever and has no error telling it so.
Fix: implement the UntagResource handler to delete the named keys from the same per-resource tag map.
Traces: personalize-dataset-group-tag-untag-round-trip#task#7. Handler: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/untag_resource.rs (SCAFFOLDED marker at line 4).

Cause 4 of 4: ListSolutionVersions still reports a stopped solution version as ACTIVE.
AWS: after StopSolutionVersionCreation is accepted for a solution version, that version's status becomes "CREATE STOPPED" and EVERY read of it reports that status, including the list projection (Smithy: StopSolutionVersionCreation input solutionVersionArn, empty output, idempotent; ListSolutionVersions output solutionVersions -> SolutionVersionSummary.status, the same Status string whose documented lifecycle includes CREATE STOPPED).
Emulator: ListSolutionVersions answers HTTP 200 with the version's status still "ACTIVE" — the stop never reached the stored record, so the list projection reports a stopped training run as a completed one.
Why: a client that enumerates a solution's versions to find which training runs were aborted sees none; an aborted version looks trainable and deployable.
Fix: the StopSolutionVersionCreation handler's state transition — once it writes CREATE STOPPED into the stored solution-version record, the ListSolutionVersions summariser picks it up.
Traces: personalize-solution-version-stop-and-delete#task#19. Related but NOT covering this: open issue 20261209T092121Z-personalize-delete-stop-and-update-mutations-never-reach.md files the same stop defect as observed through DescribeSolutionVersion only (its replay keys are all DescribeSolution/DescribeSolutionVersion/DescribeDataset), and open issue 20261214T190246Z-personalize-stopsolutionversioncreation-stub.md files the stub itself; neither carries this ListSolutionVersions step, so this list-projection divergence must be re-replayed and closed here.

## Evidence
Cause 1 — personalize-dataset-group-tag-set-lifecycle#task#5 ListTagsForResource, expected 200 / actual 200: $.tags[0] expected {tagKey 'env', tagValue 'staging'} (the value submitted by the preceding TagResource), actual {tagKey 'env', tagValue 'test'} (the create-time value); $.tags[2] expected {tagKey 'cost-center', tagValue '4100'} (the key the TagResource added), actual missing. Fixed text of the contract: the response's tags list must equal the resource's current tag set; 'env'/'staging'/'cost-center'/'4100' are values taken from the request, not part of the requirement.
Cause 2 — personalize-dataset-group-tag-set-lifecycle#task#7 ListTagsForResource, 200/200: expected [{env, staging}, {cost-center, 4100}], actual [{env, test}, {team, recs}] — i.e. the create-time pair. Cluster also contains personalize-dataset-group-tag-untag-round-trip#task#5 with the identical expected/actual shape.
Cause 3 — personalize-dataset-group-tag-untag-round-trip#task#7 ListTagsForResource, 200/200: expected [{owner, data-team}] (the only key surviving the UntagResource), actual [{env, test}] (a create-time key the UntagResource named for removal).
Cause 4 — personalize-solution-version-stop-and-delete#task#19 ListSolutionVersions, 200/200: $.solutionVersions[0].status expected 'CREATE STOPPED', actual 'ACTIVE'.
Supporting source state: TagResource and UntagResource both still carry the '//! SCAFFOLDED, NOT IMPLEMENTED' marker and return Scaffolded::not_implemented (HTTP 501), so neither tag write can reach state.

## Steps to Reproduce
1. Create a Personalize dataset group with tags (e.g. env/test, team/recs). Call TagResource on its ARN re-valuing an existing key and adding a new one, then ListTagsForResource (personalize-dataset-group-tag-set-lifecycle#task#5): the response still carries the create-time value for the re-valued key and omits the added key. Observe TagResource itself answering HTTP 501 NotImplemented.
2. Re-read the same resource later in the lifecycle (personalize-dataset-group-tag-set-lifecycle#task#7, personalize-dataset-group-tag-untag-round-trip#task#5): the create-time tag set is still what comes back.
3. Call UntagResource with the create-time tag keys, then TagResource with one new key, then ListTagsForResource (personalize-dataset-group-tag-untag-round-trip#task#7): the removed key is still reported and the added key is absent.
4. Create a solution version, call StopSolutionVersionCreation on it, then call ListSolutionVersions for the owning solution (personalize-solution-version-stop-and-delete#task#19): solutionVersions[0].status is 'ACTIVE' instead of 'CREATE STOPPED'.
