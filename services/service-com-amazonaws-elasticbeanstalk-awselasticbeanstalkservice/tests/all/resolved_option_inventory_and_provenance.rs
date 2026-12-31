// SPDX-License-Identifier: CC0-1.0

//! The INVENTORY a read of a configuration set reports, and what each member of
//! it is attributed to, driven end to end over this service's awsQuery surface.
//!
//! RULE under test, one rule in three halves:
//!
//! * the inventory is the platform version's published option inventory: every
//!   option Elastic Beanstalk's configuration-option reference defines in a
//!   namespace that version describes is in the set — including the options this
//!   emulator honours no behaviour for, such as the certificate the classic load
//!   balancer presents on its secure listener;
//! * each member is reported on the stack resource that option CONFIGURES, which
//!   its namespace decides where the whole namespace configures one resource and
//!   the option itself decides where it does not: an option that configures the
//!   LAUNCH of the environment's instances is set on the resource they are
//!   launched from, whichever namespace it is written in, while its siblings are
//!   set on the resource they configure or on none;
//! * `OptionSource` names the SERVICE exactly where the service is what puts the
//!   value in force — a default the platform version publishes, a parameter it
//!   fills, or a resource the service itself provisions for the environment —
//!   and names nothing where no layer has put a value behind the option, which
//!   is every option the reference publishes no default for and leaves to a
//!   resource of the caller's own.
//!
//! So a client reading a configuration set finds every option the stack exposes,
//! can address a resource-scoped one, and can tell what the service defaulted
//! from what is simply unset.
//!
//! RECORDED BEHAVIOUR, not modelled: `OptionSettingDetails` and `OptionSource`
//! are not in the Smithy model, and WHICH resource an option binds to is not
//! modelled either — both come from the `DescribeConfigurationSettings` answers
//! in this project's recorded corpus, which report the instance-launch options
//! and the launch-time public-address option on the resource the instances are
//! launched from, the balancer's own options on the balancer, the balancer's
//! security groups as the service's and the instance profile as owed to no
//! layer. The option names and which of them the reference defaults are that
//! published reference's; the rows restate them here because the catalogue is
//! what the emulator publishes, and every row is checked against that catalogue
//! so a row naming an option no platform version defines fails rather than
//! passing unnoticed.
//!
//! The rows span what the rule generalises over: a binding decided by the
//! namespace, one decided by the option against its namespace, and no binding at
//! all; an option with a published default, one without, one without that the
//! service resolves anyway, and one without that names a resource the ACCOUNT
//! supplies; and both kinds of configuration set — a saved template and a running
//! environment's configuration — because the inventory and the attribution belong
//! to the OPTION, not to the set that was read.
//!
//! The HTTP harness (`Emulator`, `Answer`) is `all/lifecycle.rs`'s, the option
//! encoders and the settings reader are `all/configuration_templates.rs`'s, the
//! detail reader is `all/effective_configuration_option_set.rs`'s, the catalogue
//! reader is `all/configuration_options.rs`'s and the two kinds of configuration
//! set are created and read through
//! `all/option_setting_resource_binding.rs`'s `SetKind`/`configuration_set`, so
//! nothing here reaches into the store and no second copy of any of them can
//! drift.

use crate::configuration_options::reported_options as option_descriptions;
use crate::configuration_templates::{created, reported_options as reported_settings};
use crate::effective_configuration_option_set::{reported_details, ReportedSource};
use crate::lifecycle::{Answer, Emulator};
use crate::option_setting_resource_binding::{configuration_set, SetKind};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration set below belongs to.
const APPLICATION: &str = "option-inventory-app";

/// The namespace of the network an environment runs in, which holds both an
/// option of the LAUNCH and options of other resources of the stack.
const VPC: &str = "aws:ec2:vpc";
/// The instance-launch namespace, whose every option configures the resource the
/// instances are launched from.
const LAUNCH: &str = "aws:autoscaling:launchconfiguration";
/// The classic load balancer's own namespace.
const BALANCER_OPTIONS: &str = "aws:elb:loadbalancer";
/// The namespace of the instance types and purchasing the Auto Scaling group
/// launches with, which holds options the reference defines and this emulator
/// grounds no behaviour for.
const INSTANCES: &str = "aws:ec2:instances";
/// The environment's own namespace, which holds the role the SERVICE assumes for
/// it — one the account supplies.
const ENVIRONMENT_OPTIONS: &str = "aws:elasticbeanstalk:environment";
/// The namespace of the options about the APPLICATION an environment runs.
const APPLICATION_OPTIONS: &str = "aws:elasticbeanstalk:application";
/// The namespace of the health system an environment runs and how the agent on
/// its instances reports.
const HEALTH_REPORTING: &str = "aws:elasticbeanstalk:healthreporting:system";
/// The namespace of the MANAGED platform updates an environment takes: the
/// window they run in, which a caller chooses, and the role the service runs
/// them under, which the service itself holds.
const MANAGED_ACTIONS: &str = "aws:elasticbeanstalk:managedactions";

