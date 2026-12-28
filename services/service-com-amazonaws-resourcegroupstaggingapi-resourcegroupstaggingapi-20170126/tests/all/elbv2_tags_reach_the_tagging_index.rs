// SPDX-License-Identifier: CC0-1.0

//! An Elastic Load Balancing resource tagged through ELBv2's OWN tag plane is a row of the
//! Resource Groups Tagging index.
//!
//! # The rule
//!
//! The tag set the service that OWNS a resource holds for it is what the tagging index
//! reports for that resource in the Region the resource lives in, keyed by the ARN that
//! service minted — so `GetResources` selects an Elastic Load Balancing resource by its
//! `TagFilters` and by `ResourceTypeFilters` in the `service[:resourceType]` spelling the
//! resource's own ARN embeds, reports the values byte for byte, and reports a resource
//! nothing tagged in no answer at all ("GetResources does not return untagged resources",
//! that operation's own documentation). ELBv2's `AddTags` is what puts a key there and its
//! `RemoveTags` is what takes it away, so a resource whose last key is withdrawn leaves the
//! index.
//!
//! # Why this suite is here
//!
//! Two crates have to agree for the rule to hold — Elastic Load Balancing owns and stores
//! the tag set of each of its resources, this API projects it — so the suite mounts both
//! services on ONE engine, which is how the emulator runs. It lives in THIS crate, beside
//! `elb_tagged_resource_index` whose harness it shares, because this crate already depends
//! on the service that owns the resource: a suite that needs this crate and one other
//! belongs in this test binary rather than in the router's, whose one target links every
//! service crate of the workspace and has to stay inside the link budget the merge gate
//! measures.
//!
//! One tag write is one row of the rule above, so the estate below spans the taggable KINDS
//! (load balancer, target group, listener, rule), how the tag got onto the resource (its
//! create's `Tags`, a later `AddTags`, an `AddTags` that overwrites a key the create
//! carried), the value shapes that have to survive the round trip (ASCII, an empty value, a
//! Unicode one), and a resource nothing ever tagged.
//!
//! Nothing here waits on a clock: the index is projected from the owning service's store at
//! query time, so every assertion is made on the answer to the very next call.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness of the sibling suite over the same two services, ONCE: the router carrying
// both on one engine, the awsQuery caller and readers of the owning service, and the
// readings of a `GetResources` page. A suite that writes its own drifts from the one beside
// it, which is exactly what the byte-for-byte tag values below would hide.
use crate::elb_tagged_resource_index::{
    action, elb_ok, elb_tags, emulator, expected, p, page_arns, page_tags, require, tag_fields,
    tagging,
};

/// The tag key the whole estate carries, so one query reaches every row.
const KEY: &str = "sim2real";

/// The VPC the estate's target groups live in.
const VPC: &str = "vpc-12345678";

/// A Unicode tag value, so the index is asserted to carry a value byte for byte rather than
/// a value it could have transliterated.
///
/// Letters of three scripts and the separator the key pattern allows: `Tag$Value` is
/// `@pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, so a value is Unicode LETTERS, marks of
/// separation, digits and that punctuation — a symbol such as an emoji is outside it and is
/// refused, which the service's own tag suites pin.
const UNICODE_VALUE: &str = "naïve-日本語-Ωμέγα";

