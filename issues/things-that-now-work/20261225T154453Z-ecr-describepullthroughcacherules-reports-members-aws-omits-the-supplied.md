Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination ecr.pull-through-cache-rule-upstream-repository-prefix-read-back
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination|run#17|AssertionError|assert "upstreamRegistry" not in by_prefix[second_prefix], (
Issue-Key: ecr.pull-through-cache-rule-upstream-repository-prefix-read-back|run#13|AssertionError|assert described == {root_prefix: expected_root, named_prefix: expected_named}, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 590cd3142341111400f462dbb253e39c70f061c2

# ecr: DescribePullThroughCacheRules reports members AWS omits — the supplied upstreamRegistry is echoed back, and updatedAt is reported for a rule that was never updated

> _Note: this issue was identified against the code base at commit `590cd3142341111400f462dbb253e39c70f061c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePullThroughCacheRules

## Description
DescribePullThroughCacheRules serializes every member of the stored pull-through-cache-rule record, including two that real ECR leaves out of the response. The handler says so in its own module doc (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/ops/describe_pull_through_cache_rules.rs lines 9-12: "Every member of a reported rule is the stored record's, `upstreamRegistry` and `updatedAt` included"), so this is a deliberate representation choice that diverges from AWS. 2 causes.

Cause 1 of 2: `upstreamRegistry` is echoed back on Describe when the Create supplied it.
AWS: Smithy models PullThroughCacheRule.upstreamRegistry (target com.amazonaws.ecr#UpstreamRegistry, an enum) as an OPTIONAL member, and CreatePullThroughCacheRuleResponse likewise; the model therefore permits but does not require it. Recorded behavior only: real ECR never populates upstreamRegistry in either the CreatePullThroughCacheRule response or the DescribePullThroughCacheRules response, even for a rule created with upstreamRegistry explicitly supplied (e.g. upstreamRegistry="quay", upstreamRegistryUrl="quay.io"). The member is simply absent from the reported rule; the upstream identity a client can read back is upstreamRegistryUrl.
Emulator: CreatePullThroughCacheRule correctly omits it, but DescribePullThroughCacheRules reports it from the stored record, e.g. the described rule comes back as {'ecrRepositoryPrefix': <prefix>, 'upstreamRegistryUrl': 'quay.io', 'createdAt': <ts>, 'registryId': '000000000000', 'upstreamRepositoryPrefix': 'ROOT', 'upstreamRegistry': 'quay', 'updatedAt': <ts>} — the 'upstreamRegistry' key is present. (Values shown are from one run; the requirement is the key's ABSENCE, not any particular value.)
Why: a client that reconciles its declared pull-through configuration against what Describe reports sees a member AWS never returns. Config-drift detectors, CDK/CloudFormation drift comparisons and "desired vs actual" diffs that build the expected rule from the Create input will compare an AWS-shaped expectation against an emulator response carrying an extra field and report a spurious difference; conversely code written against the emulator may come to depend on reading upstreamRegistry from Describe and break on real AWS, where it is never there.
Failing check: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination (AssertionError: "expected Describe to still omit upstreamRegistry for the rule that explicitly supplied it on Create").

Cause 2 of 2: `updatedAt` is reported for a rule that has never been updated.
AWS: Smithy models PullThroughCacheRule.updatedAt (target UpdatedTimestamp) as optional, documented as "The date and time, in JavaScript date format, when the pull through cache rule was last updated"; CreatePullThroughCacheRuleResponse has no updatedAt member at all. Recorded behavior only: a freshly created rule that has never been through UpdatePullThroughCacheRule carries NO updatedAt in the DescribePullThroughCacheRules response — the only timestamp on it is createdAt. updatedAt appears once an update has actually changed the record.
Emulator: Describe reports updatedAt on every rule, set equal to the creation time, for rules created and never updated. The rule comes back as {'ecrRepositoryPrefix': <prefix>, 'upstreamRegistryUrl': 'public.ecr.aws', 'registryId': '000000000000', 'upstreamRepositoryPrefix': 'ROOT', 'createdAt': <ts>, 'updatedAt': <same ts>} where AWS returns the same record without 'updatedAt'. (Again: the requirement is the key's absence until an update occurs, not the timestamp value, which is a per-run value.)
Why: updatedAt is the signal a client uses to tell "this rule has been modified since it was created" — a reconciler, an audit view or a cache-invalidation path that keys off the presence of updatedAt (or off updatedAt > createdAt) concludes every rule has been modified, and a client comparing the Describe record against the Create record it stored sees an unexplained extra member.
Failing check: ecr.pull-through-cache-rule-upstream-repository-prefix-read-back (AssertionError: "expected DescribePullThroughCacheRules to return both rules as created", with the only difference being the extra 'updatedAt' member on both rules).

Fix: the DescribePullThroughCacheRules handler / its response projection in the ECR service crate — the step that turns a stored rule record into a PullThroughCacheRule for the response must drop upstreamRegistry unconditionally, and must omit updatedAt unless an UpdatePullThroughCacheRule actually mutated the record (which implies the state record should distinguish "never updated" from "updated at creation time" rather than defaulting updatedAt to createdAt). Create's own projection is already correct and is the shape to mirror.

Traces: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination; ecr.pull-through-cache-rule-upstream-repository-prefix-read-back. Handler and its stated intent: services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/ops/describe_pull_through_cache_rules.rs lines 9-12 and 234-256.

## Evidence
Check ecr.pull-through-cache-rule-create-defaults-and-describe-pagination:
  Expected (AWS): the rule created with upstreamRegistry="quay", upstreamRegistryUrl="quay.io", upstreamRepositoryPrefix="ROOT" is reported by DescribePullThroughCacheRules WITHOUT an upstreamRegistry member.
  Actual (emulator): AssertionError: expected Describe to still omit upstreamRegistry for the rule that explicitly supplied it on Create, got {'ecrRepositoryPrefix': 'sim2real-behav-ptc-b-7f03bed', 'upstreamRegistryUrl': 'quay.io', 'createdAt': datetime(...), 'registryId': '000000000000', 'upstreamRepositoryPrefix': 'ROOT', 'upstreamRegistry': 'quay', 'updatedAt': datetime(...)}

Check ecr.pull-through-cache-rule-upstream-repository-prefix-read-back:
  Expected (AWS), per rule, ignoring the generated createdAt: {'ecrRepositoryPrefix': <prefix>, 'registryId': <account>, 'upstreamRegistryUrl': 'public.ecr.aws', 'upstreamRepositoryPrefix': 'ROOT' | 'docker'} — no updatedAt.
  Actual (emulator): AssertionError: expected DescribePullThroughCacheRules to return both rules as created, got {'sim2real-named-...': {..., 'upstreamRepositoryPrefix': 'docker', 'updatedAt': datetime(...)}, 'sim2real-root-...': {..., 'upstreamRepositoryPrefix': 'ROOT', 'updatedAt': datetime(...)}} — both rules carry an extra 'updatedAt' though neither was ever updated.

Both responses are HTTP 200; the divergence is purely the set of members serialized, so no status or error code changes.

## Steps to Reproduce
1. Boot the emulator and point an ECR client at it.
2. Cause 1: ecr create-pull-through-cache-rule --ecr-repository-prefix <p2> --upstream-registry quay --upstream-registry-url quay.io --upstream-repository-prefix ROOT ; then ecr describe-pull-through-cache-rules (paging with --max-results 1, or filtered by --ecr-repository-prefixes <p2>). Observe the reported rule contains "upstreamRegistry": "quay"; real ECR omits that member.
3. Cause 2: ecr create-pull-through-cache-rule --ecr-repository-prefix <p1> --upstream-registry-url public.ecr.aws --upstream-repository-prefix ROOT ; perform NO update; then ecr describe-pull-through-cache-rules --ecr-repository-prefixes <p1>. Observe the reported rule contains "updatedAt" equal to "createdAt"; real ECR returns no updatedAt until UpdatePullThroughCacheRule has changed the rule.
4. Replay: ecr.pull-through-cache-rule-create-defaults-and-describe-pagination and ecr.pull-through-cache-rule-upstream-repository-prefix-read-back.