/// The logical ids Elastic Beanstalk's environment stack gives the resources the
/// rows name: the two an environment's instances are launched from (a saved
/// configuration provisions nothing, so its instance-launch options name the
/// launch configuration the namespace is named for), the security group the
/// service creates in the VPC, and the load balancer.
const LAUNCH_CONFIGURATION: &str = "AWSEBAutoScalingLaunchConfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const LAUNCH_TEMPLATE: &str = "AWSEBEC2LaunchTemplate";
/// See [`LAUNCH_CONFIGURATION`].
const SECURITY_GROUP: &str = "AWSEBSecurityGroup";
/// See [`LAUNCH_CONFIGURATION`].
const BALANCER: &str = "AWSEBLoadBalancer";

/// One row: an option of the published reference, the resource it is reported on
/// in a saved configuration and in a provisioned environment's configuration
/// (the empty string for an option set on no single resource of that stack),
/// whether the reference publishes a `DefaultValue` for it, and whether the
/// SERVICE resolves its value for the environment it provisions although no
/// default is published.
struct InventoryRow {
    namespace: &'static str,
    option_name: &'static str,
    saved_configuration_resource: &'static str,
    environment_resource: &'static str,
    defaulted: bool,
    resolved_by_the_service: bool,
}

/// The rows, each a different point in the rule's three halves. The
/// instance-profile and certificate rows are the ones the recorded answers
/// report with no source at all; the balancer's security groups are the ones
/// they report as the service's.
const INVENTORY: &[InventoryRow] = &[
    // Decided by the OPTION against its namespace: whether a launched instance
    // gets a public address configures the launch, so it is reported where the
    // instance-launch options are.
    InventoryRow {
        namespace: VPC,
        option_name: "AssociatePublicIpAddress",
        saved_configuration_resource: LAUNCH_CONFIGURATION,
        environment_resource: LAUNCH_TEMPLATE,
        defaulted: false,
        resolved_by_the_service: false,
    },
    // Its siblings: one set on the security group the service creates in the
    // VPC, one on the group the instances are launched into, and one that
    // configures the environment as a whole.
    InventoryRow {
        namespace: VPC,
        option_name: "VPCId",
        saved_configuration_resource: SECURITY_GROUP,
        environment_resource: SECURITY_GROUP,
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: VPC,
        option_name: "ELBScheme",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: true,
        resolved_by_the_service: false,
    },
    // Decided by the NAMESPACE: the profile the instances are launched with,
    // which the reference publishes no default for — a configuration that names
    // none associates none — and the image they boot, which the service picks
    // per platform version and region.
    InventoryRow {
        namespace: LAUNCH,
        option_name: "IamInstanceProfile",
        saved_configuration_resource: LAUNCH_CONFIGURATION,
        environment_resource: LAUNCH_TEMPLATE,
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: LAUNCH,
        option_name: "ImageId",
        saved_configuration_resource: LAUNCH_CONFIGURATION,
        environment_resource: LAUNCH_TEMPLATE,
        defaulted: false,
        resolved_by_the_service: true,
    },
    // The balancer's own: the certificate it presents on its secure listener
    // (no default, owed to no layer), the groups it is reached through (no
    // default, and the service's own resources) and a switch the reference
    // defaults.
    InventoryRow {
        namespace: BALANCER_OPTIONS,
        option_name: "SSLCertificateId",
        saved_configuration_resource: BALANCER,
        environment_resource: BALANCER,
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: BALANCER_OPTIONS,
        option_name: "SecurityGroups",
        saved_configuration_resource: BALANCER,
        environment_resource: BALANCER,
        defaulted: false,
        resolved_by_the_service: true,
    },
    InventoryRow {
        namespace: BALANCER_OPTIONS,
        option_name: "CrossZone",
        saved_configuration_resource: BALANCER,
        environment_resource: BALANCER,
        defaulted: true,
        resolved_by_the_service: false,
    },
    // Bound to no resource of the stack at all, and the three ways an option
    // the reference publishes NO default for is attributed: the purchasing
    // strategy and the role the ACCOUNT supplies are owed to no layer, while
    // the check the service's own balancer makes on an instance and the
    // authorization of the health agent it runs on them are the service's — it
    // creates the balancer and runs the agent, so it is the layer behind them
    // whatever value stands there.
    InventoryRow {
        namespace: INSTANCES,
        option_name: "SpotAllocationStrategy",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: ENVIRONMENT_OPTIONS,
        option_name: "ServiceRole",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: APPLICATION_OPTIONS,
        option_name: "Application Healthcheck URL",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: true,
    },
    InventoryRow {
        namespace: HEALTH_REPORTING,
        option_name: "EnhancedHealthAuthEnabled",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: true,
    },
    // The DOCUMENT that agent reports against is the service's for the same
    // reason: the service generates it for the agent it runs, so it is the layer
    // behind the option whether or not a value stands there yet.
    InventoryRow {
        namespace: HEALTH_REPORTING,
        option_name: "ConfigDocument",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: true,
    },
    // The role an environment's MANAGED platform updates run under is the
    // service-linked one the service itself assumes, so it is the service's as
    // well — while the window those updates run in is a caller's to choose, and
    // is owed to no layer until one does.
    InventoryRow {
        namespace: MANAGED_ACTIONS,
        option_name: "ServiceRoleForManagedUpdates",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: true,
    },
    InventoryRow {
        namespace: MANAGED_ACTIONS,
        option_name: "PreferredStartTime",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: false,
    },
    // The Spot purchase: the On-Demand BASE is the capacity the group the
    // service provisions runs whatever Spot capacity a configuration asks for
    // beyond it, so it is the service's; whether that group buys Spot capacity
    // at all, and what it pays for it, only a configuration says — the reference
    // publishes no value the platform version puts in force for either, so both
    // are in the set at no value and owed to no layer.
    InventoryRow {
        namespace: INSTANCES,
        option_name: "SpotFleetOnDemandBase",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: true,
    },
    InventoryRow {
        namespace: INSTANCES,
        option_name: "EnableSpot",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: false,
    },
    InventoryRow {
        namespace: INSTANCES,
        option_name: "SpotMaxPrice",
        saved_configuration_resource: "",
        environment_resource: "",
        defaulted: false,
        resolved_by_the_service: false,
    },
];

