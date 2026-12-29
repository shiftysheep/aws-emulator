// SPDX-License-Identifier: CC0-1.0

use super::*;

/// The attributes [`return_values`] computes for a resource of `resource_type`.
///
/// `return_values` reads the whole declaration, because a few published return values
/// are functions of the resource's own properties: a DB type's `Endpoint.Port` needs a
/// declared engine, and the two NESTED Elastic Load Balancing types (a listener and a
/// rule, whose ARNs are built from their parent's) the parent ARN. So the declaration
/// here carries what a template declaring one of those types would, which is what
/// makes the attribute set it yields the type's WHOLE published set.
fn computed_attributes(resource_type: &str) -> BTreeMap<String, String> {
    published(
        resource_type,
        ::serde_json::json!({
            "Engine": "aurora-mysql",
            // The two required properties of an `AWS::SSM::Parameter`, which are also the two
            // values that type publishes — the `Description` beside them is write-only
            // ([`crate::state::template::write_only_properties`]).
            "Type": "String",
            "Value": "a-value",
            // The stream an `AWS::DynamoDB::Table` enables, which is what makes that type
            // publish its `StreamArn`.
            "StreamSpecification": { "StreamViewType": "NEW_AND_OLD_IMAGES" },
            "LoadBalancerArn": format!(
                "arn:{PARTITION}:elasticloadbalancing:us-east-1:000000000000:\
                     loadbalancer/app/a-name/0123456789abcdef"
            ),
            "ListenerArn": format!(
                "arn:{PARTITION}:elasticloadbalancing:us-east-1:000000000000:\
                     listener/app/a-name/0123456789abcdef/fedcba9876543210"
            ),
            // The vector bucket an `AWS::S3Vectors::Index` declares its index in,
            // whose ARN that index's own ARN nests inside.
            "VectorBucketName": "a-vector-bucket",
            // The table bucket an `AWS::S3Tables::Table` declares its table in, whose ARN
            // that table's own ARN nests inside.
            "TableBucketARN": format!(
                "arn:{PARTITION}:s3tables:us-east-1:000000000000:bucket/a-table-bucket"
            ),
            // The CodeArtifact domain an `AWS::CodeArtifact::Repository` declares its
            // repository in, whose ARN that repository's own ARN nests inside.
            "DomainName": "a-domain",
            // The function an `AWS::Lambda::Version` and an `AWS::Lambda::Alias` declare
            // against, whose ARN each of their own ARNs is a qualified form of.
            "FunctionName": "a-function",
            // The document an `AWS::Route53::TrafficPolicy` declares, whose own `RecordType`
            // is the `Type` that type publishes.
            "Document": { "RecordType": "A" },
            // The app environment an `AWS::AmplifyUIBuilder::{Component,Form,Theme}` declares
            // its entity in, which are two of the three values each of those types publishes.
            "AppId": "d1234abcdefghi",
            "EnvironmentName": "staging",
            // The resource group an `AWS::ApplicationInsights::Application` monitors, which is
            // what that type's one published ARN is built from.
            "ResourceGroupName": "a-resource-group",
            // The data stream an `AWS::Kinesis::StreamConsumer` registers its consumer with,
            // whose ARN the consumer's own ARN nests inside.
            "StreamARN": format!(
                "arn:{PARTITION}:kinesis:us-east-1:000000000000:stream/a-stream"
            ),
            // The address family an `AWS::GlobalAccelerator::Accelerator` asks for, which is
            // what makes that type publish the second DNS name a dual-stack accelerator has.
            "IpAddressType": "DUAL_STACK",
        }),
    )
    .1
}

