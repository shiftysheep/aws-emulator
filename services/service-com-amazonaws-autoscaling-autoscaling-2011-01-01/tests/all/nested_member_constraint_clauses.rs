// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationError` of this service's boundary states about a member of a structure a
//! request body NESTS, and WHEN a group create weighs each half of the request — over the
//! awsQuery wire.
//!
//! The rules under test, each of which holds at whatever depth the member sits:
//!
//! * a constraint broken by one of a list's ELEMENTS is stated ONCE at the LIST member — the
//!   whole list as the value, the member named with no position and no collection step, and the
//!   element shape's WHOLE declared constraint set nested inside
//!   `Member must satisfy constraint: [ … ]` — including the value SET of an enumerated element
//!   shape;
//! * a member's modelled character class is a rule about the REQUEST: a value outside it is
//!   refused before anything is resolved, naming the member and printing the class, so a
//!   malformed reference is never answered from a state lookup;
//! * a `@pattern` requirement prints the expression this service PUBLISHES for the member's
//!   shape — the class alone for the string shapes whose pair is the model's own wrapping, and
//!   the model's text with its anchors for the machine-image identifier;
//! * a create resolves the LAUNCH SOURCE the request names before it weighs the group's
//!   ASSOCIATIONS and its PLACEMENT, so a request wrong in two ways is told about the launch
//!   source;
//! * two values a group's configuration is held to beyond what its model declares: the Amazon
//!   EC2 health check is the one every group runs, so a `HealthCheckType` naming it beside
//!   another type is refused, and a tag names the only kind of resource this service tags.
//!
//! Each table spans what its rule generalises over — which structure the member sits in and how
//! deep, which constraint class the value broke, which element of the nesting collection carried
//! it, and which other half of the request is also wrong — and asserts the WHOLE message of
//! every row, so no row can pass by being refused for another reason.

use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, xml_unescape};

/// The error code Amazon EC2 Auto Scaling answers every refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The expression every string shape of this model declares, as the MODEL writes it
/// (`smithy_query(query="shape",shape="XmlString,XmlStringMaxLen255")`) — the printable range,
/// with the planes above the Basic Multilingual Plane written as the UTF-16 surrogate-pair range
/// that encodes them.
const XML_STRING_PATTERN: &str =
    r"[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*";

/// The expression `AllowedInstanceType` and `ExcludedInstance` declare, as a clause prints it
/// (`smithy_query(query="shape",shape="AllowedInstanceTypes,ExcludedInstanceTypes")`).
const INSTANCE_TYPE_PATTERN: &str = r"[a-zA-Z0-9\.\*\-]+";

/// The expression `ImageId` declares, as a clause prints it — with the anchors, because that is
/// the `Pattern` this API publishes for that shape
/// (`smithy_query(query="shape",shape="LaunchTemplateOverrides")`).
const IMAGE_ID_PATTERN: &str = r"^ami-[a-z0-9]{1,17}$";

/// The group every row names, the launch template the account holds, and the zone a created
/// group is placed in.
const GROUP: &str = "asg-nested-clause";
const TEMPLATE: &str = "lt-1";
const ZONE: &str = "us-west-2a";

/// The member path of the first override of a mixed instances policy, as the validating walk
/// spells it, and the request parameter prefix an awsQuery client writes it at.
const OVERRIDE_CLAUSE: &str = "mixedInstancesPolicy.launchTemplate.overrides.1.member";
const OVERRIDE_PARAM: &str = "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1";

/// The request parameters a row carries beside the member under test.
type Members = Vec<(String, String)>;

