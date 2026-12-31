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
Issue-Commit: d0b1ce39c4b88ef72aa05b7a027103d235abdd31

# wafv2 DescribeAllManagedProducts catalog entries omit ProductDescription and ProductTitle

> _Note: this issue was identified against the code base at commit `d0b1ce39c4b88ef72aa05b7a027103d235abdd31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAllManagedProducts

## Description
The bundled managed-product catalog the emulator serves from DescribeAllManagedProducts is incomplete: from the twelfth descriptor onward (the Amazon Web Services Marketplace vendor entries), every ManagedProductDescriptor is served without its ProductDescription, and some are also served without their ProductTitle. The same gap appears under both values of the required Scope input, so it is one catalog defect observed twice.

Cause 1 of 2 - Scope REGIONAL (fixture wafv2-catalog-describe-all-managed-products, step task#1).
AWS: Smithy: DescribeAllManagedProducts input Scope (required enum), output ManagedProducts: ManagedProductDescriptors. Each ManagedProductDescriptor member ProductDescription (target ProductDescription, @length min 1, @pattern \S) is documented as 'A short description of the managed rule group', and ProductTitle (target ProductTitle, @length min 1, @pattern \S) as 'The display name for the managed rule group'. The recording shows AWS returning both members populated on every descriptor in the catalog, e.g. the F5 'OWASP_Managed' entry carries ProductTitle 'Web Exploits OWASP Rules' plus a ProductDescription, and the ThreatSTOP 'Managed_ITAR_OFAC' entry carries both as well. Status 200, no error.
Emulator: answers 200 with the right descriptor count and the right VendorName/ManagedRuleSetName/ProductId/ProductLink/SnsTopicArn/IsVersioningSupported/IsAdvancedManagedRuleSet on each entry, but descriptors from index 11 through the end of the list (indices 11..48 in this recording) are missing ProductDescription entirely, and some of those - e.g. the ThreatSTOP 'Managed_ITAR_OFAC' entry - are additionally missing ProductTitle.
Why: a client that lists the marketplace/managed catalog to render or filter it (console-style pickers, vendor comparison tooling, anything that keys on the product's display name) gets no description at all and, for some vendors, no title either; code that treats these documented members as present fails or renders blank rows for exactly the marketplace half of the catalog.
Fix: the reference data behind the DescribeAllManagedProducts handler in the wafv2 service crate - the bundled managed-product catalog table - must carry ProductDescription for every descriptor and ProductTitle for every descriptor, not only for the first eleven AWS-vendor entries; the serializer already emits the members it is given.
Traces: wafv2-catalog-describe-all-managed-products#task#1.

Cause 2 of 2 - Scope CLOUDFRONT (fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1).
AWS: same model contract as above; the recorded CLOUDFRONT-scope response returns the catalog with the same descriptors fully populated (one entry longer than the REGIONAL recording, indices 11..49 affected here).
Emulator: answers 200 and omits ProductDescription on every descriptor from index 11 onward, and ProductTitle on the same subset of entries as in cause 1 (the ThreatSTOP 'Managed_ITAR_OFAC' descriptor among them).
Why: identical client impact for CloudFront-scope callers; the catalog is scope-selected but the missing fields follow the shared data, so neither scope presents a usable product description.
Fix: same component - the shared managed-product catalog data used for both scopes.
Traces: wafv2-catalog-describe-all-managed-products-cloudfront#task#1.

Neither cause is covered by an existing open issue: the nearest wafv2 catalog issue, '20261227T092519Z-wafv2-describemanagedrulegroup-for-awsmanagedrulesantiddosruleset-omits-the-ddosrequests-rule.md', is about DescribeManagedRuleGroup's rule list for one rule set, not the DescribeAllManagedProducts descriptor fields.

## Evidence
Replay of fixture wafv2-catalog-describe-all-managed-products step task#1 (DescribeAllManagedProducts, Scope REGIONAL): expected status 200, got 200, but $.ManagedProducts[11]..[48] diverge. Representative element [11] - expected {'VendorName': 'F5', 'ManagedRuleSetName': 'OWASP_Managed', 'ProductId': 'b2430cdc-707c-418d-b253-871f4c0bd53d', 'ProductLink': 'https://aws.amazon.com/marketplace/pp/B077PJGPWH', 'ProductTitle': 'Web Exploits OWASP Rules', 'ProductDescription': 'Protect against web exploits. F5 Web Exploits OWASP Rules for AWS WAF, provides protection against web attacks that are part of the OWASP Top 10, such as: SQLi, XSS, command injection, No-SQLi injection, path traversal, and predictable resource.', 'SnsTopicArn': 'n/a', 'IsVersioningSupported': False, 'IsAdvancedManagedRuleSet': False}; got the same object with ProductDescription absent. Element [12] - expected the ThreatSTOP 'Managed_ITAR_OFAC' descriptor with ProductTitle 'ThreatSTOP Managed Rules - ITAR and OFAC for AWS WAF' and a ProductDescription; got that object with BOTH ProductTitle and ProductDescription absent.

Replay of fixture wafv2-catalog-describe-all-managed-products-cloudfront step task#1 (DescribeAllManagedProducts, Scope CLOUDFRONT): expected 200, got 200, with the identical omissions on $.ManagedProducts[11]..[49].

Model reference (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/com-amazonaws-wafv2-awswaf-20190729.json): ManagedProductDescriptor declares ProductTitle and ProductDescription as string members with @length min 1 / @pattern \S - they are part of the modelled descriptor, not optional decoration.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Call wafv2 DescribeAllManagedProducts with {"Scope": "REGIONAL"} (fixture wafv2-catalog-describe-all-managed-products, step task#1). Inspect ManagedProducts entries from index 11 onward: ProductDescription is absent on all of them and ProductTitle is absent on some (e.g. the ThreatSTOP Managed_ITAR_OFAC entry), while the first eleven entries are complete.
3. Repeat with {"Scope": "CLOUDFRONT"} (fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1) and observe the same omissions.
4. Expected: every ManagedProductDescriptor carries a non-empty ProductTitle and ProductDescription, as the recorded AWS responses do for both scopes.
