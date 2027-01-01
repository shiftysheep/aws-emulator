// SPDX-License-Identifier: CC0-1.0

//! AWS WAF's published default-quota catalog, under the `wafv2` `ServiceCode`.

use super::*;

/// AWS WAF's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `wafv2` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code wafv2` reports, which is
/// the "AWS WAF quotas" page of the AWS WAF Developer Guide), and the `QuotaCode`s that
/// catalog is keyed on.
///
/// MOST rows are published as quotas OF A RESOURCE rather than of the account: the
/// protections a regional web ACL carries are counted on the web ACL, so each such row
/// names the resource type that plane applies to and the level AWS publishes the quota as
/// adjustable at ([`QuotaRow::adjustable_at`]), and reports the
/// RESOURCE scope on every record of it, because the plane it is counted on is the
/// resource whichever record is read ([`QuotaRow::counted_per_resource`]). The level is the
/// one the service publishes for the quota: `PER_RESOURCE` for a plane an increase is asked
/// for only for an individual web ACL, `ALL` for one it may be asked for account-wide as
/// well, `ACCOUNT` for one that is raised only account-wide.
///
/// The recorded listing states the quota published under `L-B32E8672` (the API Gateway
/// REST API associations of one regional web ACL, 100, scoped to the web ACL), under
/// `L-D6DA96AE` (the account's regional IP sets, 100, metered by the `AWS/Usage`
/// `ResourceCount` of that plane over the window those counts are published over), under
/// `L-5B2F9B11` (the AWS AppSync GraphQL API associations of one regional web ACL, 100,
/// scoped to the web ACL the same way), under `L-71C2E81B` (the custom response bodies of
/// one regional web ACL or rule group, published as ADJUSTABLE and as a quota of the web
/// ACL, adjustable for an individual web ACL, under the name it states for it), under
/// `L-D95DED7E`
/// (the inspectable request-body size, in kilobytes, of the protections it names, 64, NOT
/// adjustable), under `L-BF0029B0` (the account's regional REGEX PATTERN SETS, published
/// as adjustable and metered by the `AWS/Usage` `ResourceCount` of that plane's own series
/// over the window those counts are published over), under `L-D9F31E8A` (the WEB ACL
/// CAPACITY UNITS of one regional web ACL, 5000, NOT adjustable, scoped to the web ACL) and
/// under `L-C5E4D334` (the ALB associations of one regional web ACL,
/// ADJUSTABLE and scoped to the web ACL, under the name it states for it), under
/// `L-0224FEE0` (the CHARACTERS one regex pattern of the account may hold, 200) and under
/// `L-2D9CB303` (the CUSTOM REQUEST HEADERS of one regional web ACL or rule group,
/// ADJUSTABLE and scoped to the web ACL for an individual web ACL), under `L-2B217866` (the
/// Amazon
/// Bedrock AgentCore Gateway associations of one regional web ACL), under `L-9FD4FE94` (the
/// Amazon Cognito user pool associations of one regional web ACL, 100), under `L-3D6A3ADF`
/// (the AWS App Runner service associations of one regional web ACL, under the name it
/// states for the plane), under `L-291AF103`
/// (the PATTERNS one regex pattern set of the account may hold, with the sentence that
/// words the plane as the patterns YOU CAN CREATE in your account), under `L-11D00F38` (the
/// TOKEN DOMAINS of one regional web ACL, with the sentence that states THE NUMBER of them
/// rather than a maximum), under `L-B1635397` (the RATE-BASED STATEMENTS of one regional
/// web ACL, 10, in `Unit` `None`, NOT adjustable) and under `L-9E6FF091` (the RATE-BASED
/// STATEMENTS of one regional RULE GROUP, 4, counted on the RULE GROUP rather than on a web
/// ACL), beside the sentence it states
/// for each of those. It states three further bindings: the RULE GROUPS one account may
/// create for regional are the quota published under `L-C5BCD850` (100, metered by the
/// `AWS/Usage` `ResourceCount` of that plane's own series over the window those counts are
/// published over), the IP ADDRESSES one IP SET may hold the quota published under
/// `L-B24834C1` (10000, counted on the IP SET — so the row names that resource type — and
/// NOT adjustable) and the WEB ACL CAPACITY UNITS of one regional RULE GROUP the quota
/// published under `L-91DEFBB6` (counted on the RULE GROUP, at the capacity figure it states
/// for that code). It states five further bindings: the `Description` published under
/// `L-B24834C1` states the IP addresses ALLOWED in an IP set, the AWS Verified Access INSTANCE
/// associations of one regional web ACL are the quota published under `L-08788A4E` (100, a row
/// of the association class), the CUSTOM RESPONSE HEADERS of one regional web ACL or rule
/// group the quota published under `L-E4E414A8` (100) and the inspectable request-body size,
/// in kilobytes, of the Application Load Balancer and AWS AppSync protections the quota
/// published under `L-8B48556D` (published in `Unit` `None`, the unit being stated in the
/// quota's own name). It states four further bindings: the WEB ACLS one account may create
/// for regional are the quota published under `L-2EC3DE7B` (metered by the `AWS/Usage`
/// `ResourceCount` of that plane's own series over the window those counts are published
/// over, like the account's other regional planes), the CUSTOM HEADERS of one CUSTOM REQUEST
/// DEFINITION the quota published under `L-CCCD1D7B` (10, in `Unit` `None` — a bare count
/// rather than a measured window), the combined SIZE IN KILOBYTES of all RESPONSE BODY
/// CONTENT of one rule group or one web ACL the quota published under `L-6F32B880` (the unit
/// stated in the quota's own name) and the TEXT TRANSFORMATIONS of one RULE STATEMENT the
/// quota published under `L-041DD6D3`, each under the name and the sentence it states for
/// that plane. It states four further bindings again: the REFERENCED STATEMENTS of one rule
/// group or web ACL are the quota published under `L-030B54CC` (50), the SIZE IN KILOBYTES of
/// the CUSTOM RESPONSE BODY CONTENT of one custom response definition the quota published
/// under `L-0A8A309C` (4, the unit stated in the quota's own name) and the MINIMUM REQUEST
/// RATE a rate-based rule may be defined with the quota published under `L-C928281E` (10 — a
/// floor rather than a ceiling); and the `Description` published under `L-6F32B880` reads
/// `web AC` where that quota's own name reads `web ACL`, which is the text AWS publishes and
/// is therefore carried as published rather than copy-edited here.
///
/// It states four further bindings once more: the REQUEST RATE one regional web ACL may
/// inspect is the quota published under `L-A85235F6` (100000 a second, in `Unit` `None`
/// because the window is stated in the quota's own name), the BYTES of one string match
/// (byte match) string the quota published under `L-5E8DF1EF` (200), the CUSTOM HEADERS of
/// one CUSTOM RESPONSE definition the quota published under `L-45C90A8A` (10, the
/// response-side sibling of the custom REQUEST definition plane published under
/// `L-CCCD1D7B`) and the IP ADDRESSES one RATE-BASED RULE may block the quota published
/// under `L-74EBD1DD`; and the `Description` published under `L-030B54CC` words its plane as
/// the statements ALLOWED WITHIN a rule group or web ACL rather than as a count PER one. The
/// CAPTCHA immunity time, the managed rule groups of one web ACL, the logging configurations
/// of one web ACL and the token domains of one web ACL those four bindings displaced name no
/// code any source available here states, so they are published under no row rather than
/// under another quota's code.
///
/// It states one further name and two further sentences: the plane published under
/// `L-74EBD1DD` is named for the UNIQUE IP addresses that CAN BE BLOCKED per rate-based rule,
/// and its sentence states that plane the same way, while the sentence published under
/// `L-5E8DF1EF` words its plane as the bytes you CAN CREATE in a string match (byte match)
/// string — each the distinct rule a client acts on rather than a paraphrase of it.
///
/// THE ADJUSTABILITY OF A CODE is reported by the recorded listing per CODE rather than per
/// plane, so every row below carries the adjustability recorded for ITS code — and, for a
/// row scoped to the web ACL, the level that follows from it: a plane the service raises
/// only for an individual resource is published at the `PER_RESOURCE` level, one it raises
/// per resource as well as account-wide at the `ALL` level, and one it raises only
/// account-wide at the `ACCOUNT` level. The recorded listing publishes the planes of one
/// regional WEB ACL — the protections associated with it, the custom request and response
/// headers, the custom response bodies and its token domains (`L-B32E8672`, `L-5B2F9B11`,
/// `L-71C2E81B`, `L-C5E4D334`, `L-2D9CB303`, `L-2B217866`, `L-9FD4FE94`, `L-11D00F38`,
/// `L-3D6A3ADF`, `L-08788A4E` and `L-E4E414A8`) — at the `PER_RESOURCE` level: an increase
/// for one of them is asked for FOR ONE WEB ACL, never account-wide. It also states the
/// quota published under `L-0E0676C4` (the ELB Proxy associations of one regional web ACL,
/// 100, a row of that same per-web-ACL class).
///
/// THE SENTENCE CLASS. AWS WAF words a regional quota as the plane the quota's own name
/// states followed by `for regional` — the recorded capacity-unit row reads `The maximum
/// number of web ACL capacity units allowed in a web ACL for regional.` — so a row of that
/// class carries that sentence with its own plane in it rather than one worded here. Where a
/// row's OWN published sentence is sourced it is carried verbatim, whatever the quota's name
/// reads, because the sentence a client string-matches is AWS's rather than this catalog's.
///
/// The
/// `GetSampledRequests` rate, the retained
/// managed-rule-group versions, the statement nesting depth of one rule, the rule groups
/// of one web ACL, the rule groups and regex pattern sets of a Region, the regular
/// expressions of one regex pattern set, the resources associated with one web ACL, the
/// rate-based rules of one web ACL, the challenge immunity time and the web ACLs of one
/// Firewall Manager policy this catalog used to key on those codes are NOT
/// published
/// here: no source available here states AWS's code for them, so they are left to the
/// default-quota-set gap rather than served under another quota's code. A row whose
/// published `Description` no source available here states carries none, rather than a
/// sentence this emulator words itself.
///
/// The per-web-ACL IP set references, the web ACLs of one CloudFront distribution and the
/// CloudFront body-inspection size, which this catalog used to key on `L-08788A4E`,
/// `L-E4E414A8` and `L-8B48556D`, the rules of one rule group,
/// the tags of one resource, the scope-down statements of one managed rule group reference,
/// the characters of one regular expression and the inspectable request-body size of a
/// regional resource, which this catalog used to key on `L-D9F31E8A`, `L-C5E4D334`,
/// `L-C5BCD850`, `L-B24834C1` and `L-91DEFBB6`, and the labels of one rule and the request
/// sampling window, which it used to key on `L-6F32B880` and `L-CCCD1D7B`, and the custom
/// headers of one rule and the rules excluded from one managed rule group reference, which it
/// used to key on `L-030B54CC` and `L-C928281E`, are left with no
/// code of their own — the
/// bindings above take those codes to the quotas AWS publishes under them, and vacate none
/// — and are therefore published under no row. The IP ADDRESSES of one IP SET, which this
/// catalog also used to key on `L-0A8A309C`, are published under `L-B24834C1`, the code the
/// recorded listing binds that plane to.
pub(in crate::state) fn wafv2_quotas() -> Vec<QuotaRow> {
    vec![
        // The CHARACTERS one regex pattern of the account may hold, which the recorded
        // listing publishes under this code as a per-account plane of the regional class.
        quota(
            "Maximum number of characters allowed in a regex pattern per account in WAF for \
             regional",
            200.0,
        )
        .code("L-0224FEE0")
        .fixed()
        .describe(
            "The maximum number of characters allowed in a regex pattern in your account \
             for regional.",
        ),
        // The REFERENCED STATEMENTS of one rule group or web ACL, which the recorded listing
        // publishes under this code at 50, with the sentence it states for the plane: AWS
        // words this one as the statements ALLOWED WITHIN a rule group or web ACL rather than
        // as a count PER one. The custom headers
        // of one rule this code had carried are left with no code of their own and are
        // therefore published under no row (see the header).
        quota(
            "Maximum number of referenced statements per rule group or web ACL in WAF for \
             regional",
            50.0,
        )
        .code("L-030B54CC")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of referenced statements allowed within a rule group or web \
             ACL for regional.",
        ),
        // The TEXT TRANSFORMATIONS of one RULE STATEMENT, which the recorded listing publishes
        // under this code under the name and the sentence it states for the plane — the plane
        // is counted on one rule STATEMENT rather than on one rule.
        quota(
            "Maximum number of text transformations per rule statement for regional",
            10.0,
        )
        .code("L-041DD6D3")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of text transformations per rule statement for regional.",
        ),
        // The AWS Verified Access INSTANCE associations of ONE regional web ACL, which the
        // recorded listing publishes under this code at 100: a row of the association class, so
        // it is counted on the web ACL and raised for an individual web ACL, under
        // the name and the sentence it states for the plane. The per-web-ACL IP set references
        // this code had carried are left with no code of their own and are therefore published
        // under no row (see the header).
        quota(
            "Maximum number of AWS Verified Access instance associations per web ACL in WAF \
             for regional",
            100.0,
        )
        .code("L-08788A4E")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of AWS Verified Access instance associations per web ACL for \
             regional.",
        ),
        // The SIZE IN KILOBYTES of the CUSTOM RESPONSE BODY CONTENT of one custom response
        // definition, which the recorded listing publishes under this code at 4: the service
        // states the unit in the quota's own name, so the row is published in `Unit` `None`
        // rather than in kilobytes, and it carries the sentence of the regional class with its
        // own plane in it (see the header). The IP addresses of one IP set this code had
        // carried are published under `L-B24834C1` below, the code the recorded listing binds
        // them to.
        quota(
            "Maximum size in kilobytes of the custom response body content for a single custom \
             response definition for regional",
            4.0,
        )
        .code("L-0A8A309C")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum size in kilobytes of the custom response body content for a single \
             custom response definition for regional.",
        ),
        // The ELB Proxy associations of ONE regional web ACL, which the recorded listing
        // publishes under this code at 100: a row of the association class, so it is counted
        // on the web ACL and raised for an individual web ACL, under the name it states for
        // the plane. Its published sentence is not among the data available here, so the row
        // carries the sentence of the regional class with its own plane in it (see the
        // header), marked here rather than cited.
        quota(
            "Maximum number of ELB Proxy associations per web ACL in WAF for regional",
            100.0,
        )
        .code("L-0E0676C4")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe("The maximum number of ELB Proxy associations per web ACL for regional."),
        // The TOKEN DOMAINS of one regional web ACL, which the recorded listing publishes
        // under this code under the name it states for the plane. The regex pattern sets of
        // a Region this code had carried are left with no code of their own and are
        // therefore published under no row (see the header).
        quota("Number of token domains per web ACL for regional", 10.0)
            .code("L-11D00F38")
            .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
            .counted_per_resource()
            .describe("The number of token domains per web ACL for regional."),
        // The PATTERNS one regex pattern set of the account may hold, which the recorded
        // listing publishes under this code as a per-account plane of the regional class.
        // The regular expressions of one regex pattern set this code had carried are left
        // with no code of their own and are therefore published under no row (see the
        // header).
        quota(
            "Maximum number of patterns in a regex pattern set per account in WAF for \
             regional",
            10.0,
        )
        .code("L-291AF103")
        .fixed()
        .describe(
            "The maximum number of patterns in a regex pattern set you can create in your \
             account for regional.",
        ),
        // The Amazon Bedrock AgentCore Gateway associations of ONE regional web ACL, which
        // the recorded listing publishes under this code: a row of the association class,
        // so it is counted on the web ACL and raised for an individual web ACL.
        // The rule groups of a Region this code had carried are left with no code of their
        // own and are therefore published under no row (see the header).
        quota(
            "Maximum number of Amazon Bedrock AgentCore Gateway associations per web ACL in \
             WAF for regional",
            100.0,
        )
        .code("L-2B217866")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of Amazon Bedrock AgentCore Gateway associations per web ACL \
             for regional.",
        ),
        // The CUSTOM REQUEST HEADERS of one regional web ACL or rule group, which the
        // recorded listing publishes under this code as ADJUSTABLE and as a quota OF the
        // web ACL, raised for an individual web ACL, under the sentence of the regional class
        // and the name of the per-web-ACL-or-rule-group class (`L-71C2E81B`).
        quota(
            "Maximum number of custom request headers per web ACL or rule group for \
             regional",
            100.0,
        )
        .code("L-2D9CB303")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of custom request headers per web ACL or rule group for \
             regional.",
        ),
        // The WEB ACLS one account may create for regional, which the recorded listing
        // publishes under this code: a per-account plane of the regional class, metered by the
        // `AWS/Usage` `ResourceCount` of that plane's own series — naming the metric also
        // carries the window those counts are published over — under the name and the sentence
        // it states for the plane, which words it as the web ACLs YOU CAN CREATE in your
        // account, the way its sibling account planes (`L-D6DA96AE`, `L-C5BCD850`,
        // `L-BF0029B0`) are worded.
        quota("Maximum web ACLs per account in WAF for regional", 100.0)
            .code("L-2EC3DE7B")
            .metric(usage_metric(
                WAF_USAGE_METRIC_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "WebAclsPerAccountRegional"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of web ACLs you can create in your account for regional.",
            ),
        // The AWS App Runner SERVICE associations of ONE regional web ACL, which the
        // recorded listing publishes under this code under the name it states for the plane,
        // at the limit the class's other association planes are published at. The
        // rate-based rules of one web ACL this code had carried are left with no code of
        // their own and are therefore published under no row (see the header).
        quota(
            "Maximum number of AWS App Runner service associations per web ACL in WAF for \
             regional",
            100.0,
        )
        .code("L-3D6A3ADF")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of AWS App Runner service associations per web ACL for \
             regional.",
        ),
        // The CUSTOM HEADERS of one CUSTOM RESPONSE DEFINITION, which the recorded listing
        // publishes under this code at 10 — the response-side sibling of the custom REQUEST
        // definition plane published under `L-CCCD1D7B`, a bare count rather than a measured
        // window. The logging configurations of one web ACL this code had carried are left
        // with no code of their own and are therefore published under no row (see the header).
        quota(
            "Maximum number of custom headers for a single custom response definition for \
             regional",
            10.0,
        )
        .code("L-45C90A8A")
        .fixed()
        .describe(
            "The maximum number of custom headers for a single custom response definition \
             for regional.",
        ),
        // The AWS AppSync GraphQL API associations of ONE regional web ACL, which AWS
        // publishes as adjustable for an individual web ACL as well as for the account,
        // counted on the web ACL.
        quota(
            "Maximum number of AWS AppSync GraphQL API associations per web ACL in WAF for \
             regional",
            100.0,
        )
        .code("L-5B2F9B11")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of AWS AppSync GraphQL API associations per web ACL for \
             regional.",
        ),
        // The BYTES one string match (byte match) string may hold, which the recorded listing
        // publishes under this code at 200 — a measured size the service states the unit of in
        // the quota's own name, so the row is published in `Unit` `None`. The managed rule
        // groups of one web ACL this code had carried are left with no code of their own and
        // are therefore published under no row (see the header).
        quota(
            "Maximum number of bytes in a string match (byte match) string in WAF for \
             regional",
            200.0,
        )
        .code("L-5E8DF1EF")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of bytes you can create in a string match (byte match) string \
             for regional.",
        ),
        // The combined SIZE IN KILOBYTES of all RESPONSE BODY CONTENT of one rule group or one
        // web ACL, which the recorded listing publishes under this code: the service states the
        // unit in the quota's own name, so the row is published in `Unit` `None` rather than in
        // kilobytes, under the name and the sentence it states for the plane — a sentence AWS
        // publishes with `web AC` where the name reads `web ACL`, carried as published rather
        // than copy-edited here. The labels of one
        // rule this code had carried are left with no code of their own and are therefore
        // published under no row (see the header).
        quota(
            "Maximum combined size in kilobytes of all response body content for a single rule \
             group or a single web ACL for regional",
            50.0,
        )
        .code("L-6F32B880")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum combined size in kilobytes of all response body content for a single \
             rule group or a single web AC for regional.",
        ),
        // The custom response bodies of one regional web ACL or rule group, which the
        // recorded listing publishes under this code as ADJUSTABLE and as a quota OF the
        // web ACL — so the row carries that level and that resource type — under the name
        // and the sentence it states for it.
        quota(
            "Maximum number of custom response bodies per web ACL or rule group for \
             regional",
            50.0,
        )
        .code("L-71C2E81B")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of custom response bodies per web ACL or rule group for \
             regional.",
        ),
        // The UNIQUE IP ADDRESSES one RATE-BASED RULE may block, which the recorded listing
        // publishes under this code at 10,000 under the name and the sentence it states for the
        // plane: the plane counts the DISTINCT addresses the rule can block, which is why both
        // name and sentence word it as the unique addresses that CAN BE blocked. The token
        // domains of one web ACL this code had carried are left with no code of their own and
        // are therefore published under no row.
        quota(
            "Maximum number of unique IP addresses that can be blocked per rate-based rule for \
             regional",
            10_000.0,
        )
        .code("L-74EBD1DD")
        .fixed()
        .describe(
            "The maximum number of unique IP addresses that can be blocked per rate-based rule \
             for regional.",
        ),
        // The request body AWS WAF inspects for the two protections this row's own name lists,
        // which the recorded listing publishes under this code: the service states the unit in
        // the name, so the row is published in `Unit` `None` rather than in bytes, and its
        // figure is the kilobytes AWS's published WAF quotas give those two protections
        // ([`PUBLISHED_ALB_APPSYNC_BODY_INSPECTION_KILOBYTES`]). The CloudFront body-inspection
        // size this code had carried is left with no code of its own and is therefore published
        // under no row (see the header).
        quota(
            "Maximum size in kilobytes of a web request body that can be inspected for \
             Application Load Balancer and AWS AppSync protections",
            PUBLISHED_ALB_APPSYNC_BODY_INSPECTION_KILOBYTES,
        )
        .code("L-8B48556D")
        .fixed()
        .describe(
            "The maximum size in kilobytes of a web request body that can be inspected for \
             Application Load Balancer and AWS AppSync protections.",
        ),
        // The WEB ACL CAPACITY UNITS of ONE regional RULE GROUP, which the recorded listing
        // publishes under this code: a bare COUNT of capacity units, counted on the RULE
        // GROUP rather than on a web ACL — so the row names that resource type — under the
        // name and the sentence of the capacity-unit class as this service words it for its
        // web ACL plane (`L-D9F31E8A`). Its published figure is the one the recorded listing
        // states under this code ([`PUBLISHED_RULE_GROUP_CAPACITY_UNITS`]). The
        // inspectable request-body size of a regional resource this code had carried is left
        // with no code of its own and is therefore published under no row (see the header).
        quota(
            "Maximum number of web ACL capacity units in a rule group in WAF for regional",
            PUBLISHED_RULE_GROUP_CAPACITY_UNITS,
        )
        .code("L-91DEFBB6")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::RuleGroup")
        .counted_per_resource()
        .describe(
            "The maximum number of web ACL capacity units allowed in a rule group for \
             regional.",
        ),
        // The RATE-BASED STATEMENTS of one regional RULE GROUP, which the recorded listing
        // publishes under this code at 4 and counted on the RULE GROUP rather than on a web
        // ACL — so the row names that resource type — with the sentence of the regional
        // class. The web ACLs of one Firewall Manager policy this code had carried are left
        // with no code of their own and are therefore published under no row (see the
        // header).
        quota(
            "Maximum number of rate-based statements per rule group in WAF for regional",
            4.0,
        )
        .code("L-9E6FF091")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::RuleGroup")
        .counted_per_resource()
        .describe(
            "The maximum number of rate-based statements allowed in a rule group for \
             regional.",
        ),
        // The Amazon Cognito USER POOL associations of ONE regional web ACL, which the
        // recorded listing publishes under this code at 100: a row of the association
        // class, counted on the web ACL and raised for an individual web ACL. The
        // resources associated with one web ACL this code had carried are left with no code
        // of their own and are therefore published under no row (see the header).
        quota(
            "Maximum number of Amazon Cognito user pool associations per web ACL in WAF for \
             regional",
            100.0,
        )
        .code("L-9FD4FE94")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of Amazon Cognito user pool associations per web ACL for \
             regional.",
        ),
        // The REQUEST RATE one regional web ACL may inspect, which the recorded listing
        // publishes under this code at 100,000 requests a second: a rate the service states
        // the window of in the quota's own name, so the row is published in `Unit` `None`
        // rather than in a measured unit, with the sentence it states for the plane. The
        // CAPTCHA immunity time this code had carried is left with no code of its own and is
        // therefore published under no row (see the header).
        quota(
            "Maximum number of requests per second per web ACL for regional",
            100_000.0,
        )
        .code("L-A85235F6")
        .adjustable_at(LEVEL_ALL, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe("The maximum number of requests per second per web ACL for regional."),
        // The RATE-BASED STATEMENTS of one regional web ACL, which the recorded listing
        // publishes under this code at 10 as a bare COUNT — `Unit` `None` rather than a
        // measure — with the sentence of the regional class. The challenge immunity time
        // this code had carried is left with no code of its own and is therefore published
        // under no row (see the header).
        quota(
            "Maximum number of rate-based statements per web ACL in WAF for regional",
            10.0,
        )
        .code("L-B1635397")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of rate-based statements allowed in a web ACL for regional.",
        ),
        // The IP ADDRESSES one IP SET may hold, which the recorded listing publishes under
        // this code at 10000, counted on the IP SET rather than on a web ACL — so the row
        // names that resource type — with the sentence of the regional class. The characters
        // of one regular expression this code had carried are left with no code of their own
        // and are therefore published under no row (see the header).
        quota(
            "Maximum number of IP addresses in an IP set in WAF for regional",
            10_000.0,
        )
        .code("L-B24834C1")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::IPSet")
        .counted_per_resource()
        .describe("The maximum number of IP addresses allowed in an IP set for regional."),
        // The API Gateway REST API associations of ONE regional web ACL, which AWS
        // publishes as adjustable for an individual web ACL as well as for the account,
        // counted on the web ACL.
        quota(
            "Maximum number of Amazon API Gateway REST API associations per web ACL in WAF \
             for regional",
            100.0,
        )
        .code("L-B32E8672")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of Amazon API Gateway REST API associations per web ACL for \
             regional.",
        ),
        // The account's regional REGEX PATTERN SETS, metered by the `AWS/Usage`
        // `ResourceCount` of that plane: naming the metric also carries the window those
        // counts are published over.
        quota("Maximum regex pattern sets per account in WAF for regional", 10.0)
            .code("L-BF0029B0")
            .metric(usage_metric(
                WAF_USAGE_METRIC_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "RegexPatternSetsPerAccountRegional"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of regex pattern sets you can create in your account \
                 for regional.",
            ),
        // The RULE GROUPS one account may create for regional, which the recorded listing
        // publishes under this code at 100: a per-account plane of the regional class,
        // metered by the `AWS/Usage` `ResourceCount` of that plane's own series — naming the
        // metric also carries the window those counts are published over. The scope-down
        // statements of one managed rule group reference this code had carried are left with
        // no code of their own and are therefore published under no row (see the header).
        quota(
            "Maximum rule groups per account in WAF for regional",
            100.0,
        )
        .code("L-C5BCD850")
        .metric(usage_metric(
            WAF_USAGE_METRIC_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", "RuleGroupsPerAccountRegional"),
                ("Type", "Resource"),
            ],
        ))
        .describe(
            "The maximum number of rule groups you can create in your account for regional.",
        ),
        // The ALB associations of ONE regional web ACL, which the
        // recorded listing publishes under this code as adjustable and as a quota of the
        // web ACL, like the other association planes of the class, under the name it states
        // for it — which names the load balancer by its initials. Its published limit is
        // not among the data available here, so it carries the one the class's other
        // association planes are published at, marked here rather than cited.
        quota(
            "Maximum number of ALB associations per web ACL in WAF for regional",
            100.0,
        )
        .code("L-C5E4D334")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe("The maximum number of ALB associations per web ACL for regional."),
        // The MINIMUM REQUEST RATE a rate-based rule may be defined with, which the recorded
        // listing publishes under this code at 10: a floor rather than a ceiling, and a plane
        // of the regional class, so it carries the sentence of that class with its own plane in
        // it (see the header). The rules excluded from one managed rule group reference this
        // code had carried are left with no code of their own and are therefore published under
        // no row (see the header).
        quota(
            "Minimum request rate that can be defined for a rate-based rule for regional",
            10.0,
        )
        .code("L-C928281E")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The minimum request rate that can be defined for a rate-based rule for regional.",
        ),
        // The CUSTOM HEADERS of one CUSTOM REQUEST DEFINITION, which the recorded listing
        // publishes under this code at 10 in `Unit` `None` — a bare COUNT of headers rather
        // than a measured window — under the name it states for the plane and the sentence of
        // the regional class. The request sampling window this code had carried is left with no
        // code of its own and is therefore published under no row (see the header).
        quota(
            "Maximum number of custom headers for a single custom request definition for \
             regional",
            10.0,
        )
        .code("L-CCCD1D7B")
        .fixed()
        .describe(
            "The maximum number of custom headers for a single custom request definition for \
             regional.",
        ),
        // The account's regional IP sets, metered by the `AWS/Usage` `ResourceCount` of
        // that plane: naming the metric also carries the window those counts are published
        // over.
        quota("Maximum IP sets per account in WAF for regional", 100.0)
            .code("L-D6DA96AE")
            .metric(usage_metric(
                WAF_USAGE_METRIC_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "IpSetsPerAccountRegional"),
                    ("Type", "Resource"),
                ],
            ))
            .describe("The maximum number of IP sets you can create in your account for regional."),
        // The request body AWS WAF inspects for the protections the quota's own name
        // lists, which the service publishes in kilobytes with the unit in that name.
        quota(
            "Maximum size in kilobytes of a web request body that can be inspected for \
             CloudFront, API Gateway, Amazon Cognito, App Runner, and Verified Access \
             protections",
            64.0,
        )
        .code("L-D95DED7E")
        .fixed()
        .describe(
            "The maximum size in kilobytes of a web request body that can be inspected for \
             CloudFront, API Gateway, Amazon Cognito, App Runner, and Verified Access \
             protections.",
        ),
        // The WEB ACL CAPACITY UNITS of ONE regional web ACL, which the recorded listing
        // publishes under this code as a quota of the web ACL and as NOT adjustable.
        quota(
            "Maximum number of web ACL capacity units in a web ACL in WAF for regional",
            5000.0,
        )
        .code("L-D9F31E8A")
        .fixed()
        .adjustable_at(LEVEL_ACCOUNT, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of web ACL capacity units allowed in a web ACL for \
             regional.",
        ),
        // The CUSTOM RESPONSE HEADERS of one regional web ACL or rule group, which the recorded
        // listing publishes under this code at 100: a row of the per-web-ACL-or-rule-group
        // class, so it is counted on the web ACL and raised for an individual web ACL,
        // under the name and the sentence it states for the plane — the sentence
        // of the regional class, like its custom-REQUEST-header sibling (`L-2D9CB303`). The web
        // ACLs of one CloudFront distribution this code had carried are left with no code of
        // their own and are therefore published under no row (see the header).
        quota(
            "Maximum number of custom response headers per web ACL or rule group for \
             regional",
            100.0,
        )
        .code("L-E4E414A8")
        .adjustable_at(LEVEL_PER_RESOURCE, "AWS::WAFv2::WebACL")
        .counted_per_resource()
        .describe(
            "The maximum number of custom response headers per web ACL or rule group for \
             regional.",
        ),
    ]
}