/// What a resource of `resource_type` declaring `properties` publishes: the value `Ref`
/// returns for it and the attributes `Fn::GetAtt` reads off it.
///
/// The one reading [`computed_attributes`] is the attribute half of, so a test that needs a
/// declaration of its own states only the properties it is about.
fn published(resource_type: &str, properties: Value) -> (String, BTreeMap<String, String>) {
    let stack = StackScope {
        region: "us-east-1",
        stack_name: "a-stack",
        stack_id: "a-stack-id",
        notification_arns: &[],
    };
    let parameters = BTreeMap::new();
    let parameter_types = BTreeMap::new();
    let resources = BTreeMap::new();
    let mappings = Value::Null;
    let conditions = Value::Null;
    let imports = BTreeMap::new();
    let stack_outputs = crate::state::stack_outputs::Values::new();
    let scope = Scope {
        stack,
        parameters: &parameters,
        parameter_types: &parameter_types,
        resources: &resources,
        mappings: &mappings,
        conditions: &conditions,
        imports: &imports,
        stack_outputs: &stack_outputs,
        availability_zones: None,
    };
    let mut budget = Budget::new();
    let declared = DeclaredResource {
        logical_id: "ARes".to_string(),
        resource_type: resource_type.to_string(),
        properties,
        condition: None,
        declaration: Value::Null,
    };
    return_values(&declared, "a-name", &scope, &mut budget)
}

/// [`IMPLEMENTED_RESOURCE_TYPES`] is the catalogue of the arms of [`return_values`],
/// and the registry reports a published extension for exactly its entries — so an
/// entry that `return_values` does not actually know would make the registry report an
/// extension for a type this emulator provisions no better than any other. Every
/// catalogued type must therefore yield the attributes its "Return values" section
/// publishes, which a type outside the `match` has none of.
#[test]
fn every_implemented_resource_type_has_known_return_values() {
    for resource_type in IMPLEMENTED_RESOURCE_TYPES {
        let attributes = computed_attributes(resource_type);
        assert!(
            !attributes.is_empty(),
            "case {resource_type:?}: expected the type's documented Fn::GetAtt \
                 attributes, got none — the catalogue and the return_values match have \
                 drifted apart"
        );
    }
    // And a type no arm carries is NOT in the catalogue: it has no attributes at all.
    let unknown = computed_attributes("AWS::NotAService::NotAType");
    assert!(
        unknown.is_empty(),
        "case \"a type no arm carries\": expected no attributes, got {unknown:?}"
    );
}

/// The physical name the naming rules give one declaration, for the table below.
fn named(resource_type: &str, properties: Value) -> String {
    let stack = StackScope {
        region: "us-east-1",
        stack_name: "a-stack",
        stack_id: "a-stack-id",
        notification_arns: &[],
    };
    let parameters = BTreeMap::new();
    let parameter_types = BTreeMap::new();
    let resources = BTreeMap::new();
    let mappings = Value::Null;
    let conditions = Value::Null;
    let imports = BTreeMap::new();
    let stack_outputs = crate::state::stack_outputs::Values::new();
    let scope = Scope {
        stack,
        parameters: &parameters,
        parameter_types: &parameter_types,
        resources: &resources,
        mappings: &mappings,
        conditions: &conditions,
        imports: &imports,
        stack_outputs: &stack_outputs,
        availability_zones: None,
    };
    let mut budget = Budget::new();
    let declared = DeclaredResource {
        logical_id: "ARes".to_string(),
        resource_type: resource_type.to_string(),
        properties,
        condition: None,
        declaration: Value::Null,
    };
    physical_name(&declared, &scope, &mut budget)
}

