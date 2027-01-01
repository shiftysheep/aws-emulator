// SPDX-License-Identifier: CC0-1.0

//! The `apiextensions.k8s.io/v1` CUSTOM RESOURCE DEFINITIONS of one cluster: the
//! resource types its API server serves beyond the built-in ones, and the ones the
//! controllers a managed capability installs register there.
//!
//! # The rule this module implements
//!
//! Every Kubernetes API server serves the `apiextensions.k8s.io/v1` group and its
//! `customresourcedefinitions` resource, whether or not the cluster holds a single
//! definition: the group is part of the server, not of anything installed in it, so a
//! client resolves the kind against the group's `APIResourceList` and reads an EMPTY
//! `items` list on a cluster that holds none — never "no such resource type". A client
//! that is told the type does not exist fails on DISCOVERY, before it has addressed any
//! object, so every tool that enumerates extension types (the command line, chart
//! installers, reconcilers) stops there rather than at a missing object.
//!
//! What a definition says about itself is what the API server stores from it: the group
//! its objects belong to, the names they are addressed and read by, whether they live in
//! a namespace, and the versions it serves — beside the identity the server minted (the
//! uid, the creation instant and the revision of the write), the `acceptedNames` it
//! settled on, and the `Established`/`NamesAccepted` conditions a client waits on before
//! it applies an object of the type.
//!
//! # Where the definitions of a managed capability come from
//!
//! A capability of type `ACK` runs the AWS Controllers for Kubernetes controllers of the
//! services it has enabled, and a controller registers the custom resources of its own
//! service: the definition of each is named `<plural>.<service>.services.k8s.aws` — the
//! Amazon EKS user guide names `buckets.s3.services.k8s.aws` and
//! `queues.sqs.services.k8s.aws` among them — so the definitions a cluster holds follow
//! from the capability's configuration rather than from anything a caller wrote into the
//! cluster. `AckConfigRequest$disabledServices` is "a list of ACK service names whose
//! controllers are turned off for this capability", so a service it names has no
//! controller running and therefore registers nothing; the rest do. A service the list
//! does not name is enabled, which is why "to keep all services enabled, omit this field
//! or specify an empty list".
//!
//! Taking a service OUT of service does not unregister what it already registered:
//! `AckConfigResponse$disabledServices` states that "existing custom resource
//! definitions remain installed, and resources of a disabled service aren't reconciled
//! until the service is re-enabled" — so turning a service off stops its controller and
//! leaves its definitions, and turning one on registers the definitions it had not
//! registered yet. The install is therefore converged on every read of the cluster from
//! the capability records the control plane already holds
//! ([`installed_ack_crds`]), exactly as the workloads of an installed add-on are
//! ([`super::kubernetes_workloads::managed_workloads`]): it was owed from the instant the
//! capability's software started, whether or not anybody called.

use super::kubernetes_lists::{listed_in, ListRequest};
use super::kubernetes_metadata::ObjectMetadata;
use super::kubernetes_objects::{
    deleted_status_json, manifest_name, new_object_uid, rfc3339_seconds, ApiRefusal,
    ClusterObjects,
};
use super::*;

/// The API group custom resource definitions live in, and the version of it every
/// Kubernetes version Amazon EKS supports serves.
pub const APIEXTENSIONS_API_GROUP: &str = "apiextensions.k8s.io";
/// See [`APIEXTENSIONS_API_GROUP`].
pub const APIEXTENSIONS_GROUP_VERSION: &str = "v1";
/// `<group>/<version>`, the `apiVersion` every object of the group carries.
pub const APIEXTENSIONS_API_VERSION: &str = "apiextensions.k8s.io/v1";

/// The `apiVersion` a discovery document itself carries, which is the core one whatever
/// group it describes.
const DISCOVERY_API_VERSION: &str = "v1";

