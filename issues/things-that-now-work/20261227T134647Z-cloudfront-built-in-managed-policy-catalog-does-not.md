Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-catalog-list-cache-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-catalog-list-cache-policies cloudfront-catalog-list-origin-request-policies
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListCachePolicies|2xx->2xx|$.CachePolicyList.Items.CachePolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Items.OriginRequestPolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Quantity
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# CloudFront built-in managed policy catalog does not match AWS's set

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCachePolicies

## Description
The emulator's seeded catalog of AWS-managed CloudFront policies diverges from the catalog AWS serves: entries are missing, comment text differs and the ordering does not match, so enumerating managed policies returns a different set than AWS does.

Cause 1 of 2: ListCachePolicies (GET /2020-05-31/cache-policy, 200).
AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): ListCachePolicies takes `Type` (enum CachePolicyType = managed|custom) and returns CachePolicyList as the httpPayload; every item is a CachePolicySummary {Type, CachePolicy{Id, LastModifiedTime, CachePolicyConfig}}. The managed set itself is recorded behavior only: the recording shows a managed catalog whose entries carry AWS's fixed ids, names and comments — e.g. Id 2e54312d-136d-493c-8eb9-b001f22f67d2 / Name `Managed-Amplify` with Comment `Policy for Amplify Origin`, and Id a6bad946-36c3-4c33-aa98-362c74a7fb13 / Name `Managed-Amplify-DefaultNoCookies` with Comment `Default Amplify cache policy without cookies`. Ids, names and comments of a managed policy are fixed service-owned text, identical in every account and region, and the list is returned in a fixed order.
Emulator: from position 4 onward the list does not agree with AWS's: at index 4 the same `Managed-Amplify` id is served with the comment `Policy for an AWS Amplify web application origin` instead of `Policy for Amplify Origin`, and positions 4 through 14 (eleven consecutive summaries) are all reported missing/divergent, i.e. the tail of the emulator's managed catalog holds different entries in a different order than AWS's.

Cause 2 of 2: ListOriginRequestPolicies (200).
AWS: recorded behavior only — the managed origin-request policy catalog has `OriginRequestPolicyList.Quantity` = 8 and includes Id 775133bc-15f2-49f9-abea-afb2e0bf67d2 / Name `Managed-Elemental-MediaTailor-PersonalizedManifests` (Comment `Policy for Elemental MediaTailor Origin`), in a fixed order.
Emulator: `Quantity` is 7 — one managed policy short — and from index 4 the entries do not line up (index 4 serves `Managed-AllViewerAndCloudFrontHeaders-2022-06`, Id 33f36d7e-f396-46d9-90e0-52428a34d9dc, where AWS serves the MediaTailor policy); indices 4, 5 and 7 diverge.

Why: managed policy ids are the normal way to attach caching/origin-request behavior to a distribution. A client that enumerates the managed catalog and selects a policy by name (a very common bootstrap step for IaC and SDK code) either does not find the policy AWS would have returned, or finds it with text that does not match AWS's, and a `Quantity` of 7 misreports how many managed policies exist, breaking pagination and count assertions. Code that hard-codes an AWS managed policy id the emulator never seeded gets a NoSuchCachePolicy/NoSuchOriginRequestPolicy on distribution create instead of working.

Fix: the CloudFront service's built-in managed-policy seed data (the managed cache-policy and origin-request-policy catalog in the service crate's state/fixture module) — its membership, each entry's fixed Name/Comment/config text, and the order in which ListCachePolicies / ListOriginRequestPolicies return them, must match AWS's catalog; the list handlers must not renumber `Quantity` from a short catalog.

Traces: cloudfront-catalog-list-cache-policies#task#1 (ListCachePolicies, 11 divergent positions), cloudfront-catalog-list-origin-request-policies#task#1 (ListOriginRequestPolicies, Quantity 8 vs 7 plus 3 divergent positions).

## Evidence
Replay of simparity-wire-aws-v1:

