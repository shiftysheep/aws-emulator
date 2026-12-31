// SPDX-License-Identifier: CC0-1.0

//! The other thing a resource type's registry SCHEMA makes decidable about a property's value:
//! how long it may be, stated as that property's `minLength` and `maxLength`.
//!
//! A schema states, beside the spelling a property admits ([`super::patterned_properties`]) and
//! the values it publishes ([`super::enum_properties`]), the LENGTH bounds a value of it has to
//! be inside — the bounds the member the property is passed to publishes, so a value outside
//! them is one no handler of that type could ever be given. The stage that runs before
//! provisioning reports it and the operation deploys nothing.
//!
//! The bounds are judged INDEPENDENTLY of the pattern, and that independence is observable: a
//! value that is both too short and outside a pattern ITS PROPERTY'S SCHEMA STATES is reported
//! as TWO errors — the length and the spelling are then two conditions of the schema, and a
//! schema validator reports each condition a value breaks. What is NOT a condition is a form
//! only the owning API publishes, which the type's schema does not state
//! ([`super::patterned_properties::PATTERNED_PROPERTIES`] carries a row only for a pattern that
//! schema states): a value under its bound that is outside such a form is the ONE error its
//! length is. A value that is not TEXT has no length to judge and is admitted, exactly as it is
//! for the spelling question.
//!
//! What the validator reports is the JSON POINTER of the judged value inside the property
//! document, the bound it was held to and the length it had ([`length_failure_reason`]) — and
//! nothing of the value itself, so a property whose value is a credential needs no redaction
//! here.
//!
//! A bound a schema states CONDITIONALLY — one the owning API publishes as depending on another
//! value of the same declaration — is the bound the declaration's own values select
//! ([`RELAXED_MINIMUMS`]), so a declaration that selects the relaxed one is admitted exactly as
//! one inside the default bound is.

use ::serde_json::Value;

use super::{PropertyFailure, StoredResource};

/// One property whose length bounds its type's schema states.
#[derive(Debug, Clone, Copy)]
pub struct BoundedProperty {
    /// The resource type the property belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the property
    /// the schema states the bounds on, each spelled as a template spells it — the same reading
    /// the spelling question takes ([`super::patterned_properties::PatternedProperty::property`]).
    pub property: &'static [&'static str],
    /// The `minLength` its type's schema states for the property, where it states one.
    pub min_length: Option<usize>,
    /// The `maxLength` it states, where it states one.
    pub max_length: Option<usize>,
}

