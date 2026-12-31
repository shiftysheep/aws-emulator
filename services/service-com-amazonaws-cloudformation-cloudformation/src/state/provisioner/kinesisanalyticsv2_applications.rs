// SPDX-License-Identifier: CC0-1.0

//! The Managed Service for Apache Flink arms: the application an
//! `AWS::KinesisAnalyticsV2::Application` declares and the enhanced snapshot an
//! `AWS::KinesisAnalyticsV2::Snapshot` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! ## Why the resources are really created
//!
//! A stack that reported either resource created while nothing created it hands a client an
//! identifier the owning service refuses: `DescribeApplication`, `StartApplication`,
//! `UpdateApplication` and `CreateSnapshot` each address an application by the NAME it was
//! created under, and answer `ResourceNotFoundException` for a name that service holds no
//! application for. So the application the template declares is created through that service's
//! own `CreateApplication`, reconfigured through its `UpdateApplication` and removed through its
//! `DeleteApplication`; the snapshot through `CreateSnapshot` and `DeleteSnapshot`.
//!
//! Neither name is the owning service's to mint: `CreateApplication` takes the
//! `ApplicationName` ("the name of your application") and `CreateSnapshot` the `SnapshotName`
//! ("the name must be unique among the snapshots in your account and Region"), and that name is
//! the handle every later call takes — so each stays the physical id the naming rules already
//! compute for the type, which is what the type's `Ref` returns.
//!
//! ## The properties
//!
//! Every property of `AWS::KinesisAnalyticsV2::Application` is a member of `CreateApplication`
//! under the same name ([`APPLICATION_CREATE_MEMBERS`]), nested members included: the
//! type's `ApplicationConfiguration` IS that operation's own `ApplicationConfiguration`,
//! member for member. Two are not members of that create at all and reach the owning service
//! through a call of their own:
//!
//! * `ApplicationMaintenanceConfiguration` is `UpdateApplicationMaintenanceConfiguration`'s
//!   own `ApplicationMaintenanceConfigurationUpdate`, that create taking no maintenance window;
//! * `RunConfiguration` is the STARTING parameters of a run
//!   (`UpdateApplicationRequest$RunConfigurationUpdate`, which that service takes only for an
//!   application that is running), and `CreateApplication` models no run configuration — a
//!   created application runs nothing.
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): an application reported created without the code or the
//! runtime its declaration asked for is the shallow success these arms exist to avoid.
//!
//! `Tags` is the `[{Key, Value}]` list `CreateApplication` and `CreateSnapshot` each take under
//! that name, so the tags CloudFormation gives the resource travel on the create beside the
//! declaration's own ([`tags_of`]) and the set is reconciled afterwards through that service's
//! own `TagResource`/`UntagResource`, addressed by the ARN it minted.
//!
//! ## Applying a CHANGED declaration
//!
//! "Managed Service for Apache Flink updates the `ApplicationVersionId` each time you update
//! your application" — `UpdateApplication` is the one call that changes an application that
//! already exists, and it takes each configuration member at the member its own `*Update`
//! structure spells it with ([`UPDATE_STRUCTURES`]). So one deployment makes ONE such call,
//! carrying every changed property the call has a member for, and the application keeps the ARN
//! and the `CreateTimestamp` it was created with while its version advances by one.
//!
//! A change that call cannot make is reported as not applied rather than as a success that
//! dropped it ([`super::super::provisioning::reconcile`] says so): the application's
//! description and its mode, which that operation models no member for, and the two
//! configuration members whose update addresses an element by an identifier the OWNING service
//! minted and the template does not state (a SQL application's inputs, outputs and reference
//! data sources, each addressed by its own id; a VPC configuration, addressed by its
//! `VpcConfigurationId`).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value: the runtime an application runs, the code it runs, the
//! role it runs as, and the status a snapshot can be taken in are the owning service's own — so
//! a declaration naming a runtime it does not create applications on, or a snapshot of an
//! application that is not running, is ITS refusal, reported as that resource's create failure
//! and rolling the stack back, which is what a client calling that service directly would see.

use super::*;

/// The two resource types this file's arms provision. Their namespace segment is that model's
/// own `awsService.cloudFormationName` (`KinesisAnalyticsV2`), which is neither its signing
/// name (`kinesisanalytics`) nor its `sdkId` (`Kinesis Analytics V2`).
pub(in crate::state) const KINESISANALYTICSV2_APPLICATION: &str =
    "AWS::KinesisAnalyticsV2::Application";
pub(in crate::state) const KINESISANALYTICSV2_SNAPSHOT: &str = "AWS::KinesisAnalyticsV2::Snapshot";

/// Managed Service for Apache Flink's signing name, from its model (`sigv4Name:
/// kinesisanalytics`, which is also its `endpointPrefix` and `awsService.arnNamespace`).
const KINESISANALYTICSV2_SIGNING_NAME: &str = "kinesisanalytics";

/// The `X-Amz-Target` prefix its awsJson1_1 wire names an operation under: the SERVICE SHAPE,
/// API-version suffix included. That suffix is what tells this API version apart from the
/// 2015-08-14 one behind the same endpoint and the same signing name, so it is part of the
/// target rather than something the signing name decides.
const KINESISANALYTICSV2_TARGET_PREFIX: &str = "KinesisAnalytics_20180523";

/// The error code that service answers for an application or a snapshot it does not hold
/// (`ResourceNotFoundException`, the modelled refusal of its reads, updates and deletes).
const KINESISANALYTICSV2_NOT_FOUND: &str = "ResourceNotFoundException";

/// The `ApplicationStatus` an application is DELETABLE in: `DeleteApplication` is refused for an
/// application in any other status, that service holding one in a transient status unavailable
/// for the operation.
const APPLICATION_READY: &str = "READY";

/// The `ApplicationStatus` values a teardown only has to WAIT OUT: a change already under way
/// that the clock settles on its own, after which the application is [`APPLICATION_READY`] or
/// running.
const APPLICATION_SETTLING: &[&str] = &[
    "STOPPING",
    "FORCE_STOPPING",
    "ROLLING_BACK",
    "MAINTENANCE",
    "DELETING",
];

/// The `SnapshotStatus` an enhanced snapshot is USABLE in: "when Managed Service for Apache
/// Flink accepts the request, the status is `CREATING`" (`CreateSnapshotResponse$SnapshotStatus`)
/// and "the value is `0` until the snapshot status is `READY`"
/// (`SnapshotInfoDetails$SnapshotSizeInBytes`), so a snapshot is finished when that service
/// reports it `READY`.
const SNAPSHOT_READY: &str = "READY";

/// The `SnapshotStatus` a snapshot is still being made in.
const SNAPSHOT_CREATING: &str = "CREATING";

/// How often a teardown asks that service again whether the application it stopped has settled,
/// and how long it keeps asking. The span a status change takes is the owning service's, so what
/// is waited for is the CONDITION; the bound only keeps a teardown from waiting forever on a
/// service that never settles it.
const APPLICATION_SETTLE_CHECK_INTERVAL: ::std::time::Duration =
    ::std::time::Duration::from_millis(100);