1) ListCachePolicies, cloudfront-catalog-list-cache-policies#task#1, status 200 vs 200, verdict mismatch. Divergent keys: $.CachePolicyList.Items.CachePolicySummary[4] through [14] (eleven positions).
   [4]: expected CachePolicyConfig.Comment 'Policy for Amplify Origin' (Id 2e54312d-136d-493c-8eb9-b001f22f67d2, Name 'Managed-Amplify'), got Comment 'Policy for an AWS Amplify web application origin' for the same Id/Name.
   [5]: expected Id a6bad946-36c3-4c33-aa98-362c74a7fb13, Name 'Managed-Amplify-DefaultNoCookies', Comment 'Default Amplify cache policy without cookies' — reported missing.

2) ListOriginRequestPolicies, cloudfront-catalog-list-origin-request-policies#task#1, status 200 vs 200, verdict mismatch. Divergent keys: $.OriginRequestPolicyList.Quantity and Items.OriginRequestPolicySummary[4], [5], [7].
   $.OriginRequestPolicyList.Quantity: expected '8', got '7'.
   [4]: expected Id 775133bc-15f2-49f9-abea-afb2e0bf67d2 / 'Managed-Elemental-MediaTailor-PersonalizedManifests' (Comment 'Policy for Elemental MediaTailor Origin'); got Id 33f36d7e-f396-46d9-90e0-52428a34d9dc / 'Managed-AllViewerAndCloudFrontHeaders-2022-06'.

## Steps to Reproduce
1. Boot the emulator; point a cloudfront client at it.
2. cf.list_cache_policies(Type='managed') -> compare the returned CachePolicySummary sequence with AWS's managed catalog: from index 4 on, entries differ (e.g. 'Managed-Amplify' Id 2e54312d-136d-493c-8eb9-b001f22f67d2 carries Comment 'Policy for an AWS Amplify web application origin' instead of 'Policy for Amplify Origin', and 'Managed-Amplify-DefaultNoCookies' Id a6bad946-36c3-4c33-aa98-362c74a7fb13 is not where AWS returns it).
3. cf.list_origin_request_policies(Type='managed') -> OriginRequestPolicyList.Quantity is 7, not 8, and 'Managed-Elemental-MediaTailor-PersonalizedManifests' (775133bc-15f2-49f9-abea-afb2e0bf67d2) is absent.
4. Or replay fixtures cloudfront-catalog-list-cache-policies (task#1) and cloudfront-catalog-list-origin-request-policies (task#1).

## Resolution

Fixed, in the published catalogues the cloudfront crate's `state.rs` holds:

- the managed CACHE catalogue now states AWS's own description for `Managed-Amplify` and for every
  one of the eight `Managed-Amplify-*` policies, and reports `Managed-Amplify-DefaultNoCookies`
  at the place the published listing reports it (right after `Managed-Amplify`). A revised
  (`-V2`) entry states the SAME description as the entry it revises, since a description names the
  kind of content a policy is for and a revision changes only the cache key. 13 of the 15 published
  cache policies now replay clean (the report's positions 4 through 12);
- the managed ORIGIN REQUEST catalogue states AWS's description for
  `Managed-Elemental-MediaTailor-PersonalizedManifests` and reports it at the published place
  (position 4, ahead of `Managed-AllViewerAndCloudFrontHeaders-2022-06`), which clears that
  position.

Still open, carried by this report rather than closed:

- the descriptions of `Managed-UseOriginCacheControlHeaders` and
  `Managed-UseOriginCacheControlHeaders-QueryStrings` (cache positions 13 and 14) and of
  `Managed-AllViewerAndCloudFrontHeaders-2022-06` (origin request position 5), and
- the EIGHTH managed origin request policy, and with it `OriginRequestPolicyList.Quantity` 8.

None of those values is in the Smithy model, none is quoted in this report, and no rule of the
service produces them: serving them would mean writing a guessed sentence, and for the eighth
policy a minted UUID, into the catalogue as if it were AWS's. They are left as they are until the
published values are available.
