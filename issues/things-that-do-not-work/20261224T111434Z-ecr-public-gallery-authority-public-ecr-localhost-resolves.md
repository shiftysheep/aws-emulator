Issue-Source: trace-sweep-divergence
Issue-Trace: api-image-layer-upload-and-push-workflow
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-image-layer-upload-and-push-workflow api-multi-repository-isolation api-repository-creation-catalog-lifecycle api-repository-policy-management api-repository-uri-arn-alias-scoped-regionless api-resource-tagging-workflow api-tag-resource-tag-list-length-edge ecr-public-create-repository-tag-count-bounds ecr-public-create-repository-tag-key-length-floor api-repository-deletion-and-non-empty-error-paths ecr-public-describe-repositories-max-results-pagination describe-repositories-name-member-length-bounds ecr-public-associate-repositories-type-enum ecr-public-image-scan-findings-refused-for-free-repository ecr-public-premium-repository-policy-read-refused ecr-public-premium-repository-products-put-refused api-registry-level-operations-and-authorization
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|CreateRepository|2xx->2xx|$.repository.repositoryUri
Issue-Key: ecr-public|DeleteRepository|2xx->2xx|$.repository.repositoryUri
Issue-Key: ecr-public|DescribeRepositories|2xx->2xx|$.repositories[*].repositoryUri
Issue-Key: ecr-public|DescribeRegistries|2xx->2xx|$.registries[*].registryUri
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 8e2d8e30b540b02247b46c706613b151a1563434

# ECR Public gallery authority public.ecr.localhost resolves to no listener the emulator serves