/// The resource a definition is addressed by, the kind it reports, and the names
/// discovery reports it under.
pub const CUSTOM_RESOURCE_DEFINITIONS_RESOURCE: &str = "customresourcedefinitions";
pub const CUSTOM_RESOURCE_DEFINITION_KIND: &str = "CustomResourceDefinition";
const CUSTOM_RESOURCE_DEFINITION_LIST_KIND: &str = "CustomResourceDefinitionList";
const CUSTOM_RESOURCE_DEFINITION_SINGULAR: &str = "customresourcedefinition";
/// The short names a client addresses the resource by, which is what makes `get crd`
/// resolve to this type rather than to nothing.
const CUSTOM_RESOURCE_DEFINITION_SHORT_NAMES: [&str; 2] = ["crd", "crds"];

/// How the refusal of an invalid definition names the kind: apimachinery qualifies it
/// with the group it belongs to, as it does for every resource outside the core group.
const CUSTOM_RESOURCE_DEFINITION_QUALIFIED_KIND: &str =
    "CustomResourceDefinition.apiextensions.k8s.io";

/// The `scope` values a definition may name: "Namespaced" for objects that live in a
/// namespace and "Cluster" for objects that do not, which are the two
/// `ResourceScope` values the API defines.
pub const RESOURCE_SCOPE_NAMESPACED: &str = "Namespaced";
/// See [`RESOURCE_SCOPE_NAMESPACED`].
pub const RESOURCE_SCOPE_CLUSTER: &str = "Cluster";
/// The two of them, in the order the API's own enumeration lists them.
pub const RESOURCE_SCOPES: [&str; 2] = [RESOURCE_SCOPE_CLUSTER, RESOURCE_SCOPE_NAMESPACED];

/// How many definitions one cluster holds.
///
/// CHOSEN, not published: the Kubernetes API puts no limit on how many definitions a
/// cluster holds, so the store needs a bound of its own. It is far above the definitions
/// every controller of [`ACK_SERVICE_RESOURCES`] registers together, so no capability can
/// be turned away by it, and bounds what a caller creates by hand.
pub const MAX_CUSTOM_RESOURCE_DEFINITIONS_PER_CLUSTER: usize = 512;

/// The suffix of the API group an AWS Controllers for Kubernetes controller registers its
/// service's resources under: a service's group is `<service>.services.k8s.aws`, so one
/// definition of it is named `<plural>.<service>.services.k8s.aws`.
pub const ACK_API_GROUP_SUFFIX: &str = "services.k8s.aws";

/// The version an ACK controller serves its custom resources at.
pub const ACK_RESOURCE_VERSION: &str = "v1alpha1";