/// The name `AWS/Usage` publishes AWS WAF's RESOURCE counts under.
///
/// SOURCE: the recorded default-quota listing of `wafv2`, whose metered row carries this
/// `Service` dimension. It is the dimension value a `GetMetricData` query has to name for
/// one of these counts, so it is held once here rather than spelled at each row.
const WAF_USAGE_METRIC_SERVICE: &str = "AWS WAF";

/// The default WEB ACL CAPACITY UNITS AWS publishes for one regional RULE GROUP.
///
/// SOURCE: the recorded default-quota listing of `wafv2`, which publishes the capacity units
/// of one rule group at this figure under `L-91DEFBB6` — the same figure it publishes for the
/// capacity units of one web ACL. It is held here rather than spelled at the row so the figure
/// and the plane it belongs to are stated together.
const PUBLISHED_RULE_GROUP_CAPACITY_UNITS: f64 = 5000.0;

/// The KILOBYTES of a web request body AWS WAF inspects for Application Load Balancer and AWS
/// AppSync protections.
///
/// SOURCE: AWS's published AWS WAF quotas (the "AWS WAF quotas" page of the AWS WAF Developer
/// Guide), which publishes the inspectable body size of those two protections at this figure,
/// beside the 64 kilobytes it publishes for the protections the sibling row (`L-D95DED7E`)
/// names. The recorded listing states which code the plane is published under and that it is
/// published in `Unit` `None` but not the figure under it, so the published figure is carried
/// here and named rather than spelled at the row.
const PUBLISHED_ALB_APPSYNC_BODY_INSPECTION_KILOBYTES: f64 = 8.0;