/// A resource carries the name its declaration states, wherever the type states it:
/// through one of the conventions ([`name_property_candidates`]), through the type's own
/// unconventional name property ([`declared_name_property`]), or inside the INPUT
/// STRUCTURE its owning API takes that name in ([`declared_name_path`]) — and only a
/// declaration that names the resource NOWHERE gets a generated
/// `<stack>-<logical id>-<unique id>`.
///
/// The rows span the forms a declaration can state it in: each of the three places, a
/// name written as an intrinsic rather than a literal, and a declaration that carries
/// the input structure but no name inside it.
#[test]
fn a_name_is_read_from_wherever_the_type_states_it() {
    // (case, the type, the declared properties, the name it must carry — `None` for a
    // declaration whose name CloudFormation generates).
    let rows: Vec<(&str, &str, Value, Option<&str>)> = vec![
        (
            "the convention: the type's last segment plus Name",
            SQS_QUEUE,
            ::serde_json::json!({ "QueueName": "a-queue" }),
            Some("a-queue"),
        ),
        (
            "the convention: a plain Name",
            GLUE_CRAWLER,
            ::serde_json::json!({ "Name": "a-crawler" }),
            Some("a-crawler"),
        ),
        (
            "the type's own unconventional name property",
            ECR_PUBLIC_REPOSITORY,
            ::serde_json::json!({ "RepositoryName": "a-repository" }),
            Some("a-repository"),
        ),
        (
            "a name inside the input structure the owning API takes it in",
            GLUE_DATABASE,
            ::serde_json::json!({
                "DatabaseInput": { "Name": "a_database", "Description": "a description" }
            }),
            Some("a_database"),
        ),
        (
            "the same for a table, beside the database property that is not its name",
            GLUE_TABLE,
            ::serde_json::json!({
                "DatabaseName": "a_database",
                "TableInput": { "Name": "a_table" }
            }),
            Some("a_table"),
        ),
        (
            "a nested name written as an intrinsic, which is evaluated like any other",
            GLUE_TABLE,
            ::serde_json::json!({
                "TableInput": { "Name": { "Fn::Sub": "a_${AWS::Region}_table" } }
            }),
            Some("a_us-east-1_table"),
        ),
        (
            "an input structure carrying no name, which names the resource nowhere",
            GLUE_DATABASE,
            ::serde_json::json!({ "DatabaseInput": { "Description": "a description" } }),
            None,
        ),
        (
            "a declaration with no properties at all",
            GLUE_CRAWLER,
            ::serde_json::json!({}),
            None,
        ),
    ];

    for (case, resource_type, properties, expected) in rows {
        let actual = named(resource_type, properties);
        match expected {
            Some(declared) => assert_eq!(
                actual, declared,
                "case {case:?}: expected the declared name {declared:?}, got {actual:?}"
            ),
            None => assert!(
                actual.starts_with("a-stack-ARes-") && actual.len() > "a-stack-ARes-".len(),
                "case {case:?}: expected a generated <stack>-<logical id>-<unique id>, got \
                     {actual:?}"
            ),
        }
    }
}

/// RULE: a resource whose declaration names it NOWHERE takes the generated name of whoever
/// names the type — CloudFormation's own `<stack name>-<logical id>-<unique id>`, or the
/// `CFN-<logical id>-<unique id>` a type whose own PROVIDER mints the name is created under
/// ([`naming_rules::generated_name`]) — and the unique segment is drawn over that form's own
/// alphabet.
///
/// The rows span the two forms, the types inside each, and the variant suffix an owning service
/// requires on one of them.
#[test]
fn an_unnamed_resource_takes_the_generated_name_of_whoever_names_the_type() {
    /// Which form a row's generated name is of.
    enum Form {
        /// CloudFormation's own: the stack name, the logical id and the unique segment.
        CloudFormations,
        /// The type's provider's: the `CFN-` prefix, the logical id and the unique segment.
        TheProviders,
    }
    // (case, the type, the declared properties, the form, the suffix the owning service
    // requires on the name of the declared variant).
    let rows: &[(&str, &str, Value, Form, &str)] = &[
        (
            "a parameter, whose provider mints the name",
            SSM_PARAMETER,
            ::serde_json::json!({ "Type": "String", "Value": "a value" }),
            Form::TheProviders,
            "",
        ),
        (
            "a queue, which takes CloudFormation's own form",
            SQS_QUEUE,
            ::serde_json::json!({ "VisibilityTimeout": 45 }),
            Form::CloudFormations,
            "",
        ),
        (
            "a FIFO queue, whose name carries the suffix Amazon SQS requires",
            SQS_QUEUE,
            ::serde_json::json!({ "FifoQueue": true }),
            Form::CloudFormations,
            ".fifo",
        ),
        (
            "a crawler, which takes CloudFormation's own form",
            GLUE_CRAWLER,
            ::serde_json::json!({}),
            Form::CloudFormations,
            "",
        ),
        (
            "a document of the same service as the parameter, which takes CloudFormation's own",
            crate::state::provisioner::ssm_documents::SSM_DOCUMENT,
            ::serde_json::json!({ "Content": { "schemaVersion": "2.2" } }),
            Form::CloudFormations,
            "",
        ),
    ];
    for (case, resource_type, properties, form, suffix) in rows {
        let actual = named(resource_type, properties.clone());
        let stem = match form {
            Form::CloudFormations => "a-stack-ARes-".to_string(),
            Form::TheProviders => "CFN-ARes-".to_string(),
        };
        let segment = actual
            .strip_prefix(&stem)
            .and_then(|rest| rest.strip_suffix(*suffix))
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            segment.chars().count(),
            naming_rules::GENERATED_NAME_DIGEST_CHARS,
            "case {case:?}: expected {stem}<unique segment>{suffix}, got {actual:?}"
        );
        // The segment is drawn over the form's own alphabet: hexadecimal for
        // CloudFormation's, the mixed-case alphanumerics for a provider's.
        let inside_the_alphabet = match form {
            Form::CloudFormations => segment.chars().all(|character| {
                character.is_ascii_digit() || character.is_ascii_uppercase()
            }),
            Form::TheProviders => segment.chars().all(char::is_alphanumeric),
        };
        assert!(
            inside_the_alphabet,
            "case {case:?}: expected the unique segment inside its form's alphabet, got \
             {segment:?} in {actual:?}"
        );
        // ...and the name carries nothing of the OTHER form: a provider-minted name carries
        // no stack name at all.
        if matches!(form, Form::TheProviders) {
            assert!(
                !actual.contains("a-stack"),
                "case {case:?}: expected no stack name in a provider-minted name, got \
                 {actual:?}"
            );
        }
    }
}