/// The properties this stage knows the published length bounds of.
///
/// Source for each row: the `minLength`/`maxLength` the resource type's registry schema states
/// for that property, which are the `@length` bounds the OWNING API publishes for the member the
/// property is passed to — so a value outside them is one that service would refuse and the
/// validation refuses it first.
pub const BOUNDED_PROPERTIES: &[BoundedProperty] = &[
    // `AWS::AIOps::InvestigationGroup`'s `Name` is `CreateInvestigationGroup$name`, "a name for
    // the investigation group", whose published bounds are `@length 1..512`; its `RoleArn` is
    // that call's `roleArn`, "the ARN of the IAM role that CloudWatch investigations will use
    // when it gathers investigation data", whose published bounds are `@length 20..2048`
    // (`smithy_query(query="operation",operation="CreateInvestigationGroup")` of the
    // `com-amazonaws-aiops-aiops` model) — which this type's schema states as those two members'
    // `minLength`/`maxLength`, and a recorded refusal confirms: a declaration whose `RoleArn` is
    // a short value that is no ARN is refused with that bound as its ONE error, so the LENGTH is
    // what this type's schema states about those values and the spelling that API publishes is
    // not ([`super::patterned_properties::PATTERNED_PROPERTIES`] carries no row for the type).
    BoundedProperty {
        resource_type: crate::state::template::AIOPS_INVESTIGATION_GROUP,
        property: &["Name"],
        min_length: Some(1),
        max_length: Some(512),
    },
    BoundedProperty {
        resource_type: crate::state::template::AIOPS_INVESTIGATION_GROUP,
        property: &["RoleArn"],
        min_length: Some(20),
        max_length: Some(2048),
    },
    // Amazon Kinesis Data Streams publishes the length bounds of an `AWS::Kinesis::Stream`'s
    // `Name` on the member it is passed to — `CreateStream$StreamName`, "a name to identify the
    // stream", `@length 1..128` (`smithy_query(query="operation", operation="CreateStream")` of
    // the `com-amazonaws-kinesis-kinesis-20131202` model) — which this type's schema states as
    // that property's `minLength`/`maxLength`.
    BoundedProperty {
        resource_type: crate::state::template::KINESIS_STREAM,
        property: &["Name"],
        min_length: Some(1),
        max_length: Some(128),
    },
    // The Amazon Lex V2 model-building plane publishes the length bounds of an `AWS::Lex::Bot`'s
    // string properties on the members they are passed to — `CreateBot$botName` ("the name of
    // the bot", `@length 1..100`), `CreateBot$description` ("a description of the bot",
    // `@length 0..2000`) and `CreateBot$roleArn` ("the ARN of an IAM role that has permission to
    // access the bot", `@length 32..2048`)
    // (`smithy_query(query="operation", operation="CreateBot")` of the
    // `com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2` model) — which this type's schema
    // states as those properties' `minLength`/`maxLength`.
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT,
        property: &["Name"],
        min_length: Some(1),
        max_length: Some(100),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT,
        property: &["Description"],
        min_length: Some(0),
        max_length: Some(2000),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT,
        property: &["RoleArn"],
        min_length: Some(32),
        max_length: Some(2048),
    },
    // The same bounds for the two types declared AROUND a bot, read off the members each of
    // their declarations is carried onto: a VERSION's `Description` is
    // `CreateBotVersion$description` and an ALIAS's `BotAliasName` and `Description` are
    // `CreateBotAlias$botAliasName` and `CreateBotAlias$description`
    // (`smithy_query(query="operation", operation="CreateBotVersion,CreateBotAlias")` of that
    // same model), each publishing the bounds the bot's own members do.
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT_VERSION,
        property: &["Description"],
        min_length: Some(0),
        max_length: Some(2000),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT_ALIAS,
        property: &["BotAliasName"],
        min_length: Some(1),
        max_length: Some(100),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::lex_bots::LEX_BOT_ALIAS,
        property: &["Description"],
        min_length: Some(0),
        max_length: Some(2000),
    },
    // Amazon Redshift Serverless publishes the length bounds of the names its two named
    // resources are created under on the members they are passed to — `CreateNamespace`'s
    // `namespaceName` and `CreateWorkgroup`'s `workgroupName` and `namespaceName`, each
    // `@length 3..64`, and that call's `trackName`, `@length 1..256`
    // (`smithy_query(query="operation", operation="CreateNamespace,CreateWorkgroup")` of the
    // `com-amazonaws-redshiftserverless-redshiftserverless` model) — which each type's schema
    // states as those properties' `minLength`/`maxLength`.
    BoundedProperty {
        resource_type: crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE,
        property: &["NamespaceName"],
        min_length: Some(3),
        max_length: Some(64),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP,
        property: &["WorkgroupName"],
        min_length: Some(3),
        max_length: Some(64),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP,
        property: &["NamespaceName"],
        min_length: Some(3),
        max_length: Some(64),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP,
        property: &["TrackName"],
        min_length: Some(1),
        max_length: Some(256),
    },
    // API Gateway v2 publishes the length bounds of an `AWS::ApiGatewayV2::PortalProduct`'s
    // text properties on the members they are passed to — `CreatePortalProduct$DisplayName`
    // ("the name of the portal product as it appears in a published portal", `@length
    // 1..255`) and that call's `description` (`@length 0..1024`)
    // (`smithy_query(query="operation", operation="CreatePortalProduct")` of the
    // `com-amazonaws-apigatewayv2-apigatewayv2` model) — which this type's schema states as
    // those properties' `minLength`/`maxLength`, and a recorded refusal confirms: a
    // declaration whose `DisplayName` is one character over the bound is refused by this
    // stage with that bound as its one error, so nothing is deployed at all.
    BoundedProperty {
        resource_type: crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT,
        property: &["DisplayName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT,
        property: &["Description"],
        min_length: Some(0),
        max_length: Some(1024),
    },
    // Amazon DynamoDB publishes the length bounds of every NAME an `AWS::DynamoDB::Table`
    // declaration states on the member each of them is passed to — `CreateTable$TableName`
    // ("the name of the table to create", `TableName`'s `@length 3..255`), the `AttributeName`
    // of each attribute definition and of each key schema element (`KeySchemaAttributeName`'s
    // `@length 1..255`, the one bound both members publish), the `IndexName` of each secondary
    // index (`IndexName`'s `@length 3..255`) and each name a `Projection` projects
    // (`NonKeyAttributeName`'s `@length 1..255`)
    // (`smithy_query(query="shape", shape="TableName,KeySchemaAttributeName,IndexName,\
    // NonKeyAttributeName")` of the `com-amazonaws-dynamodb-dynamodb-20120810` model) — which
    // this type's schema states as those members' `minLength`/`maxLength`. Each row names the
    // CHAIN down to the judged value, so a name is judged wherever the declaration states it:
    // inside the elements of either index list and of the two key lists as well as on the
    // document itself.
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["TableName"],
        min_length: Some(3),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["AttributeDefinitions", "AttributeName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["KeySchema", "AttributeName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "IndexName"],
        min_length: Some(3),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "KeySchema", "AttributeName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "Projection", "NonKeyAttributes"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["LocalSecondaryIndexes", "IndexName"],
        min_length: Some(3),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["LocalSecondaryIndexes", "KeySchema", "AttributeName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["LocalSecondaryIndexes", "Projection", "NonKeyAttributes"],
        min_length: Some(1),
        max_length: Some(255),
    },
    // ...and the attribute its `TimeToLiveSpecification` expires items by, whose bounds that
    // service publishes on `TimeToLiveSpecification$AttributeName`
    // (`TimeToLiveAttributeName`'s `@length 1..255`).
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["TimeToLiveSpecification", "AttributeName"],
        min_length: Some(1),
        max_length: Some(255),
    },
    // ...and the stream its Kinesis destination delivers into, whose bounds that service
    // publishes on the `StreamArn` the destination is enabled for (`StreamArn`'s
    // `@length 37..1024`): the shortest well-formed stream ARN there is, and the longest an ARN
    // can be.
    BoundedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["KinesisStreamSpecification", "StreamArn"],
        min_length: Some(37),
        max_length: Some(1024),
    },
    // AWS IoT Core Device Advisor publishes the length bounds of the root group an
    // `AWS::IoTCoreDeviceAdvisor::SuiteDefinition` declares on the member it is passed to —
    // `CreateSuiteDefinition`'s `suiteDefinitionConfiguration.rootGroup`, "gets the test suite
    // root group", whose own documentation states the bounds in force: "For a qualification
    // suite, the minimum length is 0, and the maximum is 2048. For a non-qualification suite,
    // the minimum length is 1, and the maximum is 2048."
    // (`smithy_query(query="shape", shape="SuiteDefinitionConfiguration")` of the
    // `com-amazonaws-iotdeviceadvisor-iotsenateservice` model) — which this type's schema states
    // as that member's `minLength`/`maxLength`. The row carries the minimum a suite is held to
    // by default, and the qualification flag beside it is what relaxes it
    // ([`RELAXED_MINIMUMS`]), so a suite that must name its tests cannot be declared without
    // them.
    BoundedProperty {
        resource_type: crate::state::template::IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION,
        property: &[
            IOT_CORE_DEVICE_ADVISOR_SUITE_CONFIGURATION,
            IOT_CORE_DEVICE_ADVISOR_ROOT_GROUP,
        ],
        min_length: Some(1),
        max_length: Some(2048),
    },
    // An `AWS::S3::Bucket`'s LIFECYCLE rules carry three members whose length bounds that type's
    // schema states. `Id` is `LifecycleRule$ID`, "unique identifier for the rule", whose
    // published bound is the `@length ..255` of Amazon S3's own `ID`
    // (`smithy_query(query="shape", shape="LifecycleRule")` of the `s3` model) — so a rule
    // identified by a longer value is one no handler of the type could be given. The two
    // OBJECT-SIZE bounds are declared as TEXT by this type's schema — a whole number of bytes
    // written out as digits — and it states the longest such value at 20 characters, the digits a
    // 64-bit byte count needs; the spelling those digits have to be in is the one condition
    // beside this ([`super::patterned_properties::PATTERNED_PROPERTIES`] carries it), and a value
    // breaking both is refused with both errors.
    BoundedProperty {
        resource_type: crate::state::template::S3_BUCKET,
        property: &[
            crate::state::provisioner::LIFECYCLE_CONFIGURATION,
            super::enum_properties::S3_LIFECYCLE_RULES,
            "Id",
        ],
        min_length: None,
        max_length: Some(S3_RULE_ID_CHARACTERS),
    },
    BoundedProperty {
        resource_type: crate::state::template::S3_BUCKET,
        property: &[
            crate::state::provisioner::LIFECYCLE_CONFIGURATION,
            super::enum_properties::S3_LIFECYCLE_RULES,
            S3_OBJECT_SIZE_GREATER_THAN,
        ],
        min_length: None,
        max_length: Some(S3_OBJECT_SIZE_DIGITS),
    },
    BoundedProperty {
        resource_type: crate::state::template::S3_BUCKET,
        property: &[
            crate::state::provisioner::LIFECYCLE_CONFIGURATION,
            super::enum_properties::S3_LIFECYCLE_RULES,
            S3_OBJECT_SIZE_LESS_THAN,
        ],
        min_length: None,
        max_length: Some(S3_OBJECT_SIZE_DIGITS),
    },
    // ...and its CROSS-ORIGIN rules carry one such member of their own: `Id` is `CORSRule$ID`,
    // "unique identifier for the rule. The value cannot be longer than 255 characters", whose
    // published bound is the `@length ..255` of that same Amazon S3 `ID` shape
    // (`smithy_query(query="shape", shape="CORSRule")` of the `s3` model) — which this type's
    // schema states as that member's `maxLength`, so a rule identified by a longer value is one
    // no handler of the type could be given.
    BoundedProperty {
        resource_type: crate::state::template::S3_BUCKET,
        property: &[
            crate::state::provisioner::CORS_CONFIGURATION,
            crate::state::provisioner::CORS_RULES,
            crate::state::provisioner::CORS_RULE_ID,
        ],
        min_length: None,
        max_length: Some(S3_RULE_ID_CHARACTERS),
    },
];