/// Which column of [`INVENTORY`] a set of the kind `kind` is read against: a
/// saved configuration provisions nothing, so its instance-launch options name
/// the launch configuration their namespace is named for, while a provisioned
/// environment's name the launch template its instances really come from.
fn resource_of(kind: SetKind, row: &InventoryRow) -> &'static str {
    match kind {
        SetKind::Template => row.saved_configuration_resource,
        SetKind::Environment => row.environment_resource,
    }
}

/// RULE: every option the published reference defines is in the inventory a read
/// reports, on the stack resource it configures, with a value in force exactly
/// where a default is published and a source naming the service exactly where
/// the service put that value there.
#[tokio::test]
async fn the_reported_inventory_carries_every_published_option_bound_and_attributed() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let sets = [
        (SetKind::Template, "inventory-template", "a saved template"),
        (
            SetKind::Environment,
            "inventory-env",
            "a running environment's configuration",
        ),
    ];
    let mut read_sets: Vec<(SetKind, &str, Answer)> = Vec::new();
    for (kind, name, case) in sets {
        // Each set writes NOTHING of its own, so every row below is about what
        // the platform version puts in the set rather than about a setting a
        // caller sent.
        let set = configuration_set(&emulator, APPLICATION, kind, name, &[], case).await;
        read_sets.push((kind, case, set));
    }

    // The catalogue each row is checked against, read from the operation that
    // owns it rather than restated here.
    let catalogue = created(
        &emulator,
        "DescribeConfigurationOptions",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", "inventory-template"),
        ],
    )
    .await;
    let published: Vec<(String, String, bool)> = option_descriptions(&catalogue)
        .into_iter()
        .map(|option| (option.namespace, option.name, option.default_value.is_some()))
        .collect();
    assert!(
        published.len() > 1,
        "expected the platform version's published options, got {}",
        catalogue.body
    );

    for (kind, case, set) in &read_sets {
        let settings = reported_settings(set);
        let details = reported_details(set);
        for row in INVENTORY {
            let resource = resource_of(*kind, row);
            // The row names an option this platform version really defines,
            // with the default the catalogue publishes for it.
            let described = published
                .iter()
                .find(|(namespace, name, _)| {
                    (namespace.as_str(), name.as_str()) == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the catalogue to publish {}/{}, got {}",
                        row.namespace, row.option_name, catalogue.body
                    )
                });
            assert_eq!(
                described.2, row.defaulted,
                "case {case:?}: expected {}/{} to carry {} published default, got {described:?}",
                row.namespace,
                row.option_name,
                if row.defaulted { "a" } else { "no" }
            );

            // It is in the inventory the read reports, on the resource it
            // configures, with a value in force only where one is published.
            let reported = settings
                .iter()
                .find(|(namespace, option_name, _, _)| {
                    (namespace.as_str(), option_name.as_str()) == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {}/{} in the reported inventory, got {}",
                        row.namespace, row.option_name, set.body
                    )
                });
            assert_eq!(
                reported.3, resource,
                "case {case:?}: expected {}/{} set on {resource:?}, got {:?}",
                row.namespace, row.option_name, reported.3
            );
            assert_eq!(
                !reported.2.is_empty(),
                row.defaulted,
                "case {case:?}: expected {}/{} in force at {}, got {:?}",
                row.namespace,
                row.option_name,
                if row.defaulted {
                    "the published default"
                } else {
                    "no value"
                },
                reported.2
            );

            // And the detail is about the SAME option, on the same resource,
            // naming the layer behind that value.
            let service = ReportedSource::Named(
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
            );
            let expected_source = if row.defaulted || row.resolved_by_the_service {
                service
            } else {
                ReportedSource::NamesNothing
            };
            let detailed = details
                .iter()
                .find(|((namespace, option_name, _), _)| {
                    (namespace.as_str(), option_name.as_str()) == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a detail for {}/{}, got {}",
                        row.namespace, row.option_name, set.body
                    )
                });
            assert_eq!(
                detailed.0 .2, resource,
                "case {case:?}: expected the detail of {}/{} on {resource:?}, got {:?}",
                row.namespace, row.option_name, detailed.0 .2
            );
            assert_eq!(
                detailed.1, expected_source,
                "case {case:?}: expected {}/{} attributed to {expected_source:?}, got {:?}",
                row.namespace, row.option_name, detailed.1
            );
        }
    }
}