/// One tagging-API operation that must answer 200.
async fn tagging_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = tagging(router, operation, body.clone()).await;
    assert_eq!(
        status, 200,
        "{operation} with {body} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Write `tags` to `arn` through Elastic Load Balancing's own tag plane.
async fn add_tags(router: &MultiServiceRouter, arn: &str, tags: &[(&str, &str)]) {
    let mut form = action("AddTags");
    form.push(p("ResourceArns.member.1", arn));
    form.extend(tag_fields(tags));
    let _ = elb_ok(router, &form).await;
}

/// Withdraw `keys` from `arn` through Elastic Load Balancing's own tag plane.
async fn remove_tags(router: &MultiServiceRouter, arn: &str, keys: &[&str]) {
    let mut form = action("RemoveTags");
    form.push(p("ResourceArns.member.1", arn));
    for (index, key) in keys.iter().enumerate() {
        form.push(p(&format!("TagKeys.member.{}", index + 1), key));
    }
    let _ = elb_ok(router, &form).await;
}

/// The ARNs one `GetResources` request selects, in ARN order.
async fn selected(router: &MultiServiceRouter, request: Value) -> Vec<String> {
    let body = tagging_ok(router, "GetResources", request).await;
    sorted(&page_arns(&body))
}

/// One resource of the estate: the kind, how its tags got onto it, and the set it carries
/// once every write has landed.
struct Row {
    case: &'static str,
    /// The `service:resourceType` key the tagging API names this resource by, which is the
    /// leading segment of the resource field of the ARN Elastic Load Balancing minted for it
    /// (`GetResources$ResourceTypeFilters`: "the same as that embedded in a resource's ARN").
    resource_type: &'static str,
    /// The pairs the resource's own create declares, where its create takes `Tags`.
    seeded: &'static [(&'static str, &'static str)],
    /// The pairs a later `AddTags` writes.
    written: &'static [(&'static str, &'static str)],
    /// The set the resource carries afterwards, by the rule `AddTags` states ("If a resource
    /// already has a tag with the same key, AddTags updates its value"), computed from the
    /// declarations rather than read back out of an answer.
    settled: &'static [(&'static str, &'static str)],
}

/// The estate: one resource of each taggable kind an ELBv2 create or tag write can reach,
/// each tagged a different way, beside a target group nothing ever tagged.
const ROWS: &[Row] = &[
    Row {
        case: "a load balancer tagged by its own create",
        resource_type: "elasticloadbalancing:loadbalancer",
        seeded: &[(KEY, "true")],
        written: &[],
        settled: &[(KEY, "true")],
    },
    Row {
        case: "a target group whose create's value a later write overwrites",
        resource_type: "elasticloadbalancing:targetgroup",
        seeded: &[(KEY, "true"), ("Owner", "platform")],
        written: &[(KEY, "overwritten"), ("Owner", "")],
        settled: &[("Owner", ""), (KEY, "overwritten")],
    },
    Row {
        case: "a listener tagged only after the fact",
        resource_type: "elasticloadbalancing:listener",
        seeded: &[],
        written: &[(KEY, UNICODE_VALUE)],
        settled: &[(KEY, UNICODE_VALUE)],
    },
    Row {
        case: "a rule tagged by its own create",
        resource_type: "elasticloadbalancing:listener-rule",
        seeded: &[(KEY, "true"), ("Tier", "gold")],
        written: &[],
        settled: &[(KEY, "true"), ("Tier", "gold")],
    },
    Row {
        case: "a target group nothing ever tagged",
        resource_type: "elasticloadbalancing:targetgroup",
        seeded: &[],
        written: &[],
        settled: &[],
    },
];

/// The estate the rule is read over, with the ARNs Elastic Load Balancing minted.
struct Estate {
    router: MultiServiceRouter,
    /// `case -> ARN`, for every row of [`ROWS`].
    arns: BTreeMap<&'static str, String>,
}

impl Estate {
    /// Create the estate through Elastic Load Balancing's own API.
    async fn create() -> Self {
        let router = emulator();
        let mut arns: BTreeMap<&'static str, String> = BTreeMap::new();

        // The load balancer every listener and rule below hangs off, which is itself one row.
        let load_balancer_row = &ROWS[0];
        let mut form = action("CreateLoadBalancer");
        form.extend([
            p("Name", "tagindex-alb"),
            p("Subnets.member.1", "subnet-11111111"),
            p("Subnets.member.2", "subnet-22222222"),
        ]);
        form.extend(tag_fields(load_balancer_row.seeded));
        let created = elb_ok(&router, &form).await;
        let load_balancer = require(&created, "LoadBalancerArn");
        arns.insert(load_balancer_row.case, load_balancer.clone());

        // The tagged target group, which the listener and the rule forward to.
        let group_row = &ROWS[1];
        let mut form = action("CreateTargetGroup");
        form.extend([
            p("Name", "tagindex-tg"),
            p("Protocol", "HTTP"),
            p("Port", "80"),
            p("VpcId", VPC),
        ]);
        form.extend(tag_fields(group_row.seeded));
        let created = elb_ok(&router, &form).await;
        let target_group = require(&created, "TargetGroupArn");
        arns.insert(group_row.case, target_group.clone());

        // The listener, tagged only afterwards.
        let listener_row = &ROWS[2];
        let mut form = action("CreateListener");
        form.extend([
            p("LoadBalancerArn", &load_balancer),
            p("Protocol", "HTTP"),
            p("Port", "80"),
            p("DefaultActions.member.1.Type", "forward"),
            p("DefaultActions.member.1.TargetGroupArn", &target_group),
        ]);
        let created = elb_ok(&router, &form).await;
        let listener = require(&created, "ListenerArn");
        arns.insert(listener_row.case, listener.clone());

        // The rule, tagged by its own create.
        let rule_row = &ROWS[3];
        let mut form = action("CreateRule");
        form.extend([
            p("ListenerArn", &listener),
            p("Priority", "10"),
            p("Conditions.member.1.Field", "path-pattern"),
            p("Conditions.member.1.Values.member.1", "/index"),
            p("Actions.member.1.Type", "forward"),
            p("Actions.member.1.TargetGroupArn", &target_group),
        ]);
        form.extend(tag_fields(rule_row.seeded));
        let created = elb_ok(&router, &form).await;
        arns.insert(rule_row.case, require(&created, "RuleArn"));

        // The target group nothing tags.
        let untagged_row = &ROWS[4];
        let mut form = action("CreateTargetGroup");
        form.extend([
            p("Name", "tagindex-untagged-tg"),
            p("Protocol", "HTTP"),
            p("Port", "8080"),
            p("VpcId", VPC),
        ]);
        let created = elb_ok(&router, &form).await;
        arns.insert(untagged_row.case, require(&created, "TargetGroupArn"));

        for row in ROWS {
            if !row.written.is_empty() {
                add_tags(&router, &arns[row.case], row.written).await;
            }
        }

        Self { router, arns }
    }

    /// The ARN of the row whose case is `case`.
    fn arn(&self, case: &str) -> String {
        self.arns
            .get(case)
            .unwrap_or_else(|| panic!("the estate holds no row {case:?}"))
            .clone()
    }

    /// The ARNs of the rows that carry at least one tag, in ARN order.
    fn tagged(&self) -> Vec<String> {
        let arns: Vec<String> = ROWS
            .iter()
            .filter(|row| !row.settled.is_empty())
            .map(|row| self.arn(row.case))
            .collect();
        sorted(&arns)
    }
}

#[tokio::test]
async fn elbv2_tag_writes_are_what_the_tagging_index_reports() {
    let estate = Estate::create().await;
    let router = &estate.router;

    // 1. Every tagged resource is reported with the set its owner holds — read from the
    //    index and from Elastic Load Balancing's own `DescribeTags`, which must agree.
    let body = tagging_ok(
        router,
        "GetResources",
        json!({ "TagFilters": [{ "Key": KEY }] }),
    )
    .await;
    let indexed = page_arns(&body);
    for row in ROWS {
        let arn = estate.arn(row.case);
        let want = expected(row.settled);
        let owned = elb_tags(router, &arn).await;
        assert_eq!(
            owned, want,
            "case {:?}: Elastic Load Balancing must hold {want:?} for {arn}, got {owned:?}",
            row.case
        );
        if row.settled.is_empty() {
            // "GetResources does not return untagged resources."
            assert!(
                !indexed.contains(&arn),
                "case {:?}: an untagged resource is in no answer, got {indexed:?}",
                row.case
            );
            continue;
        }
        assert!(
            indexed.contains(&arn),
            "case {:?}: the index must report {arn}, got {indexed:?}",
            row.case
        );
        let reported = page_tags(&body, &arn);
        assert_eq!(
            reported, want,
            "case {:?}: the index must report the owner's own set for {arn}, got {reported:?}",
            row.case
        );
    }

    // 2. The selections: the key alone, the key with a value, the bare service token, each
    //    qualified resource type, and the resource list — the forms a discovering client
    //    uses, each over the estate above.
    let tagged = estate.tagged();
    let load_balancer = estate.arn("a load balancer tagged by its own create");
    let group = estate.arn("a target group whose create's value a later write overwrites");
    let listener = estate.arn("a listener tagged only after the fact");
    let rule = estate.arn("a rule tagged by its own create");
    let untagged = estate.arn("a target group nothing ever tagged");

    // (case, the request, the ARNs it must select in ARN order)
    let queries: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "the key alone",
            json!({ "TagFilters": [{ "Key": KEY }] }),
            tagged.clone(),
        ),
        (
            "the key with the value only the load balancer and the rule carry",
            json!({ "TagFilters": [{ "Key": KEY, "Values": ["true"] }] }),
            sorted(&[load_balancer.clone(), rule.clone()]),
        ),
        (
            "the key with the Unicode value only the listener carries",
            json!({ "TagFilters": [{ "Key": KEY, "Values": [UNICODE_VALUE] }] }),
            vec![listener.clone()],
        ),
        (
            "the key with a value nothing carries",
            json!({ "TagFilters": [{ "Key": KEY, "Values": ["no-such-value"] }] }),
            Vec::new(),
        ),
        (
            "two filters, both of which the target group satisfies",
            json!({ "TagFilters": [
                { "Key": KEY, "Values": ["overwritten"] },
                { "Key": "Owner" },
            ] }),
            vec![group.clone()],
        ),
        (
            "the bare service token",
            json!({ "ResourceTypeFilters": ["elasticloadbalancing"] }),
            tagged.clone(),
        ),
        (
            "the load balancer resource type",
            json!({ "ResourceTypeFilters": ["elasticloadbalancing:loadbalancer"] }),
            vec![load_balancer.clone()],
        ),
        (
            "the target group resource type",
            json!({ "ResourceTypeFilters": ["elasticloadbalancing:targetgroup"] }),
            vec![group.clone()],
        ),
        (
            "the listener resource type",
            json!({ "ResourceTypeFilters": ["elasticloadbalancing:listener"] }),
            vec![listener.clone()],
        ),
        (
            "the rule resource type",
            json!({ "ResourceTypeFilters": ["elasticloadbalancing:listener-rule"] }),
            vec![rule.clone()],
        ),
        (
            "the resource list naming one tagged and one untagged resource",
            json!({ "ResourceARNList": [group.clone(), untagged.clone()] }),
            vec![group.clone()],
        ),
    ];

    for (case, request, want) in &queries {
        let answered = selected(router, request.clone()).await;
        assert_eq!(
            &answered, want,
            "case {case:?}: expected {want:?}, got {answered:?}"
        );
    }

    // Every qualified type a row declares is one the index answers to, so no kind of this
    // service is reachable only through the bare token.
    for row in ROWS {
        if row.settled.is_empty() {
            continue;
        }
        let answered = selected(
            router,
            json!({ "ResourceTypeFilters": [row.resource_type] }),
        )
        .await;
        assert!(
            answered.contains(&estate.arn(row.case)),
            "case {:?}: {} must select it, got {answered:?}",
            row.case,
            row.resource_type
        );
    }

    // 3. The withdrawal: a resource whose last key the owner takes away leaves the index,
    //    while a resource that keeps a key stays — and the key that stayed is reported.
    remove_tags(router, &listener, &[KEY]).await;
    remove_tags(router, &group, &[KEY]).await;
    let body = tagging_ok(
        router,
        "GetResources",
        json!({ "ResourceTypeFilters": ["elasticloadbalancing"] }),
    )
    .await;
    let after = page_arns(&body);
    assert!(
        !after.contains(&listener),
        "case a resource whose last key was withdrawn: expected it out of the index, got \
         {after:?}"
    );
    let kept = expected(&[("Owner", "")]);
    assert!(
        after.contains(&group),
        "case a resource that kept one key: expected it in the index, got {after:?}"
    );
    assert_eq!(
        page_tags(&body, &group),
        kept,
        "case a resource that kept one key: expected {kept:?} in the index, got {body}"
    );
    assert_eq!(
        elb_tags(router, &group).await,
        kept,
        "case a resource that kept one key: the owner must hold exactly what the index reports"
    );
}

/// `arns`, sorted — the order [`selected`] answers in.
fn sorted(arns: &[String]) -> Vec<String> {
    let mut sorted = arns.to_vec();
    sorted.sort();
    sorted
}