/// The most characters a rule's own identifier may carry, which Amazon S3 publishes as the
/// `@length ..255` of the `ID` shape both an `AWS::S3::Bucket`'s lifecycle rules and its
/// cross-origin rules name themselves with.
const S3_RULE_ID_CHARACTERS: usize = 255;

/// The two members an `AWS::S3::Bucket`'s lifecycle rule narrows its objects by SIZE with, and
/// the most characters its schema states for either of them.
///
/// The members are the flat spelling of the API's `ObjectSizeGreaterThan` and
/// `ObjectSizeLessThan` ([`crate::state::provisioner::declared_lifecycle_configuration`]
/// reconciles the two), and the schema declares each as text of at most 20 characters — the
/// digits a 64-bit count of bytes is written in.
pub const S3_OBJECT_SIZE_GREATER_THAN: &str = "ObjectSizeGreaterThan";
/// See [`S3_OBJECT_SIZE_GREATER_THAN`].
pub const S3_OBJECT_SIZE_LESS_THAN: &str = "ObjectSizeLessThan";
/// See [`S3_OBJECT_SIZE_GREATER_THAN`].
pub const S3_OBJECT_SIZE_DIGITS: usize = 20;

/// The property an `AWS::IoTCoreDeviceAdvisor::SuiteDefinition` states its suite's whole
/// configuration in, and the two members of it the rows above are about: the document naming
/// the tests the suite runs, and the flag that says the suite is the qualification one.
const IOT_CORE_DEVICE_ADVISOR_SUITE_CONFIGURATION: &str = "SuiteDefinitionConfiguration";
const IOT_CORE_DEVICE_ADVISOR_ROOT_GROUP: &str = "RootGroup";
const IOT_CORE_DEVICE_ADVISOR_INTENDED_FOR_QUALIFICATION: &str = "IntendedForQualification";