/// The custom resources each ACK service controller registers, by the service name the
/// capability's configuration enables and disables it by
/// (`AckConfigRequest$disabledServices` names `s3`, `ec2` and `iam` as such names, and the
/// Amazon EKS user guide's ACK capability page names `buckets.s3.services.k8s.aws` and
/// `queues.sqs.services.k8s.aws` among the definitions they register).
///
/// Each row is one service, and each entry of it the `(plural, kind)` of one resource that
/// service's controller publishes — the plural the resource is addressed by and the kind
/// its objects are read as, as the ACK project publishes them for that controller. Written
/// out here because no API of this service lists them: the capability takes no list of
/// resources, so what a controller registers is a fact about the controller.
pub const ACK_SERVICE_RESOURCES: &[(&str, &[(&str, &str)])] = &[
    ("acm", &[("certificates", "Certificate")]),
    (
        "apigatewayv2",
        &[
            ("apis", "API"),
            ("authorizers", "Authorizer"),
            ("deployments", "Deployment"),
            ("integrations", "Integration"),
            ("routes", "Route"),
            ("stages", "Stage"),
            ("vpclinks", "VPCLink"),
        ],
    ),
    ("cloudwatchlogs", &[("loggroups", "LogGroup")]),
    (
        "dynamodb",
        &[
            ("backups", "Backup"),
            ("globaltables", "GlobalTable"),
            ("tables", "Table"),
        ],
    ),
    (
        "ec2",
        &[
            ("dhcpoptions", "DHCPOptions"),
            ("elasticipaddresses", "ElasticIPAddress"),
            ("instances", "Instance"),
            ("internetgateways", "InternetGateway"),
            ("natgateways", "NATGateway"),
            ("routetables", "RouteTable"),
            ("securitygroups", "SecurityGroup"),
            ("subnets", "Subnet"),
            ("transitgateways", "TransitGateway"),
            ("vpcendpoints", "VPCEndpoint"),
            ("vpcs", "VPC"),
        ],
    ),
    (
        "ecr",
        &[
            ("pullthroughcacherules", "PullThroughCacheRule"),
            ("repositories", "Repository"),
        ],
    ),
    (
        "efs",
        &[
            ("accesspoints", "AccessPoint"),
            ("filesystems", "FileSystem"),
            ("mounttargets", "MountTarget"),
        ],
    ),
    (
        "eks",
        &[
            ("addons", "Addon"),
            ("clusters", "Cluster"),
            ("fargateprofiles", "FargateProfile"),
            ("nodegroups", "Nodegroup"),
        ],
    ),
    (
        "elasticache",
        &[
            ("cacheparametergroups", "CacheParameterGroup"),
            ("cachesubnetgroups", "CacheSubnetGroup"),
            ("replicationgroups", "ReplicationGroup"),
            ("snapshots", "Snapshot"),
            ("usergroups", "UserGroup"),
            ("users", "User"),
        ],
    ),
    (
        "eventbridge",
        &[("eventbuses", "EventBus"), ("rules", "Rule")],
    ),
    (
        "iam",
        &[
            ("groups", "Group"),
            ("instanceprofiles", "InstanceProfile"),
            ("openidconnectproviders", "OpenIDConnectProvider"),
            ("policies", "Policy"),
            ("roles", "Role"),
            ("users", "User"),
        ],
    ),
    ("kinesis", &[("streams", "Stream")]),
    (
        "kms",
        &[("aliases", "Alias"), ("grants", "Grant"), ("keys", "Key")],
    ),
    (
        "lambda",
        &[
            ("aliases", "Alias"),
            ("codesigningconfigs", "CodeSigningConfig"),
            ("eventsourcemappings", "EventSourceMapping"),
            ("functions", "Function"),
            ("functionurlconfigs", "FunctionURLConfig"),
            ("layerversions", "LayerVersion"),
        ],
    ),
    (
        "memorydb",
        &[
            ("acls", "ACL"),
            ("clusters", "Cluster"),
            ("parametergroups", "ParameterGroup"),
            ("snapshots", "Snapshot"),
            ("subnetgroups", "SubnetGroup"),
            ("users", "User"),
        ],
    ),
    ("opensearchservice", &[("domains", "Domain")]),
    (
        "prometheusservice",
        &[
            ("alertmanagerdefinitions", "AlertManagerDefinition"),
            ("rulegroupsnamespaces", "RuleGroupsNamespace"),
            ("workspaces", "Workspace"),
        ],
    ),
    (
        "rds",
        &[
            ("dbclusterparametergroups", "DBClusterParameterGroup"),
            ("dbclusters", "DBCluster"),
            ("dbinstances", "DBInstance"),
            ("dbparametergroups", "DBParameterGroup"),
            ("dbproxies", "DBProxy"),
            ("dbsubnetgroups", "DBSubnetGroup"),
            ("globalclusters", "GlobalCluster"),
        ],
    ),
    ("route53", &[("hostedzones", "HostedZone")]),
    ("s3", &[("buckets", "Bucket")]),
    ("secretsmanager", &[("secrets", "Secret")]),
    (
        "sfn",
        &[("activities", "Activity"), ("statemachines", "StateMachine")],
    ),
    (
        "sns",
        &[
            ("platformapplications", "PlatformApplication"),
            ("platformendpoints", "PlatformEndpoint"),
            ("subscriptions", "Subscription"),
            ("topics", "Topic"),
        ],
    ),
    ("sqs", &[("queues", "Queue")]),
];

/// The API group the controller of `service` registers its resources under.
#[must_use]
pub fn ack_api_group(service: &str) -> String {
    format!("{service}.{ACK_API_GROUP_SUFFIX}")
}