/// RULE: the name CloudFormation MINTS for a resource of a type whose minted name is fitted to
/// a budget ([`naming_rules::minted_name_budget`]) carries the stack name and the logical id
/// FITTED to that budget between them — both whole where the two are inside it, and each cut to
/// its share where they are not, with the logical id taking the smaller half — joined with the
/// unique segment, which the fitting never gives up. A type with no budget of its own carries
/// both in full.
///
/// The rows span the two budgeted types, the three ways the budget is split (a logical id longer
/// than its share, one shorter than it, a stack name shorter than its own), a pair that needs no
/// fitting at all, a cut landing just after a hyphen, and a type the catalogue does not name.
#[test]
fn a_minted_name_fits_the_stack_name_and_the_logical_id_into_the_types_budget() {
    let minted = |resource_type: &str, stack_name: &str, logical_id: &str| -> String {
        let stack = StackScope {
            region: "us-east-1",
            stack_name,
            stack_id: "a-stack-id",
            notification_arns: &[],
        };
        naming_rules::generated_name(resource_type, logical_id, stack, "")
    };
    let scheduled_action =
        crate::state::provisioner::auto_scaling_group_children::AUTOSCALING_SCHEDULED_ACTION;
    // (case, the type, the stack name, the logical id, the name before the unique segment)
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "a logical id longer than its share of the budget",
            scheduled_action,
            "sim2real-behav-stk-c833f7805c9a",
            "ScheduledAction",
            "sim2re-Sched-",
        ),
        (
            "a logical id shorter than its share, which leaves the rest to the stack name",
            APIGATEWAY_API_KEY,
            "sim2real-behav-stk-c833f7805c9a",
            "Key",
            "sim2real-Key-",
        ),
        (
            "a stack name shorter than its share, which leaves the rest to the logical id",
            APIGATEWAY_API_KEY,
            "ab",
            "LongLogicalId",
            "ab-LongLogic-",
        ),
        (
            "two segments already inside the budget, both kept whole",
            APIGATEWAY_API_KEY,
            "short",
            "Key",
            "short-Key-",
        ),
        (
            "a cut landing just after a hyphen, which the segment gives up too",
            APIGATEWAY_API_KEY,
            "sim2rea-llylongstackname",
            "Key",
            "sim2rea-Key-",
        ),
        (
            "a type the budget catalogue does not name, which carries both in full",
            SQS_QUEUE,
            "sim2real-behav-stk-c833f7805c9a",
            "Key",
            "sim2real-behav-stk-c833f7805c9a-Key-",
        ),
    ];
    for (case, resource_type, stack_name, logical_id, stem) in rows {
        let actual = minted(resource_type, stack_name, logical_id);
        let segment = actual.strip_prefix(*stem).unwrap_or_default().to_string();
        assert_eq!(
            segment.chars().count(),
            naming_rules::GENERATED_NAME_DIGEST_CHARS,
            "case {case:?}: expected {stem}<unique segment>, got {actual:?}"
        );
        assert!(
            segment
                .chars()
                .all(|character| character.is_ascii_digit() || character.is_ascii_uppercase()),
            "case {case:?}: expected the unique segment inside its alphabet, got {actual:?}"
        );
    }
    // ...and the unique segment is a function of the stack id and the logical id, so two
    // resources whose fitted segments coincide still carry different names.
    let stack = "sim2real-behav-stk-c833f7805c9a";
    let first = minted(APIGATEWAY_API_KEY, stack, "KeyOne");
    let second = minted(APIGATEWAY_API_KEY, stack, "KeyOnx");
    assert_ne!(
        first, second,
        "case \"two logical ids cut to the same segment\": expected different names, got \
         {first:?} and {second:?}"
    );
}