/// One property whose published `minLength` another property of the same declaration RELAXES.
///
/// A schema states a property's bounds CONDITIONALLY where the owning API publishes them
/// conditionally: the bound a value is held to is then the one the declaration's own values
/// select, and a declaration that selects the relaxed bound is admitted by the stage exactly as
/// one inside the default bound is. The `maxLength` is not conditional on anything this stage
/// knows, so only the minimum has a second value here.
#[derive(Debug, Clone, Copy)]
pub struct RelaxedMinimum {
    /// The resource type the property belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The bounded property whose minimum is conditional, as its own row names it
    /// ([`BoundedProperty::property`]).
    pub property: &'static [&'static str],
    /// The chain down to the FLAG that relaxes it, read exactly as the judged value is — so a
    /// flag inside a structure is found where the declaration states it.
    pub relaxed_by: &'static [&'static str],
    /// The `minLength` in force while that flag is declared true, where the schema states one.
    pub min_length: Option<usize>,
}

/// The conditional minimums this stage knows.
///
/// Source for each row: the documentation of the member the property is passed to, which is
/// where the owning API publishes the condition.
pub const RELAXED_MINIMUMS: &[RelaxedMinimum] = &[
    // An `AWS::IoTCoreDeviceAdvisor::SuiteDefinition`'s `RootGroup` is the document naming the
    // tests the suite runs, and `rootGroup`'s own documentation states when it may name none:
    // "if `intendedForQualification` is set to true, `rootGroup` can be an empty string. If
    // `intendedForQualification` is false, `rootGroup` cannot be an empty string. If
    // `rootGroup` is empty, and `intendedForQualification` is set to true, all the
    // qualification tests are included, and the configuration is default." — so the
    // qualification suite is the one whose minimum is 0, the service supplying the tests it
    // runs.
    RelaxedMinimum {
        resource_type: crate::state::template::IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION,
        property: &[
            IOT_CORE_DEVICE_ADVISOR_SUITE_CONFIGURATION,
            IOT_CORE_DEVICE_ADVISOR_ROOT_GROUP,
        ],
        relaxed_by: &[
            IOT_CORE_DEVICE_ADVISOR_SUITE_CONFIGURATION,
            IOT_CORE_DEVICE_ADVISOR_INTENDED_FOR_QUALIFICATION,
        ],
        min_length: Some(0),
    },
];

