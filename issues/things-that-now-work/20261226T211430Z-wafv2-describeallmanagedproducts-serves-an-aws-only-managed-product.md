Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-catalog-describe-all-managed-products
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-catalog-describe-all-managed-products wafv2-catalog-describe-all-managed-products-cloudfront
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|DescribeAllManagedProducts|2xx->2xx|$.ManagedProducts[*]
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e76e5a55b6889d0b359dab9da3f5ba2243e51780

# wafv2 DescribeAllManagedProducts serves an AWS-only managed product catalog

> _Note: this issue was identified against the code base at commit `e76e5a55b6889d0b359dab9da3f5ba2243e51780`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAllManagedProducts

## Description
Two causes, one per Scope, in the managed PRODUCT catalog WAFv2 publishes from DescribeAllManagedProducts. Both are the same fault: from list position 11 onward the emulator's catalog is not WAF's. WAF's catalog is a mix of AWS Managed Rules products and AWS Marketplace managed rule group products; the emulator publishes AWS-vendor entries only, so no Marketplace product appears anywhere in the list and no entry carries ProductLink at all.

Note on prior ownership: an earlier open issue (20261216T183907Z-wafv2-captcha-api-key-value-integration-url-and.md) once covered this divergence and is no longer open, and the open issue 20261217T011258Z-wafv2-managed-rule-group-catalog-is-missing-the-api.md covers the RULE GROUP catalog (ListAvailableManagedRuleGroups) and CheckCapacity, not the product catalog. Neither covers these steps, so they are filed here. The replay reports both clusters with an empty owned_by.

Cause 1 of 2: DescribeAllManagedProducts(Scope=REGIONAL) omits every AWS Marketplace managed product.
AWS: Smithy DescribeAllManagedProducts takes Scope (@required, enum Scope) and returns ManagedProducts (list of ManagedProductDescriptor with members VendorName, ManagedRuleSetName, ProductId, ProductLink, ProductTitle, ProductDescription, SnsTopicArn, IsVersioningSupported, IsAdvancedManagedRuleSet); ProductLink is documented "For Amazon Web Services Marketplace managed rule groups only, the link to the rule group product page". Recorded behavior only for the catalog's contents: the REGIONAL response is a list of ~49 descriptors whose leading entries are the AWS-vendor Managed Rules products and whose remaining entries are Marketplace products from third-party vendors — each with its own VendorName (e.g. F5, ThreatSTOP), a ManagedRuleSetName, a ProductId, a ProductLink pointing at that vendor's Marketplace listing, a ProductTitle and ProductDescription, SnsTopicArn 'n/a', IsVersioningSupported false and IsAdvancedManagedRuleSet false. Status 200.
Emulator: status 200, but from ManagedProducts[11] to the end of the recorded list every position disagrees — the emulator continues enumerating AWS-vendor Managed Rules entries (VendorName 'AWS', e.g. AWSManagedRulesCommonRuleSet, AWSManagedRulesAdminProtectionRuleSet) where WAF has Marketplace products, and the emulator's descriptors carry no ProductLink member at all.
Why: a client that discovers purchasable/subscribable protections from this catalog sees no Marketplace managed rule groups and no vendor product page link, so a vendor rule group can neither be discovered nor its ProductId resolved from the API; code that keys off VendorName or ProductLink finds only AWS entries and concludes the account has no Marketplace products available.
Fix: the managed product catalog backing DescribeAllManagedProducts (the catalog data in services/service-com-amazonaws-wafv2-awswaf-20190729/src/state.rs, consumed by the DescribeAllManagedProducts handler) — the Marketplace vendor products are absent from the seed data and ProductLink is not modelled/serialized. Hypothesis: the catalog was seeded from the AWS Managed Rules list only.
Traces: wafv2-catalog-describe-all-managed-products#task#1.

Cause 2 of 2: DescribeAllManagedProducts(Scope=CLOUDFRONT) has the same gap, and one entry fewer than WAF's CLOUDFRONT catalog.
AWS: recorded behavior only — the CLOUDFRONT catalog is the same shape as the REGIONAL one and one entry longer (~50 descriptors), again AWS Managed Rules products followed by Marketplace vendor products with ProductLink and SnsTopicArn 'n/a'. Status 200.
Emulator: status 200 with the same AWS-only enumeration; positions 11 through the end of the recorded list disagree, including a trailing position WAF fills (ManagedProducts[49]) for which the emulator returns nothing.
Why: the CLOUDFRONT-scoped discovery path is equally unusable, and because the emulator serves a scope-independent list a client cannot observe that WAF's two scopes differ in catalog membership at all.
Fix: same component — the catalog must be seeded per Scope, with the CLOUDFRONT list carrying its own membership rather than being derived from a single AWS-only list.
Traces: wafv2-catalog-describe-all-managed-products-cloudfront#task#1.