/// Every site [`substitute_identifier`] rewrites is one [`identifier_reads`] counts, and the
/// count is the same whichever characters the loop identifier carries.
///
/// The expansion budget is charged per item from that count — each read grows the instance
/// by the item's own length — so a count that misses a site lets one submitted template
/// materialise more bytes than the ceiling allows. The identifier is the template author's
/// string, and the serialized spelling of one carrying `"`, `\` or a control byte differs
/// from its spelling in the data the substitution walks, so the two halves of each pair
/// below must agree.
#[test]
fn a_loop_identifier_is_counted_wherever_substitution_rewrites_it() {
    // (case, the identifier, one output map value, the reads it holds)
    let rows: &[(&str, &str, Value, usize)] = &[
        (
            "a nested key reading the identifier",
            "N",
            ::serde_json::json!({ "Name${N}": { "Type": "A::B::C" } }),
            1,
        ),
        (
            "an Fn::Sub template string reading it twice",
            "N",
            ::serde_json::json!({ "Fn::Sub": "${N}-${N}" }),
            2,
        ),
        (
            "a two-argument Fn::Sub whose variables map reads it as a Ref",
            "N",
            ::serde_json::json!({ "Fn::Sub": ["${Zone}-${N}", { "Zone": { "Ref": "N" } }] }),
            2,
        ),
        (
            "a single-member Ref node, replaced by the item whole",
            "N",
            ::serde_json::json!({ "Properties": { "Value": { "Ref": "N" } } }),
            1,
        ),
        (
            "a plain string value, which substitution does not rewrite",
            "N",
            ::serde_json::json!({ "Properties": { "Value": "${N}" } }),
            0,
        ),
        (
            "a list of values, each reading it",
            "N",
            ::serde_json::json!({ "Items": [{ "Ref": "N" }, { "Fn::Sub": "${N}" }] }),
            2,
        ),
        // The same shapes under an identifier whose JSON spelling is escaped: the counts
        // are properties of the DATA, so they do not change.
        (
            "a nested key read by an identifier carrying a quote",
            "N\"q",
            ::serde_json::json!({ "Name${N\"q}": { "Type": "A::B::C" } }),
            1,
        ),
        (
            "an Fn::Sub string read twice by an identifier carrying a backslash",
            "N\\b",
            ::serde_json::json!({ "Fn::Sub": "${N\\b}-${N\\b}" }),
            2,
        ),
        (
            "a Ref node naming an identifier carrying a quote",
            "N\"q",
            ::serde_json::json!({ "Properties": { "Value": { "Ref": "N\"q" } } }),
            1,
        ),
    ];

    for (case, identifier, value, expected) in rows {
        let needle = format!("${{{identifier}}}");
        let actual = identifier_reads(value, &needle, Some(identifier), 0);
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected {expected} read(s) of {needle:?}, got {actual}"
        );
        // The alternate `&{…}` form this service does not apply is counted the same way —
        // it is what the expander refuses a template on — and a `Ref` node is not one of
        // its sites, which is why that half is counted without the identifier.
        let alternate = format!("&{{{identifier}}}");
        let alternate_reads = identifier_reads(value, &alternate, None, 0);
        assert_eq!(
            alternate_reads, 0,
            "case {case:?}: expected no read of {alternate:?} in a value that spells only \
             {needle:?}, got {alternate_reads}"
        );
    }

    // And the alternate form IS found where a key spells it, whatever the identifier
    // carries: the refusal that reports it reads the same count.
    for (case, identifier) in [
        ("a plain identifier", "N"),
        ("an identifier carrying a quote", "N\"q"),
    ] {
        let value = ::serde_json::json!({ format!("Name&{{{identifier}}}"): { "Type": "A::B::C" } });
        let alternate = format!("&{{{identifier}}}");
        let actual = identifier_reads(&value, &alternate, None, 0);
        assert_eq!(
            actual, 1,
            "case {case:?}: expected one read of {alternate:?}, got {actual}"
        );
    }
}