/// RULE, the write half of the inventory: an option the reference defines but
/// this emulator honours no behaviour for still RESOLVES, so a configuration
/// that sets it is accepted and read back at the value it was set to, on the
/// resource that option configures.
#[tokio::test]
async fn an_option_the_inventory_carries_is_accepted_and_read_back() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // One row per half of the binding rule: the certificate the balancer
    // presents (its namespace decides the resource) and the launch-time public
    // address (the option decides it against its namespace).
    let written: &[(&str, &str, &str, &str)] = &[
        (
            BALANCER_OPTIONS,
            "SSLCertificateId",
            "arn:aws:acm:us-west-2:000000000000:certificate/0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9",
            BALANCER,
        ),
        (VPC, "AssociatePublicIpAddress", "true", LAUNCH_CONFIGURATION),
        // And one bound to no resource at all, in a namespace whose other
        // options this emulator does ground behaviour for.
        (INSTANCES, "SpotAllocationStrategy", "capacity-optimized", ""),
    ];

    // Written WITHOUT a `ResourceName` of their own, so the resource the read
    // reports is the option's own binding rather than something the caller sent.
    let sent: Vec<(&str, &str, &str, &str)> = written
        .iter()
        .map(|(namespace, option_name, value, _)| (*namespace, *option_name, *value, ""))
        .collect();
    let set = configuration_set(
        &emulator,
        APPLICATION,
        SetKind::Template,
        "written-inventory",
        &sent,
        "a template that writes them",
    )
    .await;
    let settings = reported_settings(&set);
    let details = reported_details(&set);
    for (namespace, option_name, value, resource) in written {
        let case = format!("{namespace} / {option_name}");
        let reported: Vec<&(String, String, String, String)> = settings
            .iter()
            .filter(|(reported_namespace, reported_name, _, _)| {
                (reported_namespace.as_str(), reported_name.as_str()) == (*namespace, *option_name)
            })
            .collect();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the written option reported once, got {reported:?}"
        );
        assert_eq!(
            (reported[0].2.as_str(), reported[0].3.as_str()),
            (*value, *resource),
            "case {case:?}: expected it in force at {value:?} on {resource:?}, got {:?}",
            reported[0]
        );
        // A setting the saved configuration itself holds is attributed to that
        // saved configuration, whatever the option's own default would be.
        let source = details
            .iter()
            .find(|((reported_namespace, reported_name, _), _)| {
                (reported_namespace.as_str(), reported_name.as_str()) == (*namespace, *option_name)
            })
            .map(|(_, source)| source.clone());
        assert_eq!(
            source,
            Some(ReportedSource::Named(
                "written-inventory".to_string(),
                eb::state::OPTION_SOURCE_SAVED_CONFIG.to_string(),
            )),
            "case {case:?}: expected it attributed to the saved configuration holding it, got \
             {source:?}"
        );
    }
}
