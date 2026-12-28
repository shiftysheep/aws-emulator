Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-job-run-and-session-name-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-job-run-and-session-name-bounds databrew-recipe-publish-missing-and-tag-round-trip databrew-ruleset-lifecycle-and-tags
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|StopJobRun|4xx->4xx|$.Message
Issue-Key: databrew|ListTagsForResource|2xx->2xx|$.Tags.stage
Issue-Key: databrew|ListTagsForResource|4xx->4xx|$.message
Issue-Key: databrew|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: f4abd2af84b95ce169d4bf02704957bea0a0fe2d

# databrew: 3 net-new causes — tag reads and not-found refusals report the wrong identifier, sentence and tag set

> _Note: this issue was identified against the code base at commit `f4abd2af84b95ce169d4bf02704957bea0a0fe2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopJobRun

## Description
Three net-new wire divergences in the DataBrew emulator, all of them a response path reporting something other than what the service reports for that request: a refusal that names the wrong request field, a tag READ that cannot see any tag written after create, and a tag-plane refusal worded as a resource sentence where the recording words it generically. ALL THREE causes must be closed before this issue is submitted.

Cause 1 of 3 — StopJobRun's missing-job refusal names the request's Name where the recording names its RunId (fixture databrew-job-run-and-session-name-bounds, step task#4).
AWS: Smithy (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json): StopJobRun POST /jobs/{Name}/jobRun/{RunId}/stopJobRun binds BOTH Name (JobName, len 1..240, @required @httpLabel) and RunId (JobRunId, len 1..255, @required @httpLabel); modeled errors ResourceNotFoundException (HTTP 404, member Message) and ValidationException (400). The model does not state the message text, so: recorded behavior only. The recorded 404 answers Message in the definite-article predicate form — fixed text "The job " + " wasn't found", no terminating period — and its ONE variable part is filled from the request's RunId path label, NOT from the Name label. In the replayed step the request's Name is the per-run probe job name and its RunId is the fixture's canned run identifier, and the recorded Message names the canned run identifier, so the slot is demonstrably fed by RunId.
Emulator: answers 404 ResourceNotFoundException with the right form but the Name label substituted: expected Message "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found", actual "The job sim2real-probe-databrew-nojob-026ad434 wasn't found" (those two literals are this run's filler/generated values and are not the requirement — WHICH path label fills the slot is). services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/stop_job_run.rs passes &input.name into crate::state::not_found_message_stated_by(Self::NAME, "Job", ..) at the job-miss branch, and the form row ("StopJobRun","Job",NotFoundForm::ArticlePredicate) in SITE_NOT_FOUND_FORMS (src/state.rs) is already correct — only the interpolated value is wrong.
Why: the message is the only place a 404 says which identifier failed to resolve. A client stopping a run is told the JOB NAME it supplied wasn't found where AWS names the RUN ID, so operators and log-matching retry logic re-resolve the wrong half of the pair, and message assertions written against AWS fail.
Fix: the StopJobRun handler's not-found refusal (ops/stop_job_run.rs, the !store.jobs.contains_key(&input.name) branch) — it must name the request's RunId label in the article-predicate sentence, keeping the form and the absence of a terminating period. NOTE this message has flip-flopped: it is a REGRESSION of the already-resolved 20261213T080344Z-databrew-stopjobrun-not-found-message-names-the-job (which required the RunId) re-broken by 20261219T022738Z-databrew-2-net-new-causes-describedataset-omits-the (which argued for the Name on the premise that the recording's Name carried the jr_ value). The live replay refutes that premise: the emulator's own output proves input.name is the probe name, so the jr_ value in the recorded Message can only have come from RunId. Pin the behavior with a test so the next pass does not flip it back.
Traces: databrew-job-run-and-session-name-bounds#task#4.

Cause 2 of 3 — no tag written after a resource is created is ever visible: ListTagsForResource reports no `stage` key for a recipe and for a ruleset that carry one (fixture databrew-recipe-publish-missing-and-tag-round-trip, steps task#6 and task#8; fixture databrew-ruleset-lifecycle-and-tags, steps task#13 and task#15).
AWS: Smithy: ListTagsForResource GET /tags/{ResourceArn} -> 200 with Tags (TagMap, len 1..200, key TagKey len 1..128, value TagValue len 0..256); TagResource POST /tags/{ResourceArn} with Tags @required; UntagResource removes TagKeys. A tag the tag plane writes onto a DataBrew resource is reported by that resource's tag listing, so the round trip TagResource -> ListTagsForResource reports the written key with its written value, for every kind that carries an ARN (recipe and ruleset here). The recorded 200 carries Tags.stage = "released".
Emulator: answers 200 but with the key absent — replay detail "$.Tags.stage: missing (expected 'released', got None)" — on four steps across two fixtures and two resource kinds. Root cause in this checkout: ops/tag_resource.rs and ops/untag_resource.rs are still unimplemented scaffolds that return crate::scaffolded::Scaffolded::not_implemented(..) (501), so NOTHING ever mutates a stored tag map after the create; src/state/tagged_resources.rs tags_of(..) reads the record's own map and src/state.rs has no tags_of_mut, and the only writer is the create path (e.g. ops/create_recipe.rs stores crate::state::stored_tags(input.tags.as_ref())). ListTagsForResource itself is implemented correctly and faithfully reports the empty map by omitting the member (wire_tags), so the read is not where the value is lost.
Why: tags silently vanish. A client that tags a recipe/ruleset and then reads its tags back — cost allocation, tag-based access control, drift detection, or any tag-driven deployment check — is told the resource is untagged, and a tag-conditioned flow concludes the resource was never tagged instead of surfacing an error. Unlike a bare 501 on TagResource, this failure is SILENT at the read: the 200 looks authoritative.
Fix: the tag plane's write path and the state it must reach — implement ops/tag_resource.rs and ops/untag_resource.rs against the same resource resolution ListTagsForResource uses (state/tagged_resources.rs addressed_resource + a tags_of_mut counterpart of tags_of covering all six ResourceKind variants), so a written tag lands in the record map every read already answers from. Keep the 400-on-a-non-DataBrew-ARN and 404-on-an-unheld-resource classification ListTagsForResource already applies (and see cause 3 for that 404's wording). The two stub operations have their own stub issues filed by the replay (the clusters for the TagResource/UntagResource steps themselves carry a stub_path; this cluster does not); what is net-new here and owned by THIS cause is the round trip being unobservable through ListTagsForResource, which no open issue carries the replay key for.
Traces: databrew-recipe-publish-missing-and-tag-round-trip#task#6 (representative; the cluster also covers that fixture's task#8 and databrew-ruleset-lifecycle-and-tags#task#13 and #task#15).

Cause 3 of 3 — ListTagsForResource's 404 for an ARN addressing a resource this account does not hold is worded as a DataBrew per-kind resource sentence instead of the tag plane's generic one (fixture databrew-recipe-publish-missing-and-tag-round-trip, step task#9).
AWS: Smithy: ListTagsForResource models ResourceNotFoundException (HTTP 404, member Message) for an ARN whose resource is absent; the model documents only the error CLASS ("One or more resources can't be found.") and not the message, so: recorded behavior only. The recorded 404 for a well-formed DataBrew recipe ARN naming no held recipe carries its text under the lowercase key `message` and the sentence is entirely FIXED text — "Resource was not found" — with nothing interpolated from the request and no terminating period: the tag plane refuses about the ARN, it does not name the kind or the name the ARN carries.
Emulator: answers 404 with the per-kind DataBrew sentence instead — expected $.message 'Resource was not found', actual "Recipe sim2real-probe-databrew-absent-cf038c26 wasn't found." (the generated probe name is this run's value, not part of the requirement; what diverges is that the sentence interpolates the ARN's resource name and kind at all, and that it ends in a period). ops/list_tags_for_resource.rs builds that message with crate::state::not_found_message(addressed.kind.in_prose(), addressed.name), i.e. the kind-sentence form every resource-by-name lookup uses, which is not the form the tag plane's refusal was recorded in. The same step also reports $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException') — Hypothesis: the recorded tag-plane 404 does not carry the bare x-amzn-errortype value the emulator sets for it; the status and the message text above are the asserted requirement, the header is reported alongside them.
Why: a client reading tags off an ARN it holds from elsewhere (a tagging/cost tool, a reconciler) parses or matches the refusal text to tell "this ARN names nothing" from a service-side kind error; it gets a sentence AWS never sends for this path, and anything keyed on the fixed text mis-classifies the failure. The wrong form also leaks the addressed resource name into a message AWS keeps generic.
Fix: the ListTagsForResource handler's not-found refusal (ops/list_tags_for_resource.rs, the store.tags_of(&addressed) None branch) — refuse with the tag plane's own fixed sentence rather than crate::state::not_found_message's per-kind sentence, adding that wording to the one place the forms live (src/state.rs NotFoundForm / SITE_NOT_FOUND_FORMS) so the tag-plane sites cannot drift from each other, and leave every resource-by-name lookup's wording untouched. The 400 ValidationException for an ARN that addresses no DataBrew resource at all is unaffected and already correct.
Traces: databrew-recipe-publish-missing-and-tag-round-trip#task#9.

No open issue covers any of the three: the replay marked all three clusters with an empty stub_path and an empty owned_by. The nearest open databrew issues are about other operations entirely (UpdateProfileJob/UpdateRecipeJob type-mismatch classification, StartJobRun concurrent start, a PROFILE run held non-terminal, the CreateProfileJob/CreateRecipeJob SSE-KMS gap, the ListRecipes stub) and none carries these fixtures' replay keys; cause 1's two predecessors are both RESOLVED issues, which never cover a live failure.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 17 fixtures replayed, 202 steps, 192 passed, 10 mismatched, 0 errored, 0 blocked, 4 not_implemented, score 95.0%, bootstrap_signal false, 3 divergence clusters — ALL service=databrew, all with stub_path "" and owned_by [].

Cause 1 — fixture databrew-job-run-and-session-name-bounds, step task#4, operation StopJobRun, verdict mismatch, expected 404, actual 404.
  divergence_key: service=databrew|StopJobRun|status=404->404|keys=$.Message
  Expected $.Message: "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found"  (fixed text "The job " / " wasn't found", no period; variable part = the request's RunId path label)
  Actual   $.Message: "The job sim2real-probe-databrew-nojob-026ad434 wasn't found"  (same fixed text; variable part filled from the Name path label — the per-run generated probe job name)
  Replay detail: "$.Message: value_mismatch". Source: ops/stop_job_run.rs passes &input.name to crate::state::not_found_message_stated_by("StopJobRun", "Job", ..).

Cause 2 — fixture databrew-recipe-publish-missing-and-tag-round-trip, step task#6, operation ListTagsForResource, verdict mismatch, expected 200, actual 200; affected_count 4.
  divergence_key: service=databrew|ListTagsForResource|status=200->200|keys=$.Tags.stage
  Replay detail: "$.Tags.stage: missing (expected 'released', got None)"
  Cluster members: databrew-recipe-publish-missing-and-tag-round-trip#task#6, #task#8, databrew-ruleset-lifecycle-and-tags#task#13, #task#15 — i.e. a RECIPE ARN and a RULESET ARN, each read twice, neither reporting the tag.
  Source: ops/tag_resource.rs line ~155 and ops/untag_resource.rs line ~153 both return Scaffolded::not_implemented(..) (HTTP 501); src/state/tagged_resources.rs tags_of (lines 143-152) is read-only and has no mutable counterpart; ops/create_recipe.rs line 171 is the only writer of a recipe's tag map. The corpus' 4 not_implemented steps are consistent with the two tag writes in each of the two fixtures.

Cause 3 — fixture databrew-recipe-publish-missing-and-tag-round-trip, step task#9, operation ListTagsForResource, verdict mismatch, expected 404, actual 404.
  divergence_key: service=databrew|ListTagsForResource|status=404->404|keys=$.message,$headers.x-amzn-errortype
  Expected $.message: 'Resource was not found'  (all fixed text, nothing interpolated, no terminating period; note the lowercase `message` key in the recorded body)
  Actual   $.message: "Recipe sim2real-probe-databrew-absent-cf038c26 wasn't found."  (per-kind sentence: capitalised kind + the ARN's resource name + "wasn't found" + period)
  Replay detail: "$.message: value_mismatch" plus "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')".
  Source: ops/list_tags_for_resource.rs lines 166-176 build the message with crate::state::not_found_message(addressed.kind.in_prose(), addressed.name).

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus against trace set simparity-wire-aws-v1); all three steps below are in that corpus.

Cause 1 (databrew-job-run-and-session-name-bounds#task#4):
1. With no job stored under the name N, POST /jobs/{N}/jobRun/{R}/stopJobRun (StopJobRun) with any R within JobRunId's 1..255 bounds.
2. Observe HTTP 404 ResourceNotFoundException whose Message names N ("The job <Name> wasn't found"); AWS names R ("The job <RunId> wasn't found"), same fixed text, no terminating period.

Cause 2 (databrew-recipe-publish-missing-and-tag-round-trip#task#6, #task#8; databrew-ruleset-lifecycle-and-tags#task#13, #task#15):
1. CreateRecipe(Name=P) with no Tags (and, for the ruleset half, CreateRuleset over a dataset), then PublishRecipe.
2. TagResource(ResourceArn=<the recipe's ResourceArn>, Tags={stage: released}) — observe HTTP 501 from the scaffold stub.
3. GET /tags/{ResourceArn} (ListTagsForResource) — observe HTTP 200 whose body carries no Tags.stage (the member is omitted entirely for an empty map); AWS reports Tags.stage = "released".
4. Repeat with a ruleset ARN: same 200 with the tag missing.

Cause 3 (databrew-recipe-publish-missing-and-tag-round-trip#task#9):
1. GET /tags/{ResourceArn} (ListTagsForResource) for a well-formed DataBrew recipe ARN (arn:aws:databrew:<region>:<account>:recipe/<name>) naming a recipe this account does not hold.
2. Observe HTTP 404 with message "Recipe <name> wasn't found."; AWS answers the fixed, non-interpolated 'Resource was not found' (lowercase `message` key, no terminating period).
3. Re-replay all three fixtures/steps above to confirm the fix.