const APPLICATION_SETTLE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// The operations these arms call, as that service's own model names them.
const CREATE_APPLICATION: &str = "CreateApplication";
const DESCRIBE_APPLICATION: &str = "DescribeApplication";
const UPDATE_APPLICATION: &str = "UpdateApplication";
const UPDATE_APPLICATION_MAINTENANCE_CONFIGURATION: &str =
    "UpdateApplicationMaintenanceConfiguration";
const DELETE_APPLICATION: &str = "DeleteApplication";
const STOP_APPLICATION: &str = "StopApplication";
const CREATE_SNAPSHOT: &str = "CreateSnapshot";
const DESCRIBE_SNAPSHOT: &str = "DescribeSnapshot";
const DELETE_SNAPSHOT: &str = "DeleteSnapshot";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";

/// The members of `CreateApplication` that are `AWS::KinesisAnalyticsV2::Application`
/// properties of the same name.
///
/// Source: the type's own resource reference against `CreateApplicationRequest`
/// (`smithy_query(query="operation", operation="CreateApplication")` on that model). The
/// application's NAME is not here because it is the resource's physical id, sent as that
/// operation's own `ApplicationName` by the create below, and `Tags` is not because the set the
/// resource must end up carrying is more than the declaration's own ([`tags_of`]).
const APPLICATION_CREATE_MEMBERS: &[&str] = &[
    "ApplicationConfiguration",
    "ApplicationDescription",
    "ApplicationMode",
    "RuntimeEnvironment",
    "ServiceExecutionRole",
];

/// Every `AWS::KinesisAnalyticsV2::Application` property these arms carry onto the owning API,
/// so a declaration stating one outside the set is REFUSED rather than reported as created
/// without it ([`refuse_unmapped_properties`]).
const APPLICATION_MAPPED_PROPERTIES: &[&str] = &[
    "ApplicationConfiguration",
    "ApplicationDescription",
    "ApplicationMaintenanceConfiguration",
    "ApplicationMode",
    "ApplicationName",
    "RunConfiguration",
    "RuntimeEnvironment",
    "ServiceExecutionRole",
    "Tags",
];

/// Every `AWS::KinesisAnalyticsV2::Snapshot` property they carry, for the same reason: the
/// application the snapshot is taken of, the snapshot's own name and description, and its tags —
/// which are `CreateSnapshot`'s own members.
const SNAPSHOT_MAPPED_PROPERTIES: &[&str] = &[
    "ApplicationName",
    "SnapshotDescription",
    "SnapshotName",
    "Tags",
];

/// The property a snapshot's source application is declared in, which is `CreateSnapshot`'s own
/// `ApplicationName`.
const APPLICATION_NAME_PROPERTY: &str = "ApplicationName";

/// The property an application's maintenance window is declared under, and the member and
/// structure `UpdateApplicationMaintenanceConfiguration` takes it at.
const MAINTENANCE_PROPERTY: &str = "ApplicationMaintenanceConfiguration";
const MAINTENANCE_UPDATE_MEMBER: &str = "ApplicationMaintenanceConfigurationUpdate";
const MAINTENANCE_WINDOW_PROPERTY: &str = "ApplicationMaintenanceWindowStartTime";
const MAINTENANCE_WINDOW_UPDATE_MEMBER: &str = "ApplicationMaintenanceWindowStartTimeUpdate";

/// The properties whose change `UpdateApplication` itself carries, each at the member that
/// operation spells it with.
const APPLICATION_CONFIGURATION_PROPERTY: &str = "ApplicationConfiguration";
const APPLICATION_CONFIGURATION_UPDATE_MEMBER: &str = "ApplicationConfigurationUpdate";
const SERVICE_EXECUTION_ROLE_PROPERTY: &str = "ServiceExecutionRole";
const SERVICE_EXECUTION_ROLE_UPDATE_MEMBER: &str = "ServiceExecutionRoleUpdate";
const RUNTIME_ENVIRONMENT_PROPERTY: &str = "RuntimeEnvironment";
const RUNTIME_ENVIRONMENT_UPDATE_MEMBER: &str = "RuntimeEnvironmentUpdate";
const RUN_CONFIGURATION_PROPERTY: &str = "RunConfiguration";
const RUN_CONFIGURATION_UPDATE_MEMBER: &str = "RunConfigurationUpdate";

/// The properties a changed declaration reaches the owning service with — through
/// `UpdateApplication` itself, through the maintenance call of its own, or through that
/// service's tagging calls ([`retag_kinesisanalyticsv2_resource`]). A property outside this set
/// that a deployment states differently is one no call of that service applies to an
/// application that exists, so the change is reported as not applied.
const APPLICATION_UPDATABLE_PROPERTIES: &[&str] = &[
    APPLICATION_CONFIGURATION_PROPERTY,
    MAINTENANCE_PROPERTY,
    RUN_CONFIGURATION_PROPERTY,
    RUNTIME_ENVIRONMENT_PROPERTY,
    SERVICE_EXECUTION_ROLE_PROPERTY,
    "Tags",
];

/// The member `UpdateApplication` addresses the version in force by, which "you use to
/// implement strong concurrency for application updates": it is the application's CURRENT
/// version, read off that service's own report of it immediately before the call rather than
/// kept here.
const CURRENT_VERSION_MEMBER: &str = "CurrentApplicationVersionId";

/// The members that service reports an application and a snapshot's identity in.
const APPLICATION_DETAIL_MEMBER: &str = "ApplicationDetail";
const APPLICATION_ARN_MEMBER: &str = "ApplicationARN";
const APPLICATION_STATUS_MEMBER: &str = "ApplicationStatus";
const APPLICATION_VERSION_MEMBER: &str = "ApplicationVersionId";
const APPLICATION_CREATE_TIMESTAMP_MEMBER: &str = "CreateTimestamp";
const SNAPSHOT_DETAILS_MEMBER: &str = "SnapshotInfoDetails";
const SNAPSHOT_ARN_MEMBER: &str = "SnapshotArn";
const SNAPSHOT_STATUS_MEMBER: &str = "SnapshotStatus";
const SNAPSHOT_CREATION_TIMESTAMP_MEMBER: &str = "SnapshotCreationTimestamp";

/// The member each call addresses an application and a snapshot by, and the one the tagging
/// calls address either resource by.
const APPLICATION_NAME_MEMBER: &str = "ApplicationName";
const SNAPSHOT_NAME_MEMBER: &str = "SnapshotName";
const RESOURCE_ARN_MEMBER: &str = "ResourceARN";
const TAGS_MEMBER: &str = "Tags";
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// The member a forced stop is asked for under, and the value that asks for one: "set to true to
/// force the application to stop" (`StopApplicationRequest$Force`).
const FORCE_MEMBER: &str = "Force";