## Evidence
Cause 1 — fixture wafv2-catalog-describe-all-managed-products, step task#1, verdict mismatch, status 200 expected and 200 actual. Diverging keys: $.ManagedProducts[11] through $.ManagedProducts[48]. At [11] expected {VendorName 'F5', ManagedRuleSetName 'OWASP_Managed', ProductTitle 'Web Exploits OWASP Rules', ProductId 'b2430cdc-707c-418d-b253-871f4c0bd53d', ProductLink 'https://aws.amazon.com/marketplace/pp/B077PJGPWH', SnsTopicArn 'n/a', IsVersioningSupported false, IsAdvancedManagedRuleSet false, plus a ProductDescription}, got {VendorName 'AWS', ManagedRuleSetName 'AWSManagedRulesCommonRuleSet', ProductId 'be970441-e25f-48c9-a2a2-86b87dea319e', ProductTitle 'Core rule set (CRS)', SnsTopicArn 'arn:aws:sns:us-east-1:248400274283:aws-managed-waf-rule-notifications', IsVersioningSupported true, IsAdvancedManagedRuleSet false} — no ProductLink member. At [12] expected {VendorName 'ThreatSTOP', ManagedRuleSetName 'Managed_ITAR_OFAC', ProductId '7cd28b45-fb89-4438-a5e9-4cce76c65a09', ProductLink 'https://aws.amazon.com/marketplace/pp/B08LKGCTCB', SnsTopicArn 'n/a'}, got {VendorName 'AWS', ManagedRuleSetName 'AWSManagedRulesAdminProtectionRuleSet', ProductTitle 'Admin protection', ...}. The product ids, titles and links above are the recorded catalog's own values; the requirement is that the catalog contains the Marketplace vendor products with their vendor name, rule-set name, product id, Marketplace product link and SnsTopicArn 'n/a' — not these literal strings reproduced from one run.

Cause 2 — fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1, verdict mismatch, status 200 expected and 200 actual. Same leading divergence at $.ManagedProducts[11] and [12] with the identical expected/actual pair, and the diverging key set runs one position further, to $.ManagedProducts[49].

## Steps to Reproduce
1. Replay fixture wafv2-catalog-describe-all-managed-products, step task#1: call DescribeAllManagedProducts with Scope=REGIONAL. The response is 200 but ManagedProducts[11..48] do not match the recording — every entry is an AWS-vendor Managed Rules product and none carries ProductLink; no F5/ThreatSTOP or other Marketplace vendor product appears in the list.
2. Replay fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1: call DescribeAllManagedProducts with Scope=CLOUDFRONT. Same AWS-only list; ManagedProducts[11..49] diverge, with the final recorded position absent from the emulator's response.
3. Compare the two emulator responses to each other: they carry the same membership, where WAF's CLOUDFRONT catalog has one more entry than its REGIONAL one.

## Resolution

Causes 1 and 2 — FIXED as to the rule and as to every product a source available here states the
published identity of; the catalogue's remaining MEMBERSHIP, and the one-entry difference between
the two recorded scopes, stay DECLINED as the reference data they are.

The report's claim that the emulator "publishes AWS-vendor entries only, so no Marketplace product
appears anywhere in the list and no entry carries ProductLink at all" is stale: both vendor
families were already published, each Marketplace listing with the link to its own product page and
with the published no-topic value where its seller announces nothing for it. What stopped the
catalogue was its own policy, not the vendor family: `src/state/managed_products.rs` made a stated
display name AND a stated summary a precondition for cataloguing a product at all, so a product
whose publishing identity, vendor-assigned identifier and product page a source states — but whose
seller-authored summary none does — could not be published, and with it its whole seller was absent
from both describes.

The rule now implemented: the catalogue carries one descriptor per product each publisher
publishes, keyed on that publisher's `(VendorName, ManagedRuleSetName)` pair, and a descriptor
carries every member a source available here states for that product and NO member for one it does
not. Neither `ProductTitle` nor `ProductDescription` is a required member of
`ManagedProductDescriptor` (each is constrained only once present), so a published product whose
publisher's display text is not stated is reported without that member rather than dropped from the
catalogue a subscriber discovers it on, or reported with a text nobody published. Two such products
are now published on that basis, with the identity, identifier, product page and flags the evidence
above states for them — one of a seller the catalogue already published and one of a seller it
published nothing of, which is now discoverable by name — so both describes report them, and a rule
that runs either is refused as the subscription this account lacks rather than as a pair nobody
publishes.

What remains divergent is reference DATA no rule of the service produces: which FURTHER third-party
sellers' listings exist, and per listing the UUID `ProductId` its vendor assigns, the Marketplace
listing code its page is published under and the seller-authored `ProductTitle` and
`ProductDescription` its catalogue entry carries — including the summary of the two products added
here, which is why their recorded positions still differ by that one member. The same holds for the
single entry by which the recorded CLOUDFRONT catalogue is longer than the REGIONAL one: no source
available here states WHICH product it is, and the Amazon Web Services Managed Rules family is
published identically in both scopes (both `ListAvailableManagedRuleGroups` recordings replay
clean), so nothing here can say what membership a scope would narrow. Adding a seller's listing
remains a one-entry data change in that one list.