> _Note: this issue was identified against the code base at commit `8e2d8e30b540b02247b46c706613b151a1563434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Wire replay of simparity-wire-aws-v1 against this checkout: 320/425 steps passed (75.3%), 105 mismatched, 0 errored, 0 blocked, bootstrap_signal=false - the emulator stood up and served the corpus. ecr-public IS stood up (get_bootstrap_status reports service-com-amazonaws-ecrpublic-spencerfrontendservice in the bootstrapped set and an EMPTY pending set), so these are fidelity defects, not a bootstrap gap. Of the 16 divergence clusters the replay reported, 11 are marked OWNED by open issues and are NOT in this bundle. The 5 below are the remainder. They all come out of ONE helper pair - the thing that composes the published ECR Public gallery authority - but they are 5 separate response-shaping sites across 4 operations, each with its own fixture binding, and each must be re-replayed.

Cause count: 5. A fixer must close all five before submitting.

RELATED ISSUES, WHICH DO NOT COVER THESE STEPS. 20261218T130130Z-ecr-public-published-registry-authority-has-no-public.md (OPEN) carries, as its Cause 1, the shape leg of this same helper, but it is a BEHAVIORAL issue: its replay keys are behavioral check ids (ecr-public.describe-registries-alias-record-is-fully-populated and friends) and it was raised against an emulator publishing a bare `127.0.0.1:<port>` authority with no public.ecr prefix at all. It carries none of the wire keys below, and the authority has since changed: the prefix is now present and the REACHABILITY leg has regressed instead. 20261215T061659Z-ecr-public-publishes-registryuri-repositoryuri-on-the-unreachable.md and 20261128T130050Z-ecr-public-publishes-registry-and-repository-uris-on.md report exactly the `public.ecr.localhost` form seen here, but both are RESOLVED, so neither covers these steps - this is a regression back into a previously closed state. The helper has now oscillated between the two legs (public.ecr.aws -> unreachable; bare host:port -> wrong shape; public.ecr.localhost -> unreachable again) at least four times; both legs must hold AT ONCE.

=== Cause 1 of 5: CreateRepository publishes repository.repositoryUri on an authority nothing serves (11 steps) ===
AWS: Smithy com.amazonaws.ecrpublic#Repository$repositoryUri (target Url) - "The URI for the repository. You can use this URI for container image push and pull operations." It is not a decorative label: it is the push/pull target, so the authority a client splits out of it MUST be served by a registry speaking the OCI Distribution v2 protocol. Combined with Registry$registryUri (@required) - "The URI of a public registry. The URI contains a universal prefix and the registry alias" - the required form is <universal-prefix-authority>/<alias>/<repositoryName>, where the authority's leading labels are `public` then `ecr` over a non-empty domain and it carries no account id, no `dkr` label and no Region label. Both legs are requirements: the public.ecr.<domain> SHAPE and reachability of the announced authority. The recorded response carries status 200 and the production authority public.ecr.aws; the replay accordingly accepts either the recorded authority or an address this emulator actually answers on, which is why it reports `host_not_own` rather than a literal value mismatch.
Emulator: status is correct (200) and the alias and name path segments are correct; only the authority is wrong. CreateRepository answered $.repository.repositoryUri on `public.ecr.localhost:<port>` - a name that resolves to no listener this emulator serves, and whose port is not even the data listener the replay reached the emulator on. The shape leg now passes and the reachability leg fails. (The specific port, the alias and the generated repository name are this run's values and are not themselves the requirement; the requirement is the authority's shape AND its reachability.)
Why: a client reads the URI the API just handed it and uses it verbatim as an image reference (`docker push <repositoryUri>:<tag>`) or as a login/pull target. An authority that resolves to nothing makes every push and pull against a freshly created repository fail at DNS or at connect, with no error that points back at the API that minted the name - the control plane reports the repository as created while the only usable artifact it returned is dead.
Fix: the single helper in this service's state that composes the published gallery authority (the published-gallery-authority / gallery-authority-served-at pair feeding the registry-URI builder and the stored-repository-to-Repository conversion), as reached from CreateRepository's response serializer. It must emit an authority whose leading labels are `public.ecr.` over a non-empty domain AND that resolves to the listener actually serving this registry, port included where that listener is not on the default port.
Traces: api-image-layer-upload-and-push-workflow#setup#1 (representative), plus api-multi-repository-isolation#setup#1, api-multi-repository-isolation#setup#2, api-repository-creation-catalog-lifecycle#setup#1, api-repository-policy-management#setup#1, api-repository-uri-arn-alias-scoped-regionless#task#2, api-repository-uri-arn-alias-scoped-regionless#task#4, api-resource-tagging-workflow#setup#1, api-tag-resource-tag-list-length-edge#setup#1, ecr-public-create-repository-tag-count-bounds#task#5, ecr-public-create-repository-tag-key-length-floor#task#3.

=== Cause 2 of 5: DeleteRepository echoes the deleted repository with the same unserved repositoryUri (8 steps) ===
AWS: same Smithy member, Repository$repositoryUri, returned inside DeleteRepository's output so the caller gets the full record of what it just removed. The same authority rule applies: public.ecr.<domain>/<alias>/<name> on an authority the registry serves.
Emulator: status 200, $.repository.repositoryUri again on `public.ecr.localhost:<port>`, an authority no listener answers on.
Why: the delete echo is what a client logs, diffs against its desired state, and feeds into cleanup of local image references. An unreachable authority here makes the echoed record disagree with any reference the client built itself, and reconcilers that key off repositoryUri cannot match the deleted repository to the one they asked to delete.
Fix: the same published-gallery-authority helper, as reached from DeleteRepository's response path - it must not be fixed only on the create path.
Traces: api-image-layer-upload-and-push-workflow#teardown#17 (cause representative), plus api-multi-repository-isolation#task#12, api-multi-repository-isolation#teardown#15, api-repository-creation-catalog-lifecycle#teardown#8, api-repository-deletion-and-non-empty-error-paths#task#14, api-repository-deletion-and-non-empty-error-paths#task#23, api-repository-policy-management#teardown#11, api-resource-tagging-workflow#teardown#11.

=== Cause 3 of 5: DescribeRepositories publishes the unserved authority on EVERY element of a multi-repository listing (2 steps) ===
AWS: Repository$repositoryUri as above, once per element of DescribeRepositories' repositories list. Every element must carry the public.ecr.<domain>/<alias>/<name> form on a served authority - the rule is per-element, not per-response.
Emulator: status 200 and the listing itself is correct (both repositories present, correct names, correct alias), but $.repositories[0].repositoryUri and $.repositories[1].repositoryUri are both minted on `public.ecr.localhost:<port>`, so the defect scales with the page rather than being confined to a single record.
Why: a client enumerating its repositories to build push targets or to populate a UI gets a whole page of unusable references at once; nothing in the response distinguishes a reachable entry from an unreachable one, so there is no element-level fallback.
Fix: the published-gallery-authority helper as reached from the DescribeRepositories list serializer - the per-element conversion must use the same corrected authority, not a second copy of the broken one.
Traces: api-multi-repository-isolation#task#11 (cause representative), plus ecr-public-describe-repositories-max-results-pagination#task#5.

=== Cause 4 of 5: DescribeRepositories publishes the unserved authority on a single-repository read, including on the paginated and premium/scan read paths (10 steps) ===
AWS: Repository$repositoryUri as above. The authority does not vary with how the repository was reached - by name filter, by pagination page, or incidentally while setting up a scan-findings or policy read.
Emulator: status 200, $.repositories[0].repositoryUri on `public.ecr.localhost:<port>`. This is the widest cluster in the bundle: it reproduces across name-filtered reads, both pages of a MaxResults walk, and the setup legs of the association, scan-findings and premium-policy fixtures, which confirms a single shared composer rather than per-call drift.
Why: this is the read path most clients use to RESOLVE a push target before pushing (describe, take repositoryUri, push). Every one of those resolutions yields an address that cannot be connected to, so the failure surfaces at the container client rather than at the API call that caused it.
Fix: the same published-gallery-authority helper behind the stored-repository-to-Repository conversion used by DescribeRepositories; verify it on a paginated read, not only on a single-element one.
Traces: api-multi-repository-isolation#task#14 (cause representative), plus api-repository-creation-catalog-lifecycle#task#2, api-repository-deletion-and-non-empty-error-paths#task#12, describe-repositories-name-member-length-bounds#task#2, ecr-public-associate-repositories-type-enum#task#5, ecr-public-describe-repositories-max-results-pagination#task#3, ecr-public-describe-repositories-max-results-pagination#task#4, ecr-public-image-scan-findings-refused-for-free-repository#task#5, ecr-public-premium-repository-policy-read-refused#task#4, ecr-public-premium-repository-products-put-refused#task#7.

=== Cause 5 of 5: DescribeRegistries publishes registries[].registryUri on the same unserved authority (2 steps) ===
AWS: Smithy Registry$registryUri (@required, target Url) - "The URI of a public registry. The URI contains a universal prefix and the registry alias." So registryUri is <public.ecr.<domain>>/<alias>, i.e. the authority plus the registry's primary alias and nothing else - no Region, no account id - and it is the authority every repositoryUri in that registry is built on top of, so it must likewise be served. The recorded step asserts the registryUri's shape rather than one literal value (the replay reports the expectation as `<shaped-not-asserted>`), which is exactly the shape-plus-reachability pair above.
Emulator: status 200, alias segment correct, but $.registries[0].registryUri is `public.ecr.localhost:<port>` - the registry-level root of the same unserved authority. Because repositoryUri is registryUri + "/" + repositoryName, fixing only the repository-level composer would leave this one wrong and the two members mutually inconsistent.
Why: registryUri is what a client uses as a `docker login` target and as the base for constructing references for repositories it has not described individually. An unreachable registry authority breaks login and therefore every subsequent push, and it is also what the OCI /v2/ handshake and token realm are rooted at, so the data plane is unreachable from the value the control plane published.
Fix: the published-gallery-authority helper as reached from DescribeRegistries' response path (the registry-URI builder) - the registry-level and repository-level composers must be the SAME corrected authority so that repositoryUri == registryUri + "/" + repositoryName continues to hold.
Traces: api-registry-level-operations-and-authorization#task#3 (cause representative), plus api-repository-uri-arn-alias-scoped-regionless#task#1.

## Evidence
Wire replay summary (simparity-wire-aws-v1): steps_total=425, steps_passed=320, steps_mismatched=105, steps_errored=0, steps_blocked=0, score_pct=75.3, emulator_up=true ("/__admin/health answered 200 and the :37211 data listener accepts"), bootstrap_signal=false, divergence_count=16. 11 of the 16 clusters are OWNED by open issues; the 5 below are the net-new remainder, all service=ecr-public, all verdict=mismatch.

Every one of the five is status 200 -> 200: the status, the error-free envelope and the surrounding members all match. The ONLY diverging value is the authority of the published URI, reported by the replay as check `host_not_own` - the announced host is neither the recorded production authority nor an address this emulator answers on. The emulator was reached on the :37211 data listener while announcing ports 45897, 34961 and 42205.

Cause 1 - CreateRepository (api-image-layer-upload-and-push-workflow#setup#1), 11 steps affected:
  $.repository.repositoryUri: host_not_own
    expected 'public.ecr.aws/<alias>/<repositoryName>'
    actual   'public.ecr.localhost:<port>/<alias>/<repositoryName>'
  (recorded run: expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-push-repo-02c1a31d', got 'public.ecr.localhost:45897/n7v9k4n5/sim2real-probe-ecr-public-push-repo-02c1a31d')

Cause 2 - DeleteRepository (api-image-layer-upload-and-push-workflow#teardown#17), 8 steps affected:
  $.repository.repositoryUri: host_not_own, same expected/actual authority pair as Cause 1.

Cause 3 - DescribeRepositories (api-multi-repository-isolation#task#11), 2 steps affected:
  $.repositories[0].repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-frontend-repo-27ed4f43', got 'public.ecr.localhost:34961/n7v9k4n5/sim2real-probe-ecr-public-frontend-repo-27ed4f43')
  $.repositories[1].repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-backend-repo-27ed4f43', got 'public.ecr.localhost:34961/n7v9k4n5/sim2real-probe-ecr-public-backend-repo-27ed4f43')
  Both elements of the page diverge, confirming a per-element composer fault.

Cause 4 - DescribeRepositories (api-multi-repository-isolation#task#14), 10 steps affected:
  $.repositories[0].repositoryUri: host_not_own, same authority pair; reproduces on name-filtered reads, on both pages of a MaxResults walk, and on the association / scan-findings / premium-policy setup legs.

Cause 5 - DescribeRegistries (api-registry-level-operations-and-authorization#task#3), 2 steps affected:
  $.registries[0].registryUri: host_not_own (expected '<shaped-not-asserted>' - the recorded step asserts the URI's shape, not a literal value - got 'public.ecr.localhost:42205/n7v9k4n5')

In every line above the host label, the port, the registry alias and the generated repository name are per-run values. The requirements are: leading labels `public` then `ecr` over a non-empty domain, no account id / no `dkr` label / no Region label, registryUri == <authority>/<primary alias>, repositoryUri == registryUri + "/" + repositoryName, and the announced authority resolving to the listener that serves this registry.

## Steps to Reproduce
0. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). 105 of 425 steps mismatch across 16 clusters; 11 clusters are owned by open issues - the 5 bound by issue_trace/issue_step and trace_ids here are this bundle.
1. Cause 1 - replay api-image-layer-upload-and-push-workflow#setup#1. Call CreateRepository(repositoryName=<new name>) and read $.repository.repositoryUri. Assert the authority before the first '/' has leading labels `public` then `ecr` over a non-empty domain, carries no account id, no `dkr` label and no Region label, AND that it resolves to the listener this emulator serves the registry on (port included where it is not the default). Today it is public.ecr.localhost:<port>, which satisfies the shape and resolves to nothing. Assert the path is <alias>/<repositoryName>.
2. Cause 2 - replay api-image-layer-upload-and-push-workflow#teardown#17. DeleteRepository that repository and assert the echoed $.repository.repositoryUri carries the identical corrected authority as the value CreateRepository returned.
3. Cause 3 - replay api-multi-repository-isolation#task#11. Create two repositories, DescribeRepositories with no name filter, and assert the corrected authority on EVERY element: $.repositories[0].repositoryUri and $.repositories[1].repositoryUri.
4. Cause 4 - replay api-multi-repository-isolation#task#14 and ecr-public-describe-repositories-max-results-pagination#task#3 / #task#4. DescribeRepositories filtered by a single repositoryName, then walk the listing with MaxResults set so it pages, and assert the corrected authority on $.repositories[0].repositoryUri on every page - not just the first.
5. Cause 5 - replay api-registry-level-operations-and-authorization#task#3. Call DescribeRegistries and assert $.registries[0].registryUri == "<corrected authority>/<primary alias>" with no Region and no account id, and that the authority resolves to the serving listener. Then assert the cross-member invariant: for a repository in that registry, repositoryUri == registryUri + "/" + repositoryName.
6. Regression guard - both legs must hold AT ONCE. This helper has previously been published as public.ecr.aws (right shape, unreachable), as a bare host:port (reachable, wrong shape), and now again as public.ecr.localhost (right shape, unreachable); issues 20261215T061659Z and 20261128T130050Z were closed on the first form and 20261218T130130Z Cause 1 on the second. Assert the shape test and a live connect to the announced authority in the same check so fixing one leg cannot re-break the other.