/// One custom resource definition an installed controller registers in a cluster: the
/// group and the resource it defines, and the instant the controller that registers it
/// was applied.
#[derive(Debug, Clone)]
pub struct InstalledDefinition {
    /// The API group the resource belongs to, e.g. the group of one ACK service.
    pub group: String,
    /// The plural the resource is addressed by, which with the group makes the
    /// definition's own name.
    pub plural: &'static str,
    /// The kind its objects are read as.
    pub kind: &'static str,
    /// The instant the controller registering it was applied in the cluster, which is the
    /// instant the definition was created there.
    pub installed_at: SystemTime,
}

impl InstalledDefinition {
    /// The name this definition is held and addressed under: `<plural>.<group>`, which is
    /// the only name a definition of that resource may carry.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{}.{}", self.plural, self.group)
    }
}

/// The names one definition's objects are addressed and read by.
#[derive(Debug, Clone)]
pub struct CustomResourceNames {
    /// `spec.names.plural`: "the plural name of the resource to serve".
    pub plural: String,
    /// `spec.names.singular`: "the singular name of the resource ... defaults to
    /// lowercased kind".
    pub singular: String,
    /// `spec.names.kind`: "the serialized kind of the resource".
    pub kind: String,
    /// `spec.names.listKind`: "the serialized kind of the list for this resource ...
    /// defaults to kind + 'List'".
    pub list_kind: String,
    /// `spec.names.shortNames`: "short names for the resource, exposed in API discovery
    /// documents".
    pub short_names: Vec<String>,
}

impl CustomResourceNames {
    /// The names of the resource `(plural, kind)`, with the two the API server DEFAULTS
    /// filled in the way it defaults them.
    #[must_use]
    pub fn of(plural: &str, kind: &str) -> Self {
        Self {
            plural: plural.to_string(),
            singular: kind.to_ascii_lowercase(),
            kind: kind.to_string(),
            list_kind: format!("{kind}{}", super::kubernetes_lists::COLLECTION_KIND_SUFFIX),
            short_names: Vec::new(),
        }
    }

    /// These names as a client reads them, which is also what the definition's
    /// `status.acceptedNames` reports: the names the server settled on.
    #[must_use]
    pub fn to_json(&self) -> ::serde_json::Value {
        let mut names = ::serde_json::Map::new();
        names.insert("plural".to_string(), ::serde_json::json!(self.plural));
        names.insert("singular".to_string(), ::serde_json::json!(self.singular));
        names.insert("kind".to_string(), ::serde_json::json!(self.kind));
        names.insert("listKind".to_string(), ::serde_json::json!(self.list_kind));
        if !self.short_names.is_empty() {
            names.insert(
                "shortNames".to_string(),
                ::serde_json::json!(self.short_names),
            );
        }
        ::serde_json::Value::Object(names)
    }
}

/// One version a definition serves, as `spec.versions` names it.
#[derive(Debug, Clone)]
pub struct CustomResourceVersion {
    /// `name`: "the version name, e.g. 'v1', 'v2beta1', etc."
    pub name: String,
    /// `served`: "a flag enabling/disabling this version from being served via REST
    /// APIs".
    pub served: bool,
    /// `storage`: "indicates this version should be used when persisting custom
    /// resources"; exactly one version of a definition carries it.
    pub storage: bool,
}

impl CustomResourceVersion {
    /// This version as a client reads it, carrying the structural schema the API server
    /// requires of a `v1` definition and the `status` subresource an object of the type
    /// reports its reconciliation through.
    #[must_use]
    fn to_json(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            "name": self.name,
            "served": self.served,
            "storage": self.storage,
            "subresources": { "status": {} },
            "schema": { "openAPIV3Schema": open_api_v3_schema() },
        })
    }
}

/// The schema a definition's version publishes for its objects: the four members every
/// Kubernetes object carries, with the two a controller owns left open — the API server
/// requires a structural schema of a `v1` definition, and one that preserves the fields it
/// does not enumerate is what a controller publishing its own spec serves.
fn open_api_v3_schema() -> ::serde_json::Value {
    ::serde_json::json!({
        "type": "object",
        "properties": {
            "apiVersion": { "type": "string" },
            "kind": { "type": "string" },
            "metadata": { "type": "object" },
            "spec": { "type": "object", "x-kubernetes-preserve-unknown-fields": true },
            "status": { "type": "object", "x-kubernetes-preserve-unknown-fields": true },
        },
    })
}