/// [`published_attribute_names`] names exactly the attributes [`return_values`]
/// computes, for every type either half carries: the registry's resource schema is
/// built from the names, so a name missing from one half or invented in the other
/// would make the schema a published type's registry record carries disagree with the
/// attributes a resource of that type actually answers.
#[test]
fn published_attribute_names_are_the_catalogued_return_values() {
    // Every type the schema side is asked about, plus one no arm carries at all.
    let types = IMPLEMENTED_RESOURCE_TYPES
        .iter()
        .copied()
        .chain(["AWS::NotAService::NotAType"]);
    for resource_type in types {
        let computed: Vec<String> = computed_attributes(resource_type).into_keys().collect();
        let named: Vec<String> = published_attribute_names(resource_type)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            named, computed,
            "case {resource_type:?}: expected the names of the attributes \
                 return_values computes ({computed:?}), got {named:?}"
        );
    }
}

/// RULE: the identity a stack publishes for a resource — its physical id, which is what `Ref`
/// resolves to — is the identifier the service that OWNS the type addresses the resource by,
/// so a template consumer handing that value to the owning API reaches the resource.
///
/// The two CodeBuild types are the contrast: that service addresses a REPORT GROUP by its ARN
/// (`BatchGetReportGroups(reportGroupArns)`, `smithy_query(query="operation",
/// operation="BatchGetReportGroups")`, and `PutResourcePolicy(resourceArn)`) and a PROJECT by
/// its NAME (`BatchGetProjects(names)`, `StartBuild(projectName)`), so the two publish
/// different identities over the same declared name — while both publish the `Arn` attribute.
#[test]
fn a_codebuild_resource_is_published_under_the_identifier_that_service_addresses_it_by() {
    // (the type, the identity it publishes for a resource named `a-name`)
    let rows = [
        (
            CODEBUILD_REPORT_GROUP,
            format!("arn:{PARTITION}:codebuild:us-east-1:000000000000:report-group/a-name"),
        ),
        (CODEBUILD_PROJECT, "a-name".to_string()),
    ];
    for (resource_type, identity) in rows {
        let (physical_id, attributes) = published(resource_type, Value::Null);
        assert_eq!(
            physical_id, identity,
            "case {resource_type:?}: expected the identity that service addresses the resource \
             by, got {physical_id:?}"
        );
        let arn = format!(
            "arn:{PARTITION}:codebuild:us-east-1:000000000000:{}/a-name",
            match resource_type {
                CODEBUILD_REPORT_GROUP => "report-group",
                _ => "project",
            }
        );
        assert_eq!(
            attributes.get("Arn"),
            Some(&arn),
            "case {resource_type:?}: expected the published Arn {arn}, got {:?}",
            attributes.get("Arn")
        );
    }
}