/// The `minLength` `resource`'s declaration holds `row`'s property to: the row's own, or the
/// relaxed one where the declaration states the flag that relaxes it ([`RELAXED_MINIMUMS`]).
///
/// The flag is read through the crate's ONE reading of a template boolean
/// ([`crate::state::template::flag`]), so a declaration that spells it as the text a JSON
/// template writes one as selects the same bound the boolean does — and reading it either way
/// can only relax the bound, which is the direction this stage errs in for everything it cannot
/// decide.
fn minimum_in_force(row: &BoundedProperty, properties: &Value) -> Option<usize> {
    RELAXED_MINIMUMS
        .iter()
        .find(|relaxed| {
            relaxed.resource_type == row.resource_type
                && relaxed.property == row.property
                && super::judged_at(properties, relaxed.relaxed_by)
                    .into_iter()
                    .any(|(_, declared)| crate::state::template::flag(declared))
        })
        .map_or(row.min_length, |relaxed| relaxed.min_length)
}

/// Every failure a resource's values earn against the length bounds its type's schema states
/// ([`BOUNDED_PROPERTIES`]): one per ROW the declaration breaks, in the order the catalogue
/// states them, and within a row the first element outside the bounds; empty for a type with no
/// row, for a property the declaration does not carry, for a value that is not text, and for
/// every value inside its bounds.
///
/// Each row is a condition of the schema in its own right, so a document breaking two of them is
/// refused with the two errors they are ([`super::resource_failures`] says why).
pub(super) fn values_outside_their_lengths(resource: &StoredResource) -> Vec<PropertyFailure> {
    BOUNDED_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .filter_map(|row| {
            // The minimum in force for THIS declaration, which another of its properties may
            // relax ([`RELAXED_MINIMUMS`]); the maximum is the row's own.
            let minimum = minimum_in_force(row, &resource.properties);
            let (at, bound, length) =
                super::patterned_properties::judged_values(&resource.properties, row.property)
                    .into_iter()
                    .find_map(|(at, declared)| {
                        exceeded_bound(minimum, row.max_length, declared)
                            .map(|(bound, length)| (at, bound, length))
                    })?;
            let at: Vec<&str> = at.iter().map(String::as_str).collect();
            Some(PropertyFailure {
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                reason: length_failure_reason(&at, bound, length),
                path: super::member_path(&resource.logical_id, &at),
            })
        })
        .collect()
}