/// One CustomResourceDefinition as this cluster's API server holds it.
#[derive(Debug)]
pub struct CustomResourceDefinitionObject {
    pub uid: String,
    pub created_at: SystemTime,
    /// The revision the write that stored this definition was stamped with.
    pub resource_version: u64,
    /// The labels and annotations the manifest carried.
    pub metadata: ObjectMetadata,
    /// `spec.group`: "the API group of the defined custom resource".
    pub group: String,
    /// `spec.names`: how its objects are addressed and read.
    pub names: CustomResourceNames,
    /// `spec.scope`: whether its objects live in a namespace
    /// ([`RESOURCE_SCOPES`]).
    pub scope: String,
    /// `spec.versions`: the versions it serves, in the order it names them.
    pub versions: Vec<CustomResourceVersion>,
}

impl CustomResourceDefinitionObject {
    /// This definition as a client reads it: the spec that was stored, under the metadata
    /// the server minted, with the `status` the API server reports about a definition it
    /// has accepted.
    #[must_use]
    pub fn to_json(&self, name: &str) -> ::serde_json::Value {
        let stored_versions: Vec<&str> = self
            .versions
            .iter()
            .filter(|version| version.storage)
            .map(|version| version.name.as_str())
            .collect();
        ::serde_json::json!({
            "kind": CUSTOM_RESOURCE_DEFINITION_KIND,
            "apiVersion": APIEXTENSIONS_API_VERSION,
            "metadata": self.metadata.render(
                name,
                // A definition belongs to no namespace.
                None,
                &self.uid,
                self.created_at,
                self.resource_version,
            ),
            "spec": {
                "group": self.group,
                "names": self.names.to_json(),
                "scope": self.scope,
                "versions": self
                    .versions
                    .iter()
                    .map(CustomResourceVersion::to_json)
                    .collect::<Vec<::serde_json::Value>>(),
            },
            "status": {
                // The names the server settled on, which are the ones it serves the
                // resource under.
                "acceptedNames": self.names.to_json(),
                // The versions objects of the type are persisted at.
                "storedVersions": stored_versions,
                // The two conditions a client waits on before it applies an object of
                // the type: the names were accepted and the type is being served.
                "conditions": [
                    condition(
                        "NamesAccepted",
                        "NoConflicts",
                        "no conflicts found",
                        self.created_at,
                    ),
                    condition(
                        "Established",
                        "InitialNamesAccepted",
                        "the initial names have been accepted",
                        self.created_at,
                    ),
                ],
            },
        })
    }
}

/// One condition of a definition's status, as the API server reports it.
fn condition(
    condition_type: &str,
    reason: &str,
    message: &str,
    at: SystemTime,
) -> ::serde_json::Value {
    ::serde_json::json!({
        "type": condition_type,
        "status": "True",
        "reason": reason,
        "message": message,
        "lastTransitionTime": rfc3339_seconds(at),
    })
}