/// An `AWS::Lex::ResourcePolicy` is a document ON another resource, so the identity its schema
/// declares is built around that resource: `Ref` returns the `Id`, which is the ARN the
/// declaration states with the type's own segment after it, and `Fn::GetAtt` reads the revision
/// beside it. Nothing about the policy itself names it, so the identity is a function of the
/// `ResourceArn` alone.
///
/// The rows span the resources of that plane a policy can be attached to — a bot, addressed as
/// `bot/<botId>`, and an alias of one, addressed as `bot-alias/<botId>/<botAliasId>`, in either
/// Region — and the declaration that states no resource at all, which identifies no policy and
/// so keeps the identifier the naming rules computed.
#[test]
fn a_lex_resource_policy_is_identified_by_the_resource_it_is_attached_to() {
    const POLICY: &str = crate::state::provisioner::lex_bots::LEX_RESOURCE_POLICY;
    let rows = [
        (
            "a policy on a bot",
            format!("arn:{PARTITION}:lex:us-east-1:000000000000:bot/ABCDEFGHIJ"),
            format!("arn:{PARTITION}:lex:us-east-1:000000000000:bot/ABCDEFGHIJ/ResourcePolicy"),
        ),
        (
            "a policy on an alias of a bot, in another Region",
            format!("arn:{PARTITION}:lex:eu-west-1:000000000000:bot-alias/ABCDEFGHIJ/KLMNOPQRST"),
            format!(
                "arn:{PARTITION}:lex:eu-west-1:000000000000:bot-alias/ABCDEFGHIJ/KLMNOPQRST\
                 /ResourcePolicy"
            ),
        ),
        (
            "a declaration naming no resource",
            String::new(),
            "a-name".to_string(),
        ),
    ];
    for (case, resource_arn, expected) in rows {
        let (identity, attributes) =
            published(POLICY, ::serde_json::json!({ "ResourceArn": resource_arn }));
        assert_eq!(
            identity, expected,
            "case {case:?}: expected Ref to publish {expected:?}, got {identity:?}"
        );
        assert_eq!(
            attributes.get("Id").map(String::as_str),
            Some(identity.as_str()),
            "case {case:?}: expected the Id attribute to be the identity Ref returns, got \
             {attributes:?}"
        );
        // The REVISION is the other value the type publishes, and the one a newly attached
        // policy carries until the create answers with the revision that service minted: the
        // FIRST revision, which that service counts a created policy from.
        assert_eq!(
            attributes.get("RevisionId").map(String::as_str),
            Some("1"),
            "case {case:?}: expected the revision a created policy opens at, got {attributes:?}"
        );
    }
}

/// RULE: the property that DESIGNATES the variant a resource is created as — the FIFO
/// designator of a queue or a topic — is create-only, so a declaration that states it, stops
/// stating it or states it differently asks for a resource the one that exists cannot become,
/// which CloudFormation RECREATES.
///
/// The rows span what the rule generalises over: both types that publish such a designator
/// ([`fifo_variant_property`], the one reading of which property that is), both directions of
/// the toggle (stated and no longer stated) and the value either way, plus a type with no
/// variant to designate at all.
#[test]
fn the_designator_of_a_resources_variant_recreates_it() {
    // (case, the type, the declaration, whether the designator is among the properties whose
    // change recreates the resource)
    let rows: &[(&str, &str, Value, Option<&str>)] = &[
        (
            "a queue declared FIFO",
            SQS_QUEUE,
            ::serde_json::json!({ "FifoQueue": true, "VisibilityTimeout": 30 }),
            Some("FifoQueue"),
        ),
        (
            "a queue that declares the designator no longer",
            SQS_QUEUE,
            ::serde_json::json!({ "VisibilityTimeout": 30 }),
            Some("FifoQueue"),
        ),
        (
            "a queue declared standard by stating the designator false",
            SQS_QUEUE,
            ::serde_json::json!({ "FifoQueue": false }),
            Some("FifoQueue"),
        ),
        (
            "a topic declared FIFO",
            SNS_TOPIC,
            ::serde_json::json!({ "FifoTopic": true, "DisplayName": "a topic" }),
            Some("FifoTopic"),
        ),
        (
            "a topic that declares the designator no longer",
            SNS_TOPIC,
            ::serde_json::json!({ "DisplayName": "a topic" }),
            Some("FifoTopic"),
        ),
        (
            "a type with no variant to designate",
            SQS_QUEUE_POLICY,
            ::serde_json::json!({ "PolicyDocument": { "Statement": [] } }),
            None,
        ),
    ];
    for (case, resource_type, properties, designator) in rows {
        let variant = fifo_variant_property(resource_type);
        assert_eq!(
            variant, *designator,
            "case {case:?}: expected the designator {designator:?}, got {variant:?}"
        );
        let recreating = replacing_properties(resource_type, properties);
        match designator {
            Some(property) => assert!(
                recreating.iter().any(|named| named == property),
                "case {case:?}: expected {property} among the properties whose change \
                 recreates the resource, got {recreating:?}"
            ),
            None => assert!(
                !recreating.iter().any(|named| named.starts_with("Fifo")),
                "case {case:?}: expected no designator among {recreating:?}"
            ),
        }
    }
}