/// The members `DescribeApplication` reports an application's declaration back under, as
/// `(property, member)` pairs, for drift detection — the scalars of `ApplicationDetail`
/// (`smithy_query(query="shape", shape="ApplicationDetail")`) this type declares as properties.
/// A property that is a STRUCTURE is not a scalar of that record, which is the position every
/// non-scalar property is in ([`super::drift`]).
const APPLICATION_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("ApplicationDescription", "ApplicationDescription"),
    ("ApplicationMode", "ApplicationMode"),
    ("ApplicationName", "ApplicationName"),
    ("RuntimeEnvironment", "RuntimeEnvironment"),
    ("ServiceExecutionRole", "ServiceExecutionRole"),
];

/// The members `DescribeSnapshot` reports a snapshot's declaration back under, from
/// `SnapshotInfoDetails` — its own name and description.
const SNAPSHOT_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("SnapshotDescription", "SnapshotDescription"),
    ("SnapshotName", "SnapshotName"),
];

/// Which of the two resources an arm that serves both is serving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::KinesisAnalyticsV2::Application`: the application `CreateApplication` makes.
    Application,
    /// `AWS::KinesisAnalyticsV2::Snapshot`: the enhanced snapshot `CreateSnapshot` makes.
    Snapshot,
}

impl Resource {
    /// What the resource is called in a sentence this module words about it — the noun the
    /// refusals of [`delete_kinesisanalyticsv2_application`] and its siblings name it by.
    fn noun(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Snapshot => "enhanced snapshot",
        }
    }
}

/// The sentence this module words about a resource the owning service reports WITHOUT the value
/// every call on it takes, which is no resource a stack can go on operating.
fn reported_without(kind: Resource, physical_resource_id: &str, member: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the Managed Service for Apache Flink control plane reports the {} \
             {physical_resource_id} without a {member}",
            kind.noun()
        ),
    }
}

/// One member of a configuration structure, as that structure's `*Update` sibling spells it.
#[derive(Debug, Clone, Copy)]
struct UpdateMember {
    /// The member the configuration document states.
    stated: &'static str,
    /// The member the update structure takes that value at.
    update: &'static str,
    /// The configuration structure the member's own VALUE is — a row of
    /// [`UPDATE_STRUCTURES`] — or the empty string where the value travels as it stands.
    nested: &'static str,
}

/// One configuration structure and its members, keyed by the structure the CONFIGURATION side
/// names.
#[derive(Debug, Clone, Copy)]
struct UpdateStructure {
    /// The configuration structure this row rewrites.
    configuration: &'static str,
    /// Its members, each with the member its `*Update` sibling takes it at.
    members: &'static [UpdateMember],
}