impl ClusterObjects {
    /// `POST /apis/apiextensions.k8s.io/v1/customresourcedefinitions`: store the
    /// definition the manifest describes and answer it as the object that was stored.
    pub fn create_custom_resource_definition(
        &mut self,
        manifest: &::serde_json::Value,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let name = manifest_name(manifest, CUSTOM_RESOURCE_DEFINITION_QUALIFIED_KIND)?;
        let spec = manifest.get("spec");
        let group = required_member(&name, spec, "group", "spec.group")?;
        let names = spec.and_then(|spec| spec.get("names"));
        let plural = required_member(&name, names, "plural", "spec.names.plural")?;
        let kind = required_member(&name, names, "kind", "spec.names.kind")?;
        // "the name of the CustomResourceDefinition ... must be in the form
        // `<plural>.<group>`": a definition named anything else addresses no resource.
        if name != format!("{plural}.{group}") {
            return Err(invalid(
                &name,
                "metadata.name",
                &format!("Invalid value: \"{name}\": must be spec.names.plural+\".\"+spec.group"),
            ));
        }
        let mut resource_names = CustomResourceNames::of(&plural, &kind);
        if let Some(singular) = text_member(names, "singular") {
            resource_names.singular = singular;
        }
        if let Some(list_kind) = text_member(names, "listKind") {
            resource_names.list_kind = list_kind;
        }
        resource_names.short_names = string_list(&name, names, "shortNames")?;
        let scope = required_member(&name, spec, "scope", "spec.scope")?;
        if !RESOURCE_SCOPES.contains(&scope.as_str()) {
            let supported = RESOURCE_SCOPES
                .iter()
                .map(|value| format!("\"{value}\""))
                .collect::<Vec<String>>()
                .join(", ");
            return Err(invalid(
                &name,
                "spec.scope",
                &format!("Unsupported value: \"{scope}\": supported values: {supported}"),
            ));
        }
        let versions = served_versions(&name, spec)?;
        let metadata =
            ObjectMetadata::from_manifest(CUSTOM_RESOURCE_DEFINITION_QUALIFIED_KIND, &name, manifest)?;
        if self.custom_resource_definitions.contains_key(&name) {
            return Err(ApiRefusal::already_exists(
                CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
                &name,
            ));
        }
        if self.custom_resource_definitions.len() >= MAX_CUSTOM_RESOURCE_DEFINITIONS_PER_CLUSTER {
            return Err(ApiRefusal::too_many(
                CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
                MAX_CUSTOM_RESOURCE_DEFINITIONS_PER_CLUSTER,
            ));
        }
        let resource_version = self.versions.next();
        self.custom_resource_definitions.insert(
            name.clone(),
            CustomResourceDefinitionObject {
                uid: new_object_uid(),
                created_at: now,
                resource_version,
                metadata,
                group,
                names: resource_names,
                scope,
                versions,
            },
        );
        self.custom_resource_definition_json(&name)
    }

    /// `GET /apis/apiextensions.k8s.io/v1/customresourcedefinitions/{name}`.
    pub fn custom_resource_definition_json(
        &self,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        self.custom_resource_definitions
            .get(name)
            .map(|definition| definition.to_json(name))
            .ok_or_else(|| {
                ApiRefusal::not_found_in(
                    CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
                    Some(APIEXTENSIONS_API_GROUP),
                    name,
                )
            })
    }

    /// `GET /apis/apiextensions.k8s.io/v1/customresourcedefinitions`: the definitions the
    /// cluster holds, as the `CustomResourceDefinitionList` a client reads — one chunk of
    /// it ([`super::kubernetes_lists`]).
    ///
    /// A cluster holding none answers the list with an EMPTY `items`, which is what makes
    /// the resource type resolvable on a cluster nothing has extended.
    #[must_use]
    pub fn custom_resource_definition_list_json(
        &self,
        request: &ListRequest,
    ) -> ::serde_json::Value {
        let names: Vec<String> = self.custom_resource_definitions.keys().cloned().collect();
        listed_in(
            APIEXTENSIONS_API_VERSION,
            CUSTOM_RESOURCE_DEFINITION_LIST_KIND,
            &names,
            request,
            |name| self.custom_resource_definition_json(name).ok(),
        )
    }

    /// `DELETE /apis/apiextensions.k8s.io/v1/customresourcedefinitions/{name}`: give the
    /// definition up, answered with the `Status` a delete is answered with.
    pub fn delete_custom_resource_definition(
        &mut self,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        self.custom_resource_definitions.remove(name).ok_or_else(|| {
            ApiRefusal::not_found_in(
                CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
                Some(APIEXTENSIONS_API_GROUP),
                name,
            )
        })?;
        Ok(deleted_status_json(
            CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
            name,
            Some(APIEXTENSIONS_API_GROUP),
        ))
    }