/// What `expression` resolves to in a scope whose `Conditions` section is `conditions`, for the
/// tests about an expression that reads another expression's value.
fn resolved(expression: &Value, conditions: &Value) -> Option<String> {
    let stack = StackScope {
        region: "us-east-1",
        stack_name: "a-stack",
        stack_id: "a-stack-id",
        notification_arns: &[],
    };
    let parameters = BTreeMap::new();
    let parameter_types = BTreeMap::new();
    let resources = BTreeMap::new();
    let mappings = Value::Null;
    let imports = BTreeMap::new();
    let stack_outputs = crate::state::stack_outputs::Values::new();
    let scope = Scope {
        stack,
        parameters: &parameters,
        parameter_types: &parameter_types,
        resources: &resources,
        mappings: &mappings,
        conditions,
        imports: &imports,
        stack_outputs: &stack_outputs,
        availability_zones: None,
    };
    let mut budget = Budget::new();
    text(expression, &scope, 0, &mut budget)
}

/// RULE: an element of a LIST that resolves to `AWS::NoValue` is REMOVED from the list, and the
/// functions that read a list read the remaining elements; an element that resolves to nothing
/// for any OTHER reason leaves the whole expression unresolved.
///
/// The rows span what the rule generalises over: WHERE the removal is spelled (the pseudo
/// parameter itself, an `Fn::If` that chooses it, an `Fn::If` nested in one), WHICH position it
/// is in (first, middle, last), how many elements are removed (one, several, all of them), the
/// function reading the list (`Fn::Join`, which joins what is left, and `Fn::Select`, whose
/// index counts what is left), and the element that resolves to nothing for another reason.
#[test]
fn an_element_resolving_to_no_value_is_removed_from_the_list() {
    // A condition section with one condition of each truth value, so a row can choose a branch.
    let conditions = ::serde_json::json!({
        "Always": { "Fn::Equals": ["same", "same"] },
        "Never": { "Fn::Equals": ["one", "another"] },
    });
    let no_value = ::serde_json::json!({ "Ref": NO_VALUE });
    // (case, the expression, what it resolves to)
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "a conditional head that resolves to no value",
            ::serde_json::json!({ "Fn::Join": ["-", [
                { "Fn::If": ["Never", "head", no_value] },
                "tail",
            ]]}),
            Some("tail"),
        ),
        (
            "the same conditional element with its condition holding",
            ::serde_json::json!({ "Fn::Join": ["-", [
                { "Fn::If": ["Always", "head", no_value] },
                "tail",
            ]]}),
            Some("head-tail"),
        ),
        (
            "the pseudo parameter written out in the middle of the list",
            ::serde_json::json!({ "Fn::Join": ["-", ["head", no_value, "tail"]]}),
            Some("head-tail"),
        ),
        (
            "a removal in the last position",
            ::serde_json::json!({ "Fn::Join": ["-", ["head", no_value]]}),
            Some("head"),
        ),
        (
            "two removals in one list",
            ::serde_json::json!({ "Fn::Join": ["-", [no_value, "only", no_value]]}),
            Some("only"),
        ),
        (
            "every element removed, which joins nothing",
            ::serde_json::json!({ "Fn::Join": ["-", [no_value, no_value]]}),
            Some(""),
        ),
        (
            "a removal chosen by an Fn::If nested in an Fn::If",
            ::serde_json::json!({ "Fn::Join": [".", [
                "head",
                { "Fn::If": ["Always", { "Fn::If": ["Never", "deep", no_value] }, "other"] },
            ]]}),
            Some("head"),
        ),
        (
            "Fn::Select, whose index counts the elements that are left",
            ::serde_json::json!({ "Fn::Select": ["0", [no_value, "second"]]}),
            Some("second"),
        ),
        (
            "an element that resolves to nothing for another reason",
            ::serde_json::json!({ "Fn::Join": ["-", [{ "Ref": "NoSuchResource" }, "tail"]]}),
            None,
        ),
    ];
    for (case, expression, expected) in rows {
        let actual = resolved(expression, &conditions);
        assert_eq!(
            actual.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