/// One row of the element-constraint table: the case, the parameters it carries, the list
/// member, its elements and the requirement a clause nests.
type ElementRow = (&'static str, Members, String, Vec<String>, String);

/// One row of the character-class table: the case, the action, the parameters it carries, the
/// member the value arrived on and the value.
type ClassRow = (&'static str, &'static str, Members, &'static str, String);

/// One row of the expression-rendering table: the case, the action, the parameters, the
/// override member, the value and the expression a clause prints.
type ExpressionRow = (
    &'static str,
    &'static str,
    Members,
    &'static str,
    &'static str,
    &'static str,
);

/// One row of the launch-source table: the case, the launch source that resolves to nothing and
/// the refusal it earns.
type SourceRow<'r> = (&'static str, Members, &'r String);

/// The request parameters every row carries beside the member under test: the sizes, the
/// placement and the launch source a group create needs.
fn standing() -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", GROUP),
        p("MinSize", "0"),
        p("MaxSize", "3"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", ZONE),
    ]
}

/// [`standing`] with the group's own launch template, for a row whose subject is not the policy.
fn standing_with_template() -> Vec<(String, String)> {
    let mut params = standing();
    params.push(p("LaunchTemplate.LaunchTemplateName", TEMPLATE));
    params
}

/// [`standing`] with a mixed instances policy whose launch template the account holds and whose
/// first override states the instance requirements every nested row hangs off.
fn standing_with_policy() -> Vec<(String, String)> {
    let mut params = standing();
    params.push(p(
        "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
        TEMPLATE,
    ));
    params.push(p(
        &format!("{OVERRIDE_PARAM}.InstanceRequirements.VCpuCount.Min"),
        "2",
    ));
    params.push(p(
        &format!("{OVERRIDE_PARAM}.InstanceRequirements.MemoryMiB.Min"),
        "512",
    ));
    params
}

/// The whole message one validation error states.
fn one_error(value: Option<&str>, member: &str, requirement: &str) -> String {
    let stated = match value {
        Some(value) => format!("Value '{value}' at"),
        None => "Value at".to_string(),
    };
    format!("1 validation error detected: {stated} '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement a clause states at a LIST member for a constraint its ELEMENTS broke: the
/// element shape's whole declared set, nested the way every grouped clause nests one.
fn element_set(requirements: &[String]) -> String {
    format!("Member must satisfy constraint: [{}]", requirements.join(", "))
}

/// The requirement a clause states for a value outside its member's `@pattern`.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement a clause states for a value longer than its member's `@length` maximum, and
/// for one shorter than its minimum.
fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}
fn min_length(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a clause states for a value outside an enumerated shape's value set, in the
/// order this service lists every set in — the order its recorded refusals show.
fn enum_set(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// `elements` as a clause quotes the list that holds them.
fn quoted_list(elements: &[&str]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The member path the validating walk names the request parameter `submitted` at: each
/// segment's first letter in lower case, and the collection step of a list element written the
/// way that walk writes one — the element's 1-based position, then the step
/// (`aws_smithy_schema_server::constraints::path`), where an awsQuery request writes the step
/// first.
fn clause_path(submitted: &str) -> String {
    let lower_camel: Vec<String> = submitted
        .split('.')
        .map(|segment| {
            let mut characters = segment.chars();
            match characters.next() {
                Some(first) => first.to_lowercase().chain(characters).collect(),
                None => String::new(),
            }
        })
        .collect();
    let mut spelled = String::new();
    let mut at = 0;
    while at < lower_camel.len() {
        if !spelled.is_empty() {
            spelled.push('.');
        }
        // `member.<position>` in a request is `<position>.member` in a clause.
        match (lower_camel.get(at).map(String::as_str), lower_camel.get(at + 1)) {
            (Some("member"), Some(position)) if position.parse::<usize>().is_ok() => {
                spelled.push_str(position);
                spelled.push_str(".member");
                at += 2;
            }
            _ => {
                spelled.push_str(&lower_camel[at]);
                at += 1;
            }
        }
    }
    spelled
}

/// Post `action` with `params` on a fresh emulator and answer the status, the wire error code
/// and the message a client reads.
async fn answered(action: &str, params: &[(String, String)]) -> (u16, String, String) {
    let router = router_with(new_engine());
    let (status, body) = query(&router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// Assert that `action` carrying `params` is refused 400 `ValidationError` with exactly
/// `expected`.
async fn assert_refused(case: &str, action: &str, params: &[(String, String)], expected: &str) {
    let (status, code, message) = answered(action, params).await;
    assert_eq!(
        (status, code.as_str()),
        (400, VALIDATION_ERROR),
        "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {code:?} with {message:?}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
}

/// RULE: a constraint broken by one of a list's ELEMENTS is stated once at the LIST member,
/// quoting the whole list and nesting the element shape's whole declared set — at whatever depth
/// that list sits, and whatever constraint class the element broke.
///
/// The rows span the depth the list sits at (a member of the input itself, and a list inside the
/// instance requirements of an override of a mixed instances policy), the constraint class the
/// element broke (a `@length` maximum, a `@pattern`, an enumerated value set), how many elements
/// broke it and where in the list they sat.
#[tokio::test]
async fn an_element_constraint_is_stated_at_the_list_member_at_any_depth() {
    let requirements = format!("{OVERRIDE_PARAM}.InstanceRequirements");
    let over_long = format!("t3.{}", "x".repeat(28));
    // One character past the 255 `XmlStringMaxLen255` admits, the element shape of the lists a
    // group's associations and its zone ids are named on.
    let long_element = "b".repeat(256);
    let instance_type_set = element_set(&[
        max_length(30),
        min_length(1),
        pattern_requirement(INSTANCE_TYPE_PATTERN),
    ]);
    // (case, the request parameters, the list member, its elements, the requirement)
    let rows: Vec<ElementRow> = vec![
        (
            "an allowed instance type one character past its element bound",
            standing_with_policy(),
            format!("{requirements}.AllowedInstanceTypes"),
            vec![over_long.clone(), "t3.micro".to_string()],
            instance_type_set.clone(),
        ),
        (
            "an excluded instance type outside its element pattern",
            standing_with_policy(),
            format!("{requirements}.ExcludedInstanceTypes"),
            vec!["t3.micro".to_string(), "t3_micro".to_string()],
            instance_type_set.clone(),
        ),
        (
            "two excluded instance types outside that pattern, in one list",
            standing_with_policy(),
            format!("{requirements}.ExcludedInstanceTypes"),
            vec![
                "t3_micro".to_string(),
                "t3.micro".to_string(),
                "m5_large".to_string(),
            ],
            instance_type_set,
        ),
        (
            "a CPU manufacturer outside the enumerated element's value set",
            standing_with_policy(),
            format!("{requirements}.CpuManufacturers"),
            vec!["intel".to_string(), "arm".to_string()],
            element_set(&[enum_set(&["amazon-web-services", "intel", "amd", "apple"])]),
        ),
        (
            "an accelerator type outside its own value set",
            standing_with_policy(),
            format!("{requirements}.AcceleratorTypes"),
            vec!["tpu".to_string()],
            element_set(&[enum_set(&["fpga", "gpu", "inference"])]),
        ),
        (
            "a load balancer name one character past its element bound, on the input's own member",
            standing_with_template(),
            "LoadBalancerNames".to_string(),
            vec!["web-alb".to_string(), long_element.clone()],
            element_set(&[
                max_length(255),
                min_length(1),
                pattern_requirement(XML_STRING_PATTERN),
            ]),
        ),
    ];

    for (case, members, list, elements, requirement) in rows {
        let mut params = members;
        for (index, element) in elements.iter().enumerate() {
            params.push(p(&format!("{list}.member.{}", index + 1), element.clone()));
        }
        // The member path a clause names is the request member in the walk's own spelling.
        let quoted: Vec<&str> = elements.iter().map(String::as_str).collect();
        let expected = one_error(Some(&quoted_list(&quoted)), &clause_path(&list), &requirement);
        assert_refused(case, "CreateAutoScalingGroup", &params, &expected).await;
        // One clause however many elements broke the constraint, and no element position in it.
        let (_, _, message) = answered("CreateAutoScalingGroup", &params).await;
        assert!(
            !message.contains(".member'") && message.starts_with("1 validation error detected:"),
            "case {case:?}: the clause must name the list member once, got {message:?}"
        );
    }
}

/// RULE: a member's modelled character class is a rule about the REQUEST wherever the member
/// sits, so a value outside it is refused naming that member and printing the class — never
/// answered from a lookup of the resource the value names.
///
/// The rows span the structures this model nests such a member in — the group's own launch
/// template, the launch template of a mixed instances policy, the instances distribution of that
/// policy, an element of the tag list — and the operation the request reaches (the create and
/// the update), because the rule is about the member rather than about one call.
#[tokio::test]
async fn a_nested_character_class_is_enforced_before_anything_is_resolved() {
    // (case, action, the request parameters, the member the value arrived on, the value)
    let rows: Vec<ClassRow> = vec![
        (
            "a control character in the launch template id a create names",
            "CreateAutoScalingGroup",
            standing(),
            "LaunchTemplate.LaunchTemplateId",
            format!("lt-0123456789abcdef0{}", '\u{7}'),
        ),
        (
            "a control character in the version a policy's template names",
            "CreateAutoScalingGroup",
            standing_with_policy(),
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.Version",
            format!("1{}", '\u{7}'),
        ),
        (
            "a control character in the policy's on-demand allocation strategy",
            "CreateAutoScalingGroup",
            standing_with_policy(),
            "MixedInstancesPolicy.InstancesDistribution.OnDemandAllocationStrategy",
            format!("prioritized{}", '\u{7}'),
        ),
        (
            "a control character in the resource type of a tag",
            "CreateAutoScalingGroup",
            standing_with_template(),
            "Tags.member.1.ResourceType",
            format!("auto-scaling-group{}", '\u{7}'),
        ),
        (
            "the same strategy member on the update",
            "UpdateAutoScalingGroup",
            vec![p("AutoScalingGroupName", GROUP)],
            "MixedInstancesPolicy.InstancesDistribution.OnDemandAllocationStrategy",
            format!("lowest-price{}", '\u{7}'),
        ),
        (
            "the spot allocation strategy of the same structure",
            "UpdateAutoScalingGroup",
            vec![p("AutoScalingGroupName", GROUP)],
            "MixedInstancesPolicy.InstancesDistribution.SpotAllocationStrategy",
            format!("capacity-optimized{}", '\u{7}'),
        ),
    ];

    for (case, action, members, member, value) in rows {
        let mut params = members;
        // A tag states the key the model requires beside the member under test.
        if member.starts_with("Tags.") {
            params.push(p("Tags.member.1.Key", "env"));
        }
        params.push(p(member, value.clone()));
        // The clause names the member in the walk's own spelling, with the collection step of a
        // list element where the member sits in one.
        let clause_member = clause_path(member);
        // The value half is withheld: no character outside the class can be carried by the XML
        // document the answer is written in.
        let expected = one_error(
            None,
            &clause_member,
            &pattern_requirement(XML_STRING_PATTERN),
        );
        assert_refused(case, action, &params, &expected).await;
    }
}

/// RULE: a `@pattern` requirement prints the expression this service PUBLISHES for the member's
/// shape — the model's own text, anchors included, for the machine-image identifier, and the
/// class alone for the string shapes whose anchor pair is the model's own wrapping.
///
/// The rows span the two members an image id arrives on (the override's own `ImageId` on the
/// create and on the update) and, beside them, a member of the other dialect, so the rendering
/// is shown to be a fact of the SHAPE rather than of the operation.
#[tokio::test]
async fn an_expression_is_printed_as_this_service_publishes_it() {
    // (case, action, the parameters, the member, the value, the expression a clause prints)
    let rows: Vec<ExpressionRow> = vec![
        (
            "an override image id outside its own pattern, on the create",
            "CreateAutoScalingGroup",
            standing_with_policy(),
            "ImageId",
            "ami-0A1b2c3d",
            IMAGE_ID_PATTERN,
        ),
        (
            "the same member on the update",
            "UpdateAutoScalingGroup",
            vec![p("AutoScalingGroupName", GROUP)],
            "ImageId",
            "ami-0A1b2c3d",
            IMAGE_ID_PATTERN,
        ),
        (
            "an override instance type outside the printable class",
            "CreateAutoScalingGroup",
            standing_with_policy(),
            "WeightedCapacity",
            "1\u{7}",
            XML_STRING_PATTERN,
        ),
    ];

    for (case, action, members, member, value, expression) in rows {
        let mut params = members;
        params.push(p(&format!("{OVERRIDE_PARAM}.{member}"), value));
        let clause_member = clause_path(member);
        // A value outside the printable class cannot be quoted back in the answer's own
        // document; one inside it is quoted in full.
        let quoted = (expression == IMAGE_ID_PATTERN).then_some(value);
        let expected = one_error(
            quoted,
            &format!("{OVERRIDE_CLAUSE}.{clause_member}"),
            &pattern_requirement(expression),
        );
        assert_refused(case, action, &params, &expected).await;
    }
}

/// RULE: the Amazon EC2 health check is the one every group runs, so it is not one of the
/// ADDITIONAL checks the member configures: a `HealthCheckType` naming it beside another type
/// is refused, and the same list without it is stored and read back verbatim.
///
/// The rows span the operation the member arrives on (the create and the update), where in the
/// list the default sits, and how many other types it is named beside; the accepted rows show
/// the default alone and the additional checks without it, so the refusal keys on the
/// COMBINATION rather than on the member being set at all.
#[tokio::test]
async fn the_default_health_check_may_not_be_named_beside_another() {
    let refused = "Specifying EC2 in addition to other health check types is not supported. \
                   Remove EC2 from HealthCheckType and try again.";
    // (case, the value the member carries, whether the service accepts it)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the default alone", "EC2", true),
        ("one additional check", "ELB", true),
        ("the additional checks without the default", "EBS,ELB,VPC_LATTICE", true),
        ("the default first, beside three others", "EC2,EBS,ELB,VPC_LATTICE", false),
        ("the default last", "ELB,EC2", false),
        ("the default in the middle", "EBS,EC2,ELB", false),
        ("the default beside one other", "EC2,ELB", false),
    ];

    for (case, value, accepted) in rows {
        let router = router_with(new_engine());
        let mut params = standing_with_template();
        params.push(p("HealthCheckType", value));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {message:?}"
            );
            // The value the group keeps is the one the request sent, with nothing added.
            let (_, described) = query(
                &router,
                "DescribeAutoScalingGroups",
                &[("AutoScalingGroupNames.member.1", GROUP)],
            )
            .await;
            assert_eq!(
                tag_value(&described, "HealthCheckType"),
                value,
                "case {case:?}: the group must keep the health check types it was created with"
            );
        } else {
            assert_eq!(
                (status, tag_value(&body, "Code").as_str(), message.as_str()),
                (400, VALIDATION_ERROR, refused),
                "case {case:?}: expected the combination to be refused with {refused:?}"
            );
        }

        // The same value on the UPDATE of a group the account holds is taken the same way.
        let router = router_with(new_engine());
        let (status, body) = query(
            &router,
            "CreateAutoScalingGroup",
            &borrowed(&standing_with_template()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group the update changes must be created, got {status}: {body}"
        );
        let (status, body) = query(
            &router,
            "UpdateAutoScalingGroup",
            &[("AutoScalingGroupName", GROUP), ("HealthCheckType", value)],
        )
        .await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        let expected = if accepted { 200 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected the update to answer {expected}, got {status} with \
             {message:?}"
        );
        if !accepted {
            assert_eq!(
                (tag_value(&body, "Code").as_str(), message.as_str()),
                (VALIDATION_ERROR, refused),
                "case {case:?}: expected the update to state {refused:?}"
            );
        }
    }
}

/// RULE: a tag the group is created with names the kind of resource it sits on, and the only
/// kind this service tags is the Auto Scaling group — so a tag naming another kind is refused,
/// naming the value the request sent, and nothing is stored.
///
/// The rows span the kinds a client reaches for (another AWS resource kind, the group's own
/// kind misspelled, the kind in another case) beside the one the service accepts, so the
/// refusal keys on the value rather than on the member being set.
#[tokio::test]
async fn a_tag_names_the_only_resource_kind_this_service_tags() {
    // (case, the resource type the tag names, whether the service accepts it)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the kind this service tags", "auto-scaling-group", true),
        ("another resource kind", "launch-template", false),
        ("an Amazon EC2 instance", "instance", false),
        ("the kind misspelled", "autoscaling-group", false),
        ("the kind in another case", "Auto-Scaling-Group", false),
    ];

    for (case, resource_type, accepted) in rows {
        let router = router_with(new_engine());
        let mut params = standing_with_template();
        params.push(p("Tags.member.1.Key", "env"));
        params.push(p("Tags.member.1.Value", "prod"));
        params.push(p("Tags.member.1.ResourceType", resource_type));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {message:?}"
            );
            continue;
        }
        let refused = format!("Invalid resourceType: {resource_type}");
        assert_eq!(
            (status, tag_value(&body, "Code").as_str(), message.as_str()),
            (400, VALIDATION_ERROR, refused.as_str()),
            "case {case:?}: expected the tag to be refused with {refused:?}"
        );
        let (_, described) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", GROUP)],
        )
        .await;
        assert!(
            !described.contains("<AutoScalingGroupName>"),
            "case {case:?}: the refused create must leave no group, got {described}"
        );
    }
}

/// RULE: a create resolves the LAUNCH SOURCE the request names before it weighs anything else
/// the request states — its associations, its placement and the group's own name — so a request
/// wrong in two ways is told about the launch source.
///
/// The rows span what ELSE the request gets wrong (no placement at all, a zone the Region does
/// not have, a Classic Load Balancer the account does not hold, a target group ARN that resolves
/// to nothing) and which half of the launch source does not resolve (a launch template name, a
/// launch configuration name), so no row depends on one pairing.
#[tokio::test]
async fn the_launch_source_is_resolved_before_the_rest_of_the_request() {
    let absent_template = "asg-nested-clause-template-never-created";
    let absent_configuration = "asg-nested-clause-lc-never-created";
    let template_refusal =
        format!("The specified launch template, with template name {absent_template}, does not exist.");
    let configuration_refusal = format!(
        "Launch configuration name not found - A launch configuration with the name: \
         {absent_configuration} does not exist"
    );
    // (case, what else the request gets wrong)
    let also_wrong: Vec<(&str, Members)> = vec![
        ("no placement at all", Vec::new()),
        (
            "a zone the Region does not have",
            vec![p("AvailabilityZones.member.1", "us-west-2z")],
        ),
        (
            "a zone id the Region does not have",
            vec![p("AvailabilityZoneIds.member.1", "euc1-az1")],
        ),
        (
            "a Classic Load Balancer the account does not hold",
            vec![
                p("AvailabilityZones.member.1", ZONE),
                p("LoadBalancerNames.member.1", "web-alb-never-created"),
            ],
        ),
        (
            "a target group ARN that resolves to nothing",
            vec![
                p("AvailabilityZones.member.1", ZONE),
                p(
                    "TargetGroupARNs.member.1",
                    "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/tg/0123456789abcdef",
                ),
            ],
        ),
    ];
    // (case, the launch source that resolves to nothing, the refusal it earns)
    let sources: Vec<SourceRow<'_>> = vec![
        (
            "a launch template name the account holds no template under",
            vec![p("LaunchTemplate.LaunchTemplateName", absent_template)],
            &template_refusal,
        ),
        (
            "a launch configuration the account does not hold",
            vec![p("LaunchConfigurationName", absent_configuration)],
            &configuration_refusal,
        ),
    ];

    for (source_case, source, expected) in &sources {
        for (wrong_case, wrong) in &also_wrong {
            let case = format!("{source_case} with {wrong_case}");
            let mut params = vec![
                p("AutoScalingGroupName", GROUP),
                p("MinSize", "0"),
                p("MaxSize", "3"),
                p("DesiredCapacity", "0"),
            ];
            params.extend(wrong.iter().cloned());
            params.extend(source.iter().cloned());
            assert_refused(&case, "CreateAutoScalingGroup", &params, expected).await;
        }
    }
}