    /// Register the definitions `installed` controllers own, which is what an installed
    /// controller does as it starts.
    ///
    /// A definition the cluster already holds is LEFT exactly as it stands — a controller
    /// that is restarted re-applies the same definition rather than replacing the object —
    /// and a definition a controller no longer owns is left as well: "existing custom
    /// resource definitions remain installed" when the service that registered them is
    /// turned off ([`installed_ack_crds`]).
    pub fn materialize_installed_definitions(&mut self, installed: &[InstalledDefinition]) {
        for definition in installed {
            let name = definition.name();
            if self.custom_resource_definitions.contains_key(&name) {
                continue;
            }
            let resource_version = self.versions.next();
            self.custom_resource_definitions.insert(
                name,
                CustomResourceDefinitionObject {
                    uid: new_object_uid(),
                    created_at: definition.installed_at,
                    resource_version,
                    metadata: ObjectMetadata::default(),
                    group: definition.group.clone(),
                    names: CustomResourceNames::of(definition.plural, definition.kind),
                    // Every ACK custom resource is namespaced: a controller reconciles
                    // the resources of the namespaces it watches.
                    scope: RESOURCE_SCOPE_NAMESPACED.to_string(),
                    versions: vec![CustomResourceVersion {
                        name: ACK_RESOURCE_VERSION.to_string(),
                        served: true,
                        storage: true,
                    }],
                },
            );
        }
    }
}

/// The definitions the controllers of the cluster `cluster_name`'s managed capabilities
/// have registered at `now`.
///
/// One entry per custom resource of every ACK service whose controller is RUNNING: a
/// capability of type `ACK` whose software is applied in the cluster
/// ([`CapabilityRecord::software_applied_at`]), minus the services its
/// `configuration.ack.disabledServices` turns off — "a list of ACK service names whose
/// controllers are turned off for this capability". A service the list does not name has
/// its controller running, so a capability created with no list at all registers the
/// definitions of every service.
///
/// What a service that is turned off AFTER its controller registered its definitions
/// leaves behind is decided by the caller that applies this
/// ([`ClusterObjects::materialize_installed_definitions`]): the definitions remain
/// installed, as `AckConfigResponse$disabledServices` states, and only the reconciliation
/// of its resources stops.
#[must_use]
pub fn installed_ack_crds(
    store: &ComAmazonawsEksAwswesleyfrontendState,
    region: &str,
    cluster_name: &str,
    now: SystemTime,
) -> Vec<InstalledDefinition> {
    let mut installed = Vec::new();
    for ((capability_region, capability_cluster, _), capability) in &store.capabilities {
        if capability_region != region || capability_cluster != cluster_name {
            continue;
        }
        if capability.r#type != CAPABILITY_TYPE_ACK || !capability.software_applied_at(now) {
            continue;
        }
        let disabled = capability
            .configuration
            .as_ref()
            .and_then(|configuration| configuration.ack.as_ref())
            .and_then(|ack| ack.disabled_services.clone())
            .unwrap_or_default();
        for (service, resources) in ACK_SERVICE_RESOURCES {
            if disabled.iter().any(|named| named == service) {
                continue;
            }
            let group = ack_api_group(service);
            for (plural, kind) in *resources {
                installed.push(InstalledDefinition {
                    group: group.clone(),
                    plural,
                    kind,
                    // The controller was applied when the control plane recorded the
                    // capability, or the change that enabled this service.
                    installed_at: capability.modified_at,
                });
            }
        }
    }
    installed
}

/// The text `member` of `object` holds, and `None` for an object that names none.
fn text_member(object: Option<&::serde_json::Value>, member: &str) -> Option<String> {
    object
        .and_then(|object| object.get(member))
        .and_then(::serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// The text `key` of `object` holds, or the validation `Status` a definition naming none
/// earns: each of these members decides what resource is defined, so a definition without
/// one defines none. `member` is the path the refusal names the member by.
fn required_member(
    name: &str,
    object: Option<&::serde_json::Value>,
    key: &str,
    member: &str,
) -> Result<String, ApiRefusal> {
    text_member(object, key).ok_or_else(|| invalid(name, member, "Required value"))
}

/// The `Status` apimachinery refuses an invalid definition with: the kind qualified by
/// its group, the name, the member at fault and what is wrong with it.
fn invalid(name: &str, member: &str, detail: &str) -> ApiRefusal {
    ApiRefusal::invalid(format!(
        "{CUSTOM_RESOURCE_DEFINITION_QUALIFIED_KIND} \"{name}\" is invalid: {member}: {detail}"
    ))
}

/// The list of strings `member` of `object` holds, and the empty list for one that names
/// none. An entry that is not a string is a value the object cannot hold, so the manifest
/// is refused rather than stored with that entry dropped.
fn string_list(
    name: &str,
    object: Option<&::serde_json::Value>,
    member: &str,
) -> Result<Vec<String>, ApiRefusal> {
    let Some(entries) = object
        .and_then(|object| object.get(member))
        .filter(|entries| !entries.is_null())
    else {
        return Ok(Vec::new());
    };
    let entries = entries.as_array().ok_or_else(|| {
        invalid(
            name,
            &format!("spec.names.{member}"),
            "Invalid value: must be a list of strings",
        )
    })?;
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            entry.as_str().map(str::to_string).ok_or_else(|| {
                invalid(
                    name,
                    &format!("spec.names.{member}[{index}]"),
                    "Invalid value: must be a string",
                )
            })
        })
        .collect()
}

