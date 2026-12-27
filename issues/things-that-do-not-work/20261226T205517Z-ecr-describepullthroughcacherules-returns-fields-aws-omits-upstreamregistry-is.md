Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination ecr.pull-through-cache-rule-upstream-repository-prefix-read-back
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination|run#17|AssertionError|assert "upstreamRegistry" not in by_prefix[second_prefix], (
Issue-Key: ecr.pull-through-cache-rule-upstream-repository-prefix-read-back|run#13|AssertionError|assert described == {root_prefix: expected_root, named_prefix: expected_named}, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4ea51bb52efdecffae4571af88e51f80dd37753d

# ECR DescribePullThroughCacheRules returns fields AWS omits: upstreamRegistry is always echoed and updatedAt is reported on a never-updated rule (2 causes)

> _Note: this issue was identified against the code base at commit `4ea51bb52efdecffae4571af88e51f80dd37753d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePullThroughCacheRules

## Description
DescribePullThroughCacheRules serves a PullThroughCacheRule structure with two members populated that AWS leaves absent. Both are optional members of com.amazonaws.ecr#PullThroughCacheRule (neither is @required), so a client distinguishes "present" from "absent" and the emulator's extra keys are observable. Both causes live in the same place — the PullThroughCacheRule projection used by the DescribePullThroughCacheRules handler — but they are two independent field decisions and each must be closed separately.

Cause 1 of 2: upstreamRegistry is echoed back on Describe.
AWS: Smithy: PullThroughCacheRule.upstreamRegistry targets the UpstreamRegistry enum and is optional; recorded behavior only — the recordings show that AWS never returns an upstreamRegistry key from DescribePullThroughCacheRules, not even for a rule whose CreatePullThroughCacheRule request explicitly supplied upstreamRegistry (e.g. 'quay' alongside upstreamRegistryUrl 'quay.io', or an upstream of 'public.ecr.aws'). The create response in the same recordings also omits it, and the emulator already gets Create right — only the Describe projection diverges.
Emulator: every rule returned by DescribePullThroughCacheRules carries an upstreamRegistry key, derived from the upstream registry URL — 'quay' for a quay.io rule and 'ecr-public' for a public.ecr.aws rule — including for rules created without the member.
Why: a client that keys on the presence of upstreamRegistry (branching on whether a rule declares a named upstream source registry, or round-tripping a Describe result back into Create/Update) sees a member AWS never sets, and an exact comparison of a described rule against the rule as created never matches.
Fix: the PullThroughCacheRule response projection in the DescribePullThroughCacheRules handler of the ECR service — stop populating upstreamRegistry on the Describe path (matching what the Create path already does).
Traces: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination, ecr.pull-through-cache-rule-upstream-repository-prefix-read-back.

Cause 2 of 2: updatedAt is reported on a rule that has never been updated.
AWS: Smithy: PullThroughCacheRule.updatedAt targets UpdatedTimestamp and is documented as "the date and time ... when the pull through cache rule was last updated"; it is optional. Recorded behavior only — the recordings show AWS returning createdAt but NO updatedAt key for a freshly created rule that no UpdatePullThroughCacheRule call has touched.
Emulator: Describe returns updatedAt on every rule, set to the creation instant (the recorded responses show updatedAt equal to the rule's creation time for rules created moments earlier and never updated).
Why: a client reading updatedAt as "this rule has been modified since creation" — e.g. to decide whether a cached rule configuration is stale, or to display a last-modified column — concludes every rule has been updated. Exact-shape comparisons of a described rule against its create response also fail on the extra key.
Fix: the PullThroughCacheRule state/response projection behind DescribePullThroughCacheRules in the ECR service — track the last-update instant separately from the creation instant and emit updatedAt only once an Update has been applied.
Traces: ecr.pull-through-cache-rule-upstream-repository-prefix-read-back (the extra key is also visible in the response dumped by ecr.pull-through-cache-rule-create-defaults-and-describe-pagination).

Neither cause is covered by an already-filed issue: the open ECR pull-through issues (20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md, 20261225T035928Z-ecr-ecs-logs-a-pull-through-cache-repository--r3.md) are about mirroring/enforcement never happening and about the cache repository URI's registry authority, not about the control-plane read-back representation of the rule.

## Evidence
Cause 1 — ecr.pull-through-cache-rule-create-defaults-and-describe-pagination:
  AssertionError: expected Describe to still omit upstreamRegistry for the rule that explicitly supplied it on Create, got {'ecrRepositoryPrefix': '<prefix>', 'upstreamRegistryUrl': 'quay.io', 'createdAt': <ts>, 'registryId': '<account>', 'upstreamRepositoryPrefix': 'ROOT', 'upstreamRegistry': 'quay', 'updatedAt': <ts>}
  Expected (AWS): no 'upstreamRegistry' key at all.
  Actual (emulator): 'upstreamRegistry': 'quay'.
  Note the same Create call's response DID correctly omit the key — the assertion on `created` earlier in the check passed — so the divergence is Describe-only.

Causes 1 and 2 — ecr.pull-through-cache-rule-upstream-repository-prefix-read-back:
  CreatePullThroughCacheRule responses matched AWS exactly:
    {ecrRepositoryPrefix, registryId, upstreamRegistryUrl, upstreamRepositoryPrefix: 'ROOT'} and {..., upstreamRepositoryPrefix: 'docker'} (plus createdAt).
  DescribePullThroughCacheRules on the SAME two prefixes returned, per rule:
    {'ecrRepositoryPrefix': '<prefix>', 'upstreamRegistryUrl': 'public.ecr.aws', 'registryId': '<account>', 'upstreamRepositoryPrefix': 'ROOT'|'docker', 'upstreamRegistry': 'ecr-public', 'updatedAt': <ts == createdAt>}
  AssertionError: expected DescribePullThroughCacheRules to return both rules as created, got ...
  Expected (AWS): the described rule is field-for-field the created rule — no 'upstreamRegistry', no 'updatedAt'.
  Actual (emulator): two extra keys, 'upstreamRegistry' (value derived from the upstream URL) and 'updatedAt' (value equal to the creation timestamp).

The concrete prefixes, account id and timestamps above are per-run values filling the template; the requirement is the SET OF KEYS returned, which must not include upstreamRegistry, and must not include updatedAt until the rule has actually been updated.

## Steps to Reproduce
1. CreatePullThroughCacheRule(ecrRepositoryPrefix=<p1>, upstreamRegistryUrl='public.ecr.aws', upstreamRepositoryPrefix='ROOT').
2. CreatePullThroughCacheRule(ecrRepositoryPrefix=<p2>, upstreamRegistry='quay', upstreamRegistryUrl='quay.io', upstreamRepositoryPrefix='ROOT') — i.e. one rule that explicitly supplies upstreamRegistry.
3. DescribePullThroughCacheRules(ecrRepositoryPrefixes=[<p1>, <p2>]) (or page the unfiltered collection with maxResults=1).
4. Inspect each returned pullThroughCacheRules entry:
   - Cause 1: an 'upstreamRegistry' key is present ('ecr-public' / 'quay'); AWS returns no such key, for either rule.
   - Cause 2: an 'updatedAt' key is present and equals createdAt, although no UpdatePullThroughCacheRule has been called; AWS returns no 'updatedAt' for a never-updated rule.
5. Compare the Describe entry to the corresponding Create response (minus ResponseMetadata): on AWS they are identical; on the emulator the Describe entry has the two extra keys.