/// Which bound `declared` is outside, and how long it is — `None` for a value inside both.
///
/// The length is counted in CHARACTERS, which is the unit a schema's `minLength`/`maxLength`
/// bounds a string in. The MINIMUM is judged first: a value can only be outside one of the two,
/// and reporting the lower bound first is what makes a value stated as nothing report the bound
/// it has to reach rather than the one it is nowhere near.
fn exceeded_bound(
    min_length: Option<usize>,
    max_length: Option<usize>,
    declared: &str,
) -> Option<(Bound, usize)> {
    let length = declared.chars().count();
    if let Some(minimum) = min_length {
        if length < minimum {
            return Some((Bound::Minimum(minimum), length));
        }
    }
    if let Some(maximum) = max_length {
        if length > maximum {
            return Some((Bound::Maximum(maximum), length));
        }
    }
    None
}

/// Which of a property's two length bounds a value is outside, with the bound's own value — the
/// one thing the two halves of a length failure differ in.
#[derive(Debug, Clone, Copy)]
pub enum Bound {
    /// The `minLength` the schema states, which the value is shorter than.
    Minimum(usize),
    /// The `maxLength` it states, which the value is longer than.
    Maximum(usize),
}

impl Bound {
    /// The keyword the schema states this bound under, which is the keyword its validator names
    /// in the sentence it reports.
    fn keyword(self) -> &'static str {
        match self {
            Self::Minimum(_) => "minLength",
            Self::Maximum(_) => "maxLength",
        }
    }

    /// The bound's own value, as the sentence states what was expected.
    fn value(self) -> usize {
        match self {
            Self::Minimum(bound) | Self::Maximum(bound) => bound,
        }
    }
}