/// The versions `spec.versions` names, held to what the API server requires of them: at
/// least one version, and EXACTLY ONE of them marked as the storage version — a definition
/// naming no storage version persists its objects nowhere.
fn served_versions(
    name: &str,
    spec: Option<&::serde_json::Value>,
) -> Result<Vec<CustomResourceVersion>, ApiRefusal> {
    let declared = spec
        .and_then(|spec| spec.get("versions"))
        .and_then(::serde_json::Value::as_array)
        .filter(|declared| !declared.is_empty())
        .ok_or_else(|| invalid(name, "spec.versions", "Required value"))?;
    let mut versions = Vec::new();
    for (index, declared) in declared.iter().enumerate() {
        let version_name = text_member(Some(declared), "name").ok_or_else(|| {
            invalid(
                name,
                &format!("spec.versions[{index}].name"),
                "Required value",
            )
        })?;
        versions.push(CustomResourceVersion {
            name: version_name,
            served: declared
                .get("served")
                .and_then(::serde_json::Value::as_bool)
                .unwrap_or_default(),
            storage: declared
                .get("storage")
                .and_then(::serde_json::Value::as_bool)
                .unwrap_or_default(),
        });
    }
    if versions.iter().filter(|version| version.storage).count() != 1 {
        return Err(invalid(
            name,
            "spec.versions",
            "Invalid value: must have exactly one version marked as storage version",
        ));
    }
    Ok(versions)
}

/// The `groupVersion`/`version` pair a discovery document names the group's one served
/// version by.
fn group_version() -> ::serde_json::Value {
    ::serde_json::json!({
        "groupVersion": APIEXTENSIONS_API_VERSION,
        "version": APIEXTENSIONS_GROUP_VERSION,
    })
}

/// The `APIGroup` entry of the group in the `APIGroupList` served at `/apis`.
#[must_use]
pub fn api_group_entry() -> ::serde_json::Value {
    ::serde_json::json!({
        "name": APIEXTENSIONS_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIGroup` discovery document of the group, which a client reads before it
/// addresses it.
#[must_use]
pub fn api_group_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIGroup",
        "apiVersion": DISCOVERY_API_VERSION,
        "name": APIEXTENSIONS_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIResourceList` of `apiextensions.k8s.io/v1`: the resource this server serves in
/// the group, the short names a client may address it by and the verbs served on it.
///
/// A client resolves the kind it was asked for against THIS document before it addresses
/// anything — a resource the list does not name is one the client reports the server as
/// not having at all, which is exactly what `get crd` reports when the type is missing —
/// so the list names the resource with the short names that resolve to it and the verbs
/// the routing serves on it.
#[must_use]
pub fn api_resource_list_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": DISCOVERY_API_VERSION,
        "groupVersion": APIEXTENSIONS_API_VERSION,
        "resources": [{
            "name": CUSTOM_RESOURCE_DEFINITIONS_RESOURCE,
            "singularName": CUSTOM_RESOURCE_DEFINITION_SINGULAR,
            "namespaced": false,
            "kind": CUSTOM_RESOURCE_DEFINITION_KIND,
            "verbs": ["create", "delete", "get", "list"],
            "shortNames": CUSTOM_RESOURCE_DEFINITION_SHORT_NAMES,
        }],
    })
}