/// How `ApplicationConfiguration` is spelled as the `ApplicationConfigurationUpdate`
/// `UpdateApplication` takes, level by level.
///
/// Source: each `*Update` shape of that model against the configuration shape it updates
/// (`smithy_query(query="shape", shape="ApplicationConfigurationUpdate")` and the shapes it
/// names). The rule is one rename per member — the configuration's member name with the update
/// structure's own suffix — and the VALUE under it is the declaration's own, byte for byte.
///
/// `SqlApplicationConfiguration` and `VpcConfigurations` are deliberately absent: each one's
/// update addresses an ELEMENT by an identifier the owning service minted (an `InputId`, an
/// `OutputId`, a `ReferenceId`, a `VpcConfigurationId`) which the template states nowhere, so a
/// declaration that changes one is reported as not applied rather than submitted with an
/// identifier invented here.
const UPDATE_STRUCTURES: &[UpdateStructure] = &[
    UpdateStructure {
        configuration: "ApplicationConfiguration",
        members: &[
            UpdateMember {
                stated: "ApplicationCodeConfiguration",
                update: "ApplicationCodeConfigurationUpdate",
                nested: "ApplicationCodeConfiguration",
            },
            UpdateMember {
                stated: "ApplicationEncryptionConfiguration",
                update: "ApplicationEncryptionConfigurationUpdate",
                nested: "ApplicationEncryptionConfiguration",
            },
            UpdateMember {
                stated: "ApplicationSnapshotConfiguration",
                update: "ApplicationSnapshotConfigurationUpdate",
                nested: "ApplicationSnapshotConfiguration",
            },
            UpdateMember {
                stated: "ApplicationSystemRollbackConfiguration",
                update: "ApplicationSystemRollbackConfigurationUpdate",
                nested: "ApplicationSystemRollbackConfiguration",
            },
            UpdateMember {
                stated: "EnvironmentProperties",
                update: "EnvironmentPropertyUpdates",
                nested: "EnvironmentProperties",
            },
            UpdateMember {
                stated: "FlinkApplicationConfiguration",
                update: "FlinkApplicationConfigurationUpdate",
                nested: "FlinkApplicationConfiguration",
            },
            UpdateMember {
                stated: "ZeppelinApplicationConfiguration",
                update: "ZeppelinApplicationConfigurationUpdate",
                nested: "ZeppelinApplicationConfiguration",
            },
        ],
    },
    UpdateStructure {
        configuration: "ApplicationCodeConfiguration",
        members: &[
            UpdateMember {
                stated: "CodeContent",
                update: "CodeContentUpdate",
                nested: "CodeContent",
            },
            UpdateMember {
                stated: "CodeContentType",
                update: "CodeContentTypeUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "CodeContent",
        members: &[
            UpdateMember {
                stated: "S3ContentLocation",
                update: "S3ContentLocationUpdate",
                nested: "S3ContentLocation",
            },
            UpdateMember {
                stated: "TextContent",
                update: "TextContentUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "ZipFileContent",
                update: "ZipFileContentUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "S3ContentLocation",
        members: &[
            UpdateMember {
                stated: "BucketARN",
                update: "BucketARNUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "FileKey",
                update: "FileKeyUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "ObjectVersion",
                update: "ObjectVersionUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "ApplicationEncryptionConfiguration",
        members: &[
            UpdateMember {
                stated: "KeyId",
                update: "KeyIdUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "KeyType",
                update: "KeyTypeUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "ApplicationSnapshotConfiguration",
        members: &[
            UpdateMember {
                stated: "SnapshotMode",
                update: "SnapshotModeUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "SnapshotsEnabled",
                update: "SnapshotsEnabledUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "ApplicationSystemRollbackConfiguration",
        members: &[UpdateMember {
            stated: "RollbackEnabled",
            update: "RollbackEnabledUpdate",
            nested: "",
        }],
    },
    UpdateStructure {
        configuration: "EnvironmentProperties",
        members: &[UpdateMember {
            stated: "PropertyGroups",
            update: "PropertyGroups",
            nested: "",
        }],
    },
    UpdateStructure {
        configuration: "FlinkApplicationConfiguration",
        members: &[
            UpdateMember {
                stated: "CheckpointConfiguration",
                update: "CheckpointConfigurationUpdate",
                nested: "CheckpointConfiguration",
            },
            UpdateMember {
                stated: "MonitoringConfiguration",
                update: "MonitoringConfigurationUpdate",
                nested: "MonitoringConfiguration",
            },
            UpdateMember {
                stated: "ParallelismConfiguration",
                update: "ParallelismConfigurationUpdate",
                nested: "ParallelismConfiguration",
            },
        ],
    },
    UpdateStructure {
        configuration: "CheckpointConfiguration",
        members: &[
            UpdateMember {
                stated: "CheckpointInterval",
                update: "CheckpointIntervalUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "CheckpointingEnabled",
                update: "CheckpointingEnabledUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "ConfigurationType",
                update: "ConfigurationTypeUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "MinPauseBetweenCheckpoints",
                update: "MinPauseBetweenCheckpointsUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "MonitoringConfiguration",
        members: &[
            UpdateMember {
                stated: "ConfigurationType",
                update: "ConfigurationTypeUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "LogLevel",
                update: "LogLevelUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "MetricsLevel",
                update: "MetricsLevelUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "ParallelismConfiguration",
        members: &[
            UpdateMember {
                stated: "AutoScalingEnabled",
                update: "AutoScalingEnabledUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "ConfigurationType",
                update: "ConfigurationTypeUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "Parallelism",
                update: "ParallelismUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "ParallelismPerKPU",
                update: "ParallelismPerKPUUpdate",
                nested: "",
            },
        ],
    },
    UpdateStructure {
        configuration: "ZeppelinApplicationConfiguration",
        members: &[
            UpdateMember {
                stated: "CatalogConfiguration",
                update: "CatalogConfigurationUpdate",
                nested: "CatalogConfiguration",
            },
            UpdateMember {
                stated: "CustomArtifactsConfiguration",
                update: "CustomArtifactsConfigurationUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "DeployAsApplicationConfiguration",
                update: "DeployAsApplicationConfigurationUpdate",
                nested: "DeployAsApplicationConfiguration",
            },
            UpdateMember {
                stated: "MonitoringConfiguration",
                update: "MonitoringConfigurationUpdate",
                nested: "ZeppelinMonitoringConfiguration",
            },
        ],
    },
    UpdateStructure {
        configuration: "ZeppelinMonitoringConfiguration",
        members: &[UpdateMember {
            stated: "LogLevel",
            update: "LogLevelUpdate",
            nested: "",
        }],
    },
    UpdateStructure {
        configuration: "CatalogConfiguration",
        members: &[UpdateMember {
            stated: "GlueDataCatalogConfiguration",
            update: "GlueDataCatalogConfigurationUpdate",
            nested: "GlueDataCatalogConfiguration",
        }],
    },
    UpdateStructure {
        configuration: "GlueDataCatalogConfiguration",
        members: &[UpdateMember {
            stated: "DatabaseARN",
            update: "DatabaseARNUpdate",
            nested: "",
        }],
    },
    UpdateStructure {
        configuration: "DeployAsApplicationConfiguration",
        members: &[UpdateMember {
            stated: "S3ContentLocation",
            update: "S3ContentLocationUpdate",
            nested: "S3ContentBaseLocation",
        }],
    },
    UpdateStructure {
        configuration: "S3ContentBaseLocation",
        members: &[
            UpdateMember {
                stated: "BasePath",
                update: "BasePathUpdate",
                nested: "",
            },
            UpdateMember {
                stated: "BucketARN",
                update: "BucketARNUpdate",
                nested: "",
            },
        ],
    },
];

/// The members of an application's configuration the owning model types as a BOOLEAN, in both
/// the configuration spelling and the `*Update` one — a template states every property value as
/// a scalar of the author's own choosing, so each is read as the type that member is modelled as
/// before the request is sent ([`modelled_declaration`]).
const BOOLEAN_MEMBERS: &[&str] = &[
    "AllowNonRestoredState",
    "AutoScalingEnabled",
    "AutoScalingEnabledUpdate",
    "CheckpointingEnabled",
    "CheckpointingEnabledUpdate",
    "RollbackEnabled",
    "RollbackEnabledUpdate",
    "SnapshotsEnabled",
    "SnapshotsEnabledUpdate",
];

/// The members it types as a NUMBER, in both spellings.
const NUMBER_MEMBERS: &[&str] = &[
    "CheckpointInterval",
    "CheckpointIntervalUpdate",
    "MinPauseBetweenCheckpoints",
    "MinPauseBetweenCheckpointsUpdate",
    "Parallelism",
    "ParallelismPerKPU",
    "ParallelismPerKPUUpdate",
    "ParallelismUpdate",
];

/// The member whose keys are the APPLICATION AUTHOR's own — the execution properties of one
/// property group (`PropertyGroup$PropertyMap`, a map of text to text) — so every scalar under
/// it is the text it spells and no name inside it says anything about a modelled type.
const PROPERTY_MAP_MEMBER: &str = "PropertyMap";

/// What the owning model types one member of an application's configuration as.
fn modelled_configuration_member(member: &str) -> ModelledScalar {
    if member == PROPERTY_MAP_MEMBER {
        return ModelledScalar::TextThroughout;
    }
    if BOOLEAN_MEMBERS.contains(&member) {
        return ModelledScalar::Boolean;
    }
    if NUMBER_MEMBERS.contains(&member) {
        return ModelledScalar::Number;
    }
    ModelledScalar::AsWritten
}

/// Create the application the declaration asks for, in Managed Service for Apache Flink — so a
/// client that deployed the stack reads it back through that service's own
/// `DescribeApplication`, starts it with `StartApplication` and takes snapshots of it, rather
/// than being answered `ResourceNotFoundException` for an application nothing created.
///
/// The declaration IS the request, under the name that is this resource's physical id, with the
/// declared tags beside the ones CloudFormation gives the resource ([`tags_of`]) in the
/// `[{Key, Value}]` list that create takes them as. The maintenance window the declaration
/// states is applied afterwards through the one call of that service that sets one, the create
/// taking no such member.
pub(super) async fn create_kinesisanalyticsv2_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, APPLICATION_MAPPED_PROPERTIES)?;
    let declared = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    request.insert(
        APPLICATION_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    for member in APPLICATION_CREATE_MEMBERS {
        if let Some(value) = declared.get(*member) {
            request.insert(
                (*member).to_string(),
                modelled_declaration(member, value, &modelled_configuration_member),
            );
        }
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    call_kinesisanalyticsv2(ctx, region, CREATE_APPLICATION, &Value::Object(request)).await?;
    // The maintenance window is no member of that create: it is set by the one call of that
    // service that sets one, on the application this create just made.
    apply_maintenance_window(
        ctx,
        region,
        &resource.physical_resource_id,
        &resource.properties,
    )
    .await?;
    // The application keeps the name the naming rules computed — that name IS its identity in
    // that service — and the type publishes no attribute of its own, so nothing here replaces
    // the identifier or the attributes the record already carries.
    Ok(Created::default())
}

/// Create the enhanced snapshot the declaration asks for, of the application it names.
///
/// `CreateSnapshot` decides everything about whether the snapshot can be taken: "the
/// application must be in the `RUNNING` status, use Apache Flink version 1.20 or later, and use
/// the `ENHANCED_SNAPSHOTS` snapshot mode". A declaration that asks for a snapshot of an
/// application outside those conditions is that service's refusal, reported as this resource's
/// create failure — nothing here judges it.
pub(super) async fn create_kinesisanalyticsv2_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, SNAPSHOT_MAPPED_PROPERTIES)?;
    let mut request = Map::new();
    request.insert(
        SNAPSHOT_NAME_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    if let Some(application) = resource
        .properties
        .get(APPLICATION_NAME_PROPERTY)
        .and_then(scalar_text)
    {
        request.insert(
            APPLICATION_NAME_MEMBER.to_string(),
            Value::String(application),
        );
    }
    if let Some(description) = resource.properties.get("SnapshotDescription") {
        request.insert("SnapshotDescription".to_string(), description.clone());
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    call_kinesisanalyticsv2(ctx, region, CREATE_SNAPSHOT, &Value::Object(request)).await?;
    Ok(Created::default())
}

/// Whether that service has finished making the snapshot a stack created.
///
/// "This operation is asynchronous. The response returns the snapshot ARN with the `CREATING`
/// status" (`CreateSnapshot`), and the snapshot carries no state until it is `READY` — "the
/// value is `0` until the snapshot status is `READY`" — so the resource's creation is held open
/// until that service reports it there. A snapshot it no longer holds, or one it settled
/// anywhere else, is one no wait brings up.
pub(super) async fn kinesisanalyticsv2_snapshot_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    snapshot_name: &str,
) -> Result<Readiness, Refusal> {
    let Some(details) = read_snapshot(ctx, region, snapshot_name).await? else {
        return Ok(Readiness::Failed(format!(
            "Managed Service for Apache Flink holds no enhanced snapshot {snapshot_name}"
        )));
    };
    let status = reported_text(&details, SNAPSHOT_STATUS_MEMBER).unwrap_or_default();
    if status == SNAPSHOT_READY {
        return Ok(Readiness::Ready);
    }
    if status == SNAPSHOT_CREATING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "Managed Service for Apache Flink reports enhanced snapshot {snapshot_name} as {status}"
    )))
}

/// Whether that service has finished removing the resource a stack deleted: it is gone once
/// that service no longer holds it, either delete leaving the resource in a status it is still
/// being removed from.
pub(super) async fn kinesisanalyticsv2_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let (record, status_member) = match kind {
        Resource::Application => (
            read_application(ctx, region, physical_resource_id).await?,
            APPLICATION_STATUS_MEMBER,
        ),
        Resource::Snapshot => (
            read_snapshot(ctx, region, physical_resource_id).await?,
            SNAPSHOT_STATUS_MEMBER,
        ),
    };
    match record {
        None => Ok(Removal::Gone),
        Some(record) => Ok(Removal::Pending(
            reported_text(&record, status_member).unwrap_or_default(),
        )),
    }
}

/// Apply a changed declaration to the application the stack created, through the calls that
/// service publishes for one that already exists.
///
/// ONE `UpdateApplication` carries every changed property that operation has a member for, so
/// the application's version advances by exactly one for one deployment, and it keeps the ARN
/// and the `CreateTimestamp` it was created with. The maintenance window is a call of its own,
/// that operation taking no member for it.
///
/// `Ok(None)` is a change no call of that service makes to an application that exists: its
/// description or its mode, which `UpdateApplication` models no member for, and a configuration
/// member whose update addresses an element by an identifier that service minted
/// ([`UPDATE_STRUCTURES`]).
pub(super) async fn update_kinesisanalyticsv2_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        APPLICATION_MAPPED_PROPERTIES,
    )?;
    let changed = changed_properties(&resource.properties, declared);
    if changed.is_empty() {
        // The declaration says nothing new about the application, so there is nothing to ask
        // that service: a deployment reaches here for a stack-level change too.
        return Ok(Some(Created::default()));
    }
    if changed
        .iter()
        .any(|property| !APPLICATION_UPDATABLE_PROPERTIES.contains(&property.as_str()))
    {
        return Ok(None);
    }

    let name = &resource.physical_resource_id;
    if changed
        .iter()
        .any(|property| property != MAINTENANCE_PROPERTY && property != "Tags")
    {
        // The version the call is made against is that service's, not the template's: "a value
        // you use to implement strong concurrency for application updates". It is read off its
        // own report of the application immediately before the change is asked for; an
        // application it no longer holds has nothing a change could be applied to.
        let Some(detail) = read_application(ctx, region, name).await? else {
            return Ok(None);
        };
        let Some(version) = detail.get(APPLICATION_VERSION_MEMBER).cloned() else {
            return Ok(None);
        };
        let status = reported_text(&detail, APPLICATION_STATUS_MEMBER).unwrap_or_default();
        let mut request = Map::new();
        request.insert(
            APPLICATION_NAME_MEMBER.to_string(),
            Value::String(name.clone()),
        );
        request.insert(CURRENT_VERSION_MEMBER.to_string(), version);
        if changed
            .iter()
            .any(|property| property == APPLICATION_CONFIGURATION_PROPERTY)
        {
            let Some(configuration) = declared.get(APPLICATION_CONFIGURATION_PROPERTY) else {
                // A declaration that DROPPED the configuration it used to state asks for the
                // defaults that service applies to an application made without one, and
                // `ApplicationConfigurationUpdate` has no member that states "the default": it
                // is the configuration itself. So the change is reported as not applied rather
                // than as a success that left the application on the configuration an earlier
                // deployment gave it.
                return Ok(None);
            };
            let stated = modelled_declaration(
                APPLICATION_CONFIGURATION_PROPERTY,
                configuration,
                &modelled_configuration_member,
            );
            let Some(update) = as_configuration_update(&stated, APPLICATION_CONFIGURATION_PROPERTY)
            else {
                return Ok(None);
            };
            request.insert(APPLICATION_CONFIGURATION_UPDATE_MEMBER.to_string(), update);
        }
        for (property, member) in [
            (
                SERVICE_EXECUTION_ROLE_PROPERTY,
                SERVICE_EXECUTION_ROLE_UPDATE_MEMBER,
            ),
            (
                RUNTIME_ENVIRONMENT_PROPERTY,
                RUNTIME_ENVIRONMENT_UPDATE_MEMBER,
            ),
        ] {
            if !changed.iter().any(|changed| changed == property) {
                continue;
            }
            let Some(value) = declared.get(property) else {
                // Neither member states "the value this application was created with", so a
                // declaration that dropped one asks for a change this call cannot make.
                return Ok(None);
            };
            request.insert(member.to_string(), value.clone());
        }
        if changed
            .iter()
            .any(|property| property == RUN_CONFIGURATION_PROPERTY)
        {
            // The starting parameters of a RUN, which that service takes only for an
            // application it is restarting: a declaration that states them for an application
            // that is not running asks for nothing this call carries, and one that changes them
            // while it IS running is applied with the restart this update makes.
            match (declared.get(RUN_CONFIGURATION_PROPERTY), status.as_str()) {
                (Some(run), "RUNNING") => {
                    request.insert(
                        RUN_CONFIGURATION_UPDATE_MEMBER.to_string(),
                        modelled_declaration(
                            RUN_CONFIGURATION_PROPERTY,
                            run,
                            &modelled_configuration_member,
                        ),
                    );
                }
                _ => return Ok(None),
            }
        }
        call_kinesisanalyticsv2(ctx, region, UPDATE_APPLICATION, &Value::Object(request)).await?;
    }
    if changed.iter().any(|property| property == MAINTENANCE_PROPERTY) {
        if declared.get(MAINTENANCE_PROPERTY).is_none() {
            // `ApplicationMaintenanceConfigurationUpdate` requires the window it moves the
            // maintenance to, so a declaration that dropped the window it used to state asks
            // for that service's own default and there is no member that states one.
            return Ok(None);
        }
        apply_maintenance_window(ctx, region, name, declared).await?;
    }
    // The application is the one that was there: its name, its ARN and the instant it was
    // created at are untouched, so the record keeps every value it published.
    Ok(Some(Created::default()))
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource`/`UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all.
///
/// Both tagging calls address the resource by the ARN that service minted for it, which is read
/// off its own report of the resource rather than rebuilt here. A resource it no longer holds
/// has no tags to reconcile.
pub(super) async fn retag_kinesisanalyticsv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(arn) = reported_arn(ctx, region, kind, &resource.physical_resource_id).await? else {
        return Ok(());
    };
    let addressing: Map<String, Value> = [(
        RESOURCE_ARN_MEMBER.to_string(),
        Value::String(arn.clone()),
    )]
    .into_iter()
    .collect();
    let answered = match call_kinesisanalyticsv2(
        ctx,
        region,
        LIST_TAGS_FOR_RESOURCE,
        &Value::Object(addressing.clone()),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == KINESISANALYTICSV2_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held = reported_tags(&answered);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let mut request = addressing.clone();
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&added, UPPER_CASED_TAG),
        );
        call_kinesisanalyticsv2(ctx, region, TAG_RESOURCE, &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = addressing;
        request.insert(TAG_KEYS_MEMBER.to_string(), tag_keys_as_list(&removed));
        call_kinesisanalyticsv2(ctx, region, UNTAG_RESOURCE, &Value::Object(request)).await?;
    }
    Ok(())
}

/// Delete the application a stack created.
///
/// `DeleteApplication` takes the `CreateTimestamp` of the application being deleted — "use the
/// `DescribeApplication` operation to get this value" — so it is read off that service's own
/// report of the application rather than rebuilt here, and an application it no longer holds is
/// already in the state the delete asks for.
///
/// An application that service still has WORK outstanding on is not available for the delete:
/// it is halted first ([`STOP_APPLICATION`], forced, which is what "set to true to force the
/// application to stop" is for), and the delete is asked once that service reports it
/// deletable. What is waited for is that CONDITION, read from that service.
pub(super) async fn delete_kinesisanalyticsv2_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    application_name: &str,
) -> Result<(), Refusal> {
    let deadline = ::std::time::Instant::now() + APPLICATION_SETTLE_DEADLINE;
    let mut halted = false;
    loop {
        let Some(detail) = read_application(ctx, region, application_name).await? else {
            return Ok(());
        };
        let status = reported_text(&detail, APPLICATION_STATUS_MEMBER).unwrap_or_default();
        if status == APPLICATION_READY {
            let Some(created_at) = detail.get(APPLICATION_CREATE_TIMESTAMP_MEMBER).cloned() else {
                // The delete takes that instant and nothing else identifies the application
                // being deleted, so reporting the delete as issued would leave the deletion
                // waiting on a call nobody made.
                return Err(reported_without(
                    Resource::Application,
                    application_name,
                    APPLICATION_CREATE_TIMESTAMP_MEMBER,
                ));
            };
            let request: Map<String, Value> = [
                (
                    APPLICATION_NAME_MEMBER.to_string(),
                    Value::String(application_name.to_string()),
                ),
                (APPLICATION_CREATE_TIMESTAMP_MEMBER.to_string(), created_at),
            ]
            .into_iter()
            .collect();
            return match call_kinesisanalyticsv2(
                ctx,
                region,
                DELETE_APPLICATION,
                &Value::Object(request),
            )
            .await
            {
                Ok(_) => Ok(()),
                Err(refusal) if refusal.code == KINESISANALYTICSV2_NOT_FOUND => Ok(()),
                Err(refusal) => Err(refusal),
            };
        }
        if !halted && !APPLICATION_SETTLING.contains(&status.as_str()) {
            // The application is running, or a change of its own is still landing on it; both
            // are halted by the one call of that service that halts one, and a forced stop is
            // what that call accepts in them.
            let request: Map<String, Value> = [
                (
                    APPLICATION_NAME_MEMBER.to_string(),
                    Value::String(application_name.to_string()),
                ),
                (FORCE_MEMBER.to_string(), Value::Bool(true)),
            ]
            .into_iter()
            .collect();
            call_kinesisanalyticsv2(ctx, region, STOP_APPLICATION, &Value::Object(request)).await?;
            halted = true;
            continue;
        }
        if ::std::time::Instant::now() >= deadline {
            // That service has not brought the application anywhere the delete can be asked
            // from, so the teardown reports what it is still in rather than a delete nobody
            // made.
            return Err(Refusal {
                code: "ResourceInUseException".to_string(),
                message: format!(
                    "the application {application_name} is still in {status} status and \
                     cannot be deleted"
                ),
            });
        }
        ::tokio::time::sleep(APPLICATION_SETTLE_CHECK_INTERVAL).await;
    }
}

/// Delete the enhanced snapshot a stack created.
///
/// `DeleteSnapshot` takes the `SnapshotCreationTimestamp` of the snapshot being deleted beside
/// its name, so that instant is read off that service's own report of the snapshot; one it no
/// longer holds is already in the state the delete asks for.
pub(super) async fn delete_kinesisanalyticsv2_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    snapshot_name: &str,
) -> Result<(), Refusal> {
    let Some(details) = read_snapshot(ctx, region, snapshot_name).await? else {
        return Ok(());
    };
    let Some(created_at) = details.get(SNAPSHOT_CREATION_TIMESTAMP_MEMBER).cloned() else {
        return Err(reported_without(
            Resource::Snapshot,
            snapshot_name,
            SNAPSHOT_CREATION_TIMESTAMP_MEMBER,
        ));
    };
    let request: Map<String, Value> = [
        (
            SNAPSHOT_NAME_MEMBER.to_string(),
            Value::String(snapshot_name.to_string()),
        ),
        (SNAPSHOT_CREATION_TIMESTAMP_MEMBER.to_string(), created_at),
    ]
    .into_iter()
    .collect();
    match call_kinesisanalyticsv2(ctx, region, DELETE_SNAPSHOT, &Value::Object(request)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == KINESISANALYTICSV2_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as that service reports it, for drift detection: its own read of
/// the application or the snapshot, by the name the stack published. One it no longer holds was
/// deleted.
pub(super) async fn describe_kinesisanalyticsv2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (record, members) = match kind {
        Resource::Application => (
            read_application(ctx, region, physical_resource_id).await?,
            APPLICATION_REPORTED_PROPERTIES,
        ),
        Resource::Snapshot => (
            read_snapshot(ctx, region, physical_resource_id).await?,
            SNAPSHOT_REPORTED_PROPERTIES,
        ),
    };
    Ok(record.map(|record| reported_as_properties(&record, members)))
}

/// Set the maintenance window the declaration states, through the one call of that service that
/// sets one. A declaration stating none asks for the window that service gives an application
/// made without one, so nothing is called.
async fn apply_maintenance_window(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    application_name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let Some(start) = properties
        .get(MAINTENANCE_PROPERTY)
        .and_then(|configuration| configuration.get(MAINTENANCE_WINDOW_PROPERTY))
    else {
        return Ok(());
    };
    let update: Map<String, Value> = [(
        MAINTENANCE_WINDOW_UPDATE_MEMBER.to_string(),
        start.clone(),
    )]
    .into_iter()
    .collect();
    let request: Map<String, Value> = [
        (
            APPLICATION_NAME_MEMBER.to_string(),
            Value::String(application_name.to_string()),
        ),
        (MAINTENANCE_UPDATE_MEMBER.to_string(), Value::Object(update)),
    ]
    .into_iter()
    .collect();
    call_kinesisanalyticsv2(
        ctx,
        region,
        UPDATE_APPLICATION_MAINTENANCE_CONFIGURATION,
        &Value::Object(request),
    )
    .await
    .map(|_| ())
}

/// One declared configuration document as the `*Update` structure of its own level spells it:
/// every member it states, under the name that structure carries it by, with the value the
/// declaration stated.
///
/// `None` for a document stating a member the level's row does not name — a member whose update
/// addresses an element by an identifier the owning service minted — which is what makes such a
/// change reported as not applied rather than submitted without it.
///
/// The recursion is bounded by [`UPDATE_STRUCTURES`] rather than by the document: a level is
/// entered only where a row names a nested structure, and that catalogue's nesting is finite and
/// acyclic, so a declaration nested arbitrarily deep by its author cannot drive it.
fn as_configuration_update(document: &Value, configuration: &str) -> Option<Value> {
    let Some(stated) = document.as_object() else {
        return Some(document.clone());
    };
    let row = UPDATE_STRUCTURES
        .iter()
        .find(|row| row.configuration == configuration)?;
    let mut update = Map::new();
    for (member, value) in stated {
        let carried = row
            .members
            .iter()
            .find(|carried| carried.stated == member.as_str())?;
        let rewritten = match carried.nested.is_empty() {
            true => value.clone(),
            false => as_configuration_update(value, carried.nested)?,
        };
        update.insert(carried.update.to_string(), rewritten);
    }
    Some(Value::Object(update))
}

/// The ARN that service minted for one resource, read off its own report of it. `None` for a
/// resource it no longer holds, or one it reports without an ARN.
async fn reported_arn(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<String>, Refusal> {
    let (record, member) = match kind {
        Resource::Application => (
            read_application(ctx, region, physical_resource_id).await?,
            APPLICATION_ARN_MEMBER,
        ),
        Resource::Snapshot => (
            read_snapshot(ctx, region, physical_resource_id).await?,
            SNAPSHOT_ARN_MEMBER,
        ),
    };
    Ok(record
        .as_ref()
        .and_then(|record| reported_text(record, member))
        .filter(|arn| !arn.is_empty()))
}

/// The `ApplicationDetail` that service holds under `name`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message, which carries the
/// request's own name).
async fn read_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<Option<Value>, Refusal> {
    let request: Map<String, Value> = [(
        APPLICATION_NAME_MEMBER.to_string(),
        Value::String(name.to_string()),
    )]
    .into_iter()
    .collect();
    match call_kinesisanalyticsv2(
        ctx,
        region,
        DESCRIBE_APPLICATION,
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => Ok(answered.get(APPLICATION_DETAIL_MEMBER).cloned()),
        Err(refusal) if refusal.code == KINESISANALYTICSV2_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `SnapshotInfoDetails` it holds under `name`, read the same way.
async fn read_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<Option<Value>, Refusal> {
    let request: Map<String, Value> = [(
        SNAPSHOT_NAME_MEMBER.to_string(),
        Value::String(name.to_string()),
    )]
    .into_iter()
    .collect();
    match call_kinesisanalyticsv2(ctx, region, DESCRIBE_SNAPSHOT, &Value::Object(request)).await {
        Ok(answered) => Ok(answered.get(SNAPSHOT_DETAILS_MEMBER).cloned()),
        Err(refusal) if refusal.code == KINESISANALYTICSV2_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The tags one `ListTagsForResource` answer reports, as the ordered pairs the reconciliation
/// compares: that service answers them as the `[{Key, Value}]` list its own `Tags` shape is.
fn reported_tags(answered: &Value) -> Vec<(String, String)> {
    answered
        .get(TAGS_MEMBER)
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get(UPPER_CASED_TAG.0).and_then(scalar_text)?;
                    if key.is_empty() {
                        return None;
                    }
                    Some((
                        key,
                        tag.get(UPPER_CASED_TAG.1)
                            .and_then(scalar_text)
                            .unwrap_or_default(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One call of Managed Service for Apache Flink over the `awsJson1_1` wire its model declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it — and
/// so the API VERSION the target names is the one this emulator serves, two versions of this
/// API sharing one signing name and one endpoint.
async fn call_kinesisanalyticsv2(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        KINESISANALYTICSV2_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{KINESISANALYTICSV2_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        as_configuration_update, modelled_configuration_member, reported_without, Resource,
        UPDATE_STRUCTURES,
    };
    use crate::state::provisioning::ModelledScalar;

    /// Every member of a configuration structure is submitted at the member its own `*Update`
    /// sibling spells it with, at every depth the document nests it — and a member no row names
    /// is one the update cannot carry at all.
    ///
    /// The rows differ along what the rule generalises over: the depth the member sits at (the
    /// top level, two levels down, four), whether the member's own value is itself rewritten,
    /// whether the update RENAMES it at all (`EnvironmentProperties`' `PropertyGroups` does not),
    /// and the two members whose update addresses an element by an identifier the owning service
    /// minted.
    #[test]
    fn a_configuration_member_is_submitted_at_its_own_update_member() {
        let rows: &[(&str, serde_json::Value, Option<serde_json::Value>)] = &[
            (
                "the system-rollback flag, one level down",
                json!({"ApplicationSystemRollbackConfiguration": {"RollbackEnabled": false}}),
                Some(json!({
                    "ApplicationSystemRollbackConfigurationUpdate": {
                        "RollbackEnabledUpdate": false
                    }
                })),
            ),
            (
                "the snapshot configuration, both of its members",
                json!({
                    "ApplicationSnapshotConfiguration": {
                        "SnapshotsEnabled": true,
                        "SnapshotMode": "ENHANCED_SNAPSHOTS",
                    }
                }),
                Some(json!({
                    "ApplicationSnapshotConfigurationUpdate": {
                        "SnapshotsEnabledUpdate": true,
                        "SnapshotModeUpdate": "ENHANCED_SNAPSHOTS",
                    }
                })),
            ),
            (
                "the Amazon S3 code location, three levels down",
                json!({
                    "ApplicationCodeConfiguration": {
                        "CodeContentType": "ZIPFILE",
                        "CodeContent": {
                            "S3ContentLocation": {
                                "BucketARN": "arn:aws:s3:::code",
                                "FileKey": "app.zip",
                            }
                        },
                    }
                }),
                Some(json!({
                    "ApplicationCodeConfigurationUpdate": {
                        "CodeContentTypeUpdate": "ZIPFILE",
                        "CodeContentUpdate": {
                            "S3ContentLocationUpdate": {
                                "BucketARNUpdate": "arn:aws:s3:::code",
                                "FileKeyUpdate": "app.zip",
                            }
                        },
                    }
                })),
            ),
            (
                "the checkpointing and parallelism configuration, two levels down",
                json!({
                    "FlinkApplicationConfiguration": {
                        "CheckpointConfiguration": {
                            "ConfigurationType": "CUSTOM",
                            "CheckpointingEnabled": true,
                            "CheckpointInterval": 60000,
                        },
                        "ParallelismConfiguration": {
                            "ConfigurationType": "CUSTOM",
                            "Parallelism": 2,
                            "AutoScalingEnabled": false,
                        },
                    }
                }),
                Some(json!({
                    "FlinkApplicationConfigurationUpdate": {
                        "CheckpointConfigurationUpdate": {
                            "ConfigurationTypeUpdate": "CUSTOM",
                            "CheckpointingEnabledUpdate": true,
                            "CheckpointIntervalUpdate": 60000,
                        },
                        "ParallelismConfigurationUpdate": {
                            "ConfigurationTypeUpdate": "CUSTOM",
                            "ParallelismUpdate": 2,
                            "AutoScalingEnabledUpdate": false,
                        },
                    }
                })),
            ),
            (
                "the execution properties, whose own member the update does NOT rename",
                json!({
                    "EnvironmentProperties": {
                        "PropertyGroups": [
                            {"PropertyGroupId": "kinesis", "PropertyMap": {"region": "us-east-1"}}
                        ]
                    }
                }),
                Some(json!({
                    "EnvironmentPropertyUpdates": {
                        "PropertyGroups": [
                            {"PropertyGroupId": "kinesis", "PropertyMap": {"region": "us-east-1"}}
                        ]
                    }
                })),
            ),
            (
                "a Studio notebook's Glue catalog, four levels down",
                json!({
                    "ZeppelinApplicationConfiguration": {
                        "CatalogConfiguration": {
                            "GlueDataCatalogConfiguration": {
                                "DatabaseARN": "arn:aws:glue:us-east-1:000000000000:database/notes"
                            }
                        },
                        "MonitoringConfiguration": {"LogLevel": "INFO"},
                    }
                }),
                Some(json!({
                    "ZeppelinApplicationConfigurationUpdate": {
                        "CatalogConfigurationUpdate": {
                            "GlueDataCatalogConfigurationUpdate": {
                                "DatabaseARNUpdate":
                                    "arn:aws:glue:us-east-1:000000000000:database/notes"
                            }
                        },
                        "MonitoringConfigurationUpdate": {"LogLevelUpdate": "INFO"},
                    }
                })),
            ),
            (
                "a VPC configuration, whose update addresses one by the id that service minted",
                json!({"VpcConfigurations": [{"SubnetIds": ["subnet-1"]}]}),
                None,
            ),
            (
                "a SQL application's inputs, addressed by the ids that service minted",
                json!({"SqlApplicationConfiguration": {"Inputs": []}}),
                None,
            ),
        ];

        for (case, declared, expected) in rows {
            let submitted = as_configuration_update(declared, "ApplicationConfiguration");
            assert_eq!(
                &submitted, expected,
                "case {case:?}: expected the update document {expected:?}, got {submitted:?}"
            );
        }
    }

    /// Every nested structure a row names is itself a row, so the walk never reaches a level it
    /// has no spelling for — and no row renames a member onto a name another member of the same
    /// level already takes.
    #[test]
    fn every_nested_update_structure_is_catalogued() {
        for row in UPDATE_STRUCTURES {
            let mut taken: Vec<&str> = Vec::new();
            for member in row.members {
                assert!(
                    member.nested.is_empty()
                        || UPDATE_STRUCTURES
                            .iter()
                            .any(|nested| nested.configuration == member.nested),
                    "case {:?}: expected the nested structure {:?} of member {:?} to be \
                     catalogued, it is not",
                    row.configuration,
                    member.nested,
                    member.stated
                );
                assert!(
                    !taken.contains(&member.update),
                    "case {:?}: expected the update member {:?} to be taken once, it is taken \
                     twice",
                    row.configuration,
                    member.update
                );
                taken.push(member.update);
            }
        }
    }

    /// A value a template states as TEXT reaches the owning API as the type that member is
    /// modelled as, in the configuration spelling and in the `*Update` one alike — and a member
    /// whose keys are the application author's own is text throughout.
    #[test]
    fn a_configuration_member_is_read_as_the_type_the_model_gives_it() {
        let rows: &[(&str, ModelledScalar)] = &[
            ("RollbackEnabled", ModelledScalar::Boolean),
            ("RollbackEnabledUpdate", ModelledScalar::Boolean),
            ("SnapshotsEnabled", ModelledScalar::Boolean),
            ("CheckpointingEnabledUpdate", ModelledScalar::Boolean),
            ("AutoScalingEnabled", ModelledScalar::Boolean),
            ("CheckpointInterval", ModelledScalar::Number),
            ("MinPauseBetweenCheckpointsUpdate", ModelledScalar::Number),
            ("Parallelism", ModelledScalar::Number),
            ("ParallelismPerKPUUpdate", ModelledScalar::Number),
            ("PropertyMap", ModelledScalar::TextThroughout),
            ("SnapshotMode", ModelledScalar::AsWritten),
            ("RuntimeEnvironment", ModelledScalar::AsWritten),
            ("BucketARN", ModelledScalar::AsWritten),
        ];
        for (member, expected) in rows {
            let read = modelled_configuration_member(member);
            assert_eq!(
                read, *expected,
                "case {member:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// A resource the owning service reports without the value every call on it takes is
    /// reported as the resource it is, by the noun and the member the call needs — so a
    /// teardown that cannot address the resource says which value is missing from which.
    #[test]
    fn a_resource_reported_without_its_handle_is_named_by_what_it_is() {
        let rows: &[(Resource, &str, &str, &str)] = &[
            (
                Resource::Application,
                "sim2real-app",
                "CreateTimestamp",
                "the Managed Service for Apache Flink control plane reports the application \
                 sim2real-app without a CreateTimestamp",
            ),
            (
                Resource::Snapshot,
                "sim2real-snap",
                "SnapshotCreationTimestamp",
                "the Managed Service for Apache Flink control plane reports the enhanced \
                 snapshot sim2real-snap without a SnapshotCreationTimestamp",
            ),
        ];
        for (kind, physical_resource_id, member, expected) in rows {
            let refusal = reported_without(*kind, physical_resource_id, member);
            assert_eq!(
                refusal.message, *expected,
                "case {kind:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
        }
    }
}