/// How the schema validator reports a property value outside the length bounds its property's
/// schema states: the JSON POINTER of the judged value inside the property document, then the
/// bound it was held to and the length it had.
///
/// Every variable part is what was judged — the pointer is the member chain the value sits at
/// (the schema's own `#/`-rooted form, which is the document the validator ran on), the keyword
/// and its value the bound the property publishes, and the length the value's own. The VALUE
/// itself is not named, which is why a property carrying a credential needs no redaction here.
pub fn length_failure_reason(at: &[&str], bound: Bound, length: usize) -> String {
    format!(
        "#/{}: expected {}: {}, actual: {length}",
        at.join("/"),
        bound.keyword(),
        bound.value()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::{json, Value};
    use ::std::collections::BTreeMap;

    /// One declared resource of `resource_type` carrying `properties`.
    fn declared(logical_id: &str, resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: logical_id.to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: format!("{logical_id}-physical"),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The property document one row's judged value sits in: the chain of members the row
    /// names, nested one inside the next, with `value` at the end of it.
    ///
    /// A row names the CHAIN down to the judged value, so probing a row means building the
    /// document that carries a value THERE rather than one carrying it at the top — the walk
    /// behind every question of this stage steps through a member whether the declaration states
    /// a structure or a list at it ([`super::super::judged_at`]), so the structures are what a
    /// chain of any length is probed through.
    fn document_at(chain: &[&str], value: Value) -> Value {
        chain
            .iter()
            .rev()
            .fold(value, |nested, member| json!({ *member: nested }))
    }

    /// RULE: a value shorter than its property's `minLength` or longer than its `maxLength` is
    /// reported with the bound it was held to and the length it had, and a value at either bound
    /// passes — so every row is exercised on each published bound and one past it.
    #[test]
    fn a_value_outside_its_published_bounds_is_reported_with_that_bound() {
        for row in BOUNDED_PROPERTIES {
            let property = row.property.last().copied().unwrap_or_default();
            // (case, how long the value is, the bound it is outside — `None` where it is inside
            // both). Built from the bounds the row actually states, so a row stating only one of
            // them is probed on that one alone.
            let mut cases: Vec<(&str, usize, Option<Bound>)> = Vec::new();
            if let Some(minimum) = row.min_length {
                cases.push(("at the lower bound", minimum, None));
                if minimum > 0 {
                    cases.push((
                        "one character short of the lower bound",
                        minimum - 1,
                        Some(Bound::Minimum(minimum)),
                    ));
                }
            }
            if let Some(maximum) = row.max_length {
                cases.push(("at the upper bound", maximum, None));
                cases.push((
                    "one character past the upper bound",
                    maximum + 1,
                    Some(Bound::Maximum(maximum)),
                ));
            }
            for (case, length, outside) in cases {
                let resource = declared(
                    "R",
                    row.resource_type,
                    document_at(row.property, json!("a".repeat(length))),
                );
                let failed = values_outside_their_lengths(&resource);
                match outside {
                    None => assert!(
                        failed.is_empty(),
                        "case {property} {case:?}: expected a value inside the bounds to pass, \
                         got {failed:?}"
                    ),
                    Some(bound) => {
                        let failure = failed.first().unwrap_or_else(|| {
                            panic!(
                                "case {property} {case:?}: expected the bound to be reported, \
                                 got none"
                            )
                        });
                        assert_eq!(
                            failure.reason,
                            length_failure_reason(row.property, bound, length),
                            "case {property} {case:?}: expected the bound and the length to be \
                             reported, got {failure:?}"
                        );
                        assert_eq!(
                            failure.path,
                            super::super::member_path("R", row.property),
                            "case {property} {case:?}: expected the property's own path, got \
                             {failure:?}"
                        );
                    }
                }
            }
        }
    }

    /// RULE: a value that is not TEXT has no length this stage judges, so it is admitted and
    /// left to the service that owns the resource.
    #[test]
    fn a_value_that_is_not_text_has_no_length_to_judge() {
        for row in BOUNDED_PROPERTIES {
            let property = row.property.last().copied().unwrap_or_default();
            for value in [json!(7), json!(true), json!({"Ref": "AParameter"}), json!([])] {
                let resource =
                    declared("R", row.resource_type, document_at(row.property, value.clone()));
                let failed = values_outside_their_lengths(&resource);
                assert!(
                    failed.is_empty(),
                    "case {property} {value:?}: expected a value that is no text to be admitted, \
                     got {failed:?}"
                );
            }
        }
    }

    /// RULE: a property whose schema states its minimum CONDITIONALLY is held to the bound the
    /// declaration's own values select — the relaxed one where the declaration states the flag
    /// that relaxes it, the row's own where it states it false or states nothing — over every
    /// row of the conditional catalogue and every spelling of the flag.
    #[test]
    fn a_conditional_minimum_is_the_one_the_declaration_selects() {
        for relaxed in RELAXED_MINIMUMS {
            let row = BOUNDED_PROPERTIES
                .iter()
                .find(|row| {
                    row.resource_type == relaxed.resource_type && row.property == relaxed.property
                })
                .unwrap_or_else(|| {
                    panic!("a conditional minimum names a bounded property: {relaxed:?}")
                });
            let default_minimum = row
                .min_length
                .expect("a conditional minimum relaxes a minimum the row states");
            let relaxed_minimum = relaxed.min_length.unwrap_or_default();
            assert!(
                relaxed_minimum < default_minimum,
                "a conditional minimum is the LOWER one: {relaxed:?}"
            );
            // The shortest value the default bound refuses, which is what the flag decides
            // about: everything from the relaxed bound up to one short of the default one.
            let judged = "a".repeat(relaxed_minimum);

            // (case, the value the flag is declared with, whether the stage refuses the value)
            let cases: [(&str, Option<Value>, bool); 6] = [
                ("the flag is not declared at all", None, true),
                ("the flag is declared false", Some(json!(false)), true),
                ("the flag is declared as the text of false", Some(json!("false")), true),
                ("the flag is declared true", Some(json!(true)), false),
                ("the flag is declared as the text of true", Some(json!("true")), false),
                (
                    "the flag is declared as the text of true, capitalised",
                    Some(json!("True")),
                    false,
                ),
            ];
            for (case, flag, refused) in cases {
                let mut properties = document_at(row.property, json!(judged));
                if let Some(flag) = flag {
                    merge(&mut properties, document_at(relaxed.relaxed_by, flag));
                }
                let resource = declared("R", row.resource_type, properties.clone());
                let failed = values_outside_their_lengths(&resource);
                assert_eq!(
                    !failed.is_empty(),
                    refused,
                    "case {case:?} on {:?}: expected the value of {} character(s) to be \
                     {}, got {failed:?} for {properties}",
                    relaxed.property,
                    judged.chars().count(),
                    if refused { "refused" } else { "admitted" }
                );
                if refused {
                    let reason = length_failure_reason(
                        row.property,
                        Bound::Minimum(default_minimum),
                        judged.chars().count(),
                    );
                    assert_eq!(
                        failed.first().map(|failure| failure.reason.clone()),
                        Some(reason.clone()),
                        "case {case:?} on {:?}: expected {reason:?}, got {failed:?}",
                        relaxed.property
                    );
                }
            }
        }
    }

    /// Fold `addition`'s members into `document`, so one property document can carry both the
    /// judged value and the flag that relaxes its bound wherever each of them sits.
    fn merge(document: &mut Value, addition: Value) {
        let (Some(into), Value::Object(addition)) = (document.as_object_mut(), addition) else {
            return;
        };
        for (member, value) in addition {
            match into.get_mut(&member) {
                Some(existing) => merge(existing, value),
                None => {
                    into.insert(member, value);
                }
            }
        }
    }
}
