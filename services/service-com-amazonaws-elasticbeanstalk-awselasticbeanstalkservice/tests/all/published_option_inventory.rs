// SPDX-License-Identifier: CC0-1.0

//! The options an Elastic Beanstalk platform version SUPPLIES rather than
//! publishes, as a read of a configuration set reports them, driven end to end
//! over this service's awsQuery surface.
//!
//! What this file adds that `all/resolved_option_inventory_and_provenance.rs`
//! cannot: that suite's rows are checked against the catalogue
//! `DescribeConfigurationOptions` publishes, so every row of it is an option that
//! operation DESCRIBES. The options below are described by nothing — the platform
//! version supplies them to the environment it provisions instead of publishing a
//! `ConfigurationOptionDescription` for them (no default, no change severity, no
//! value set) — so they can only be read where they are reported, which is the
//! configuration set itself.
//!
//! RULE under test: a configuration set carries every option the platform version
//! SUPPLIES as well as every option it publishes, and each supplied option is
//! attributed to the SERVICE — it is the service that puts it in the set and
//! fills whatever value stands behind it — at the value the service derives for
//! the environment it provisions, or at no value where the service derives none.
//! A request that WRITES one of them holds it: it is then reported at the value
//! the request sent and owed to the layer that wrote it.
//!
//! So a client reading a configuration back finds the parameters of the stack its
//! environment runs on and the flag saying whether a database is coupled to it,
//! can tell them from the options it is free to configure, and sees a value it
//! wrote where it wrote one.
//!
//! RECORDED BEHAVIOUR, not modelled: neither the membership of these namespaces
//! nor `OptionSettingDetails`/`OptionSource` is in the Smithy model
//! (`ConfigurationSettingsDescription.OptionSettings` is a
//! `ConfigurationOptionSettingsList` of `ConfigurationOptionSetting
//! {ResourceName, Namespace, OptionName, Value}`), so both come from the
//! `DescribeConfigurationSettings` answers in this project's recorded corpus.
//!
//! The rows are the two kinds of supplied option: one the service DERIVES a value
//! for (the port an environment's instances serve on) and one it derives none for
//! (whether the environment has a database coupled to it), each asserted for BOTH
//! kinds of configuration set — a saved template and a running environment's
//! configuration — since what supplies them is the platform version, not the set.
//!
//! The HTTP harness (`Emulator`) is `all/lifecycle.rs`'s, the option encoders are
//! `all/configuration_templates.rs`'s, the create-then-read of a set of either
//! kind is `all/option_setting_resource_binding.rs`'s (`SetKind`,
//! `configuration_set`) and the readers of the two reported lists are
//! `all/effective_configuration_option_set.rs`'s, so nothing here reaches into
//! the store and no second copy of any of them can drift.

use crate::configuration_templates::{bound_resource, created};
use crate::effective_configuration_option_set::{
    reported_details, reported_settings, ReportedSource,
};
use crate::lifecycle::Emulator;
use crate::option_setting_resource_binding::{configuration_set, SetKind};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration set below belongs to.
const APPLICATION: &str = "supplied-option-app";

/// The namespace holding the parameters Elastic Beanstalk fills into the stack it
/// builds for an environment.
const TEMPLATE_PARAMETER: &str = "aws:cloudformation:template:parameter";

/// The namespace of the database instance an environment can have COUPLED to it.
const DB_INSTANCE: &str = "aws:rds:dbinstance";

/// The port an environment's instances serve the requests its load balancer
/// forwards to them on — the documented default instance port of the published
/// option reference's load-balancer listener (`aws:elb:listener` /
/// `InstancePort`), which is what the service fills the stack parameter of the
/// same name with.
const DOCUMENTED_INSTANCE_PORT: &str = "80";

/// One supplied option: where it lives, and the value the service derives for it
/// — `None` for one the service derives none for, which is then reported with no
/// `Value` at all.
struct SuppliedOption {
    case: &'static str,
    namespace: &'static str,
    option_name: &'static str,
    derived: Option<&'static str>,
}

/// The rows: one supplied option of each kind.
const SUPPLIED: &[SuppliedOption] = &[
    SuppliedOption {
        case: "a parameter of the stack the service builds, which it fills",
        namespace: TEMPLATE_PARAMETER,
        option_name: "InstancePort",
        derived: Some(DOCUMENTED_INSTANCE_PORT),
    },
    SuppliedOption {
        case: "the flag saying whether the environment has a coupled database",
        namespace: DB_INSTANCE,
        option_name: "HasCoupledDatabase",
        derived: None,
    },
];

/// The two kinds of configuration set, with the name each is created under.
const SETS: &[(SetKind, &str)] = &[
    (SetKind::Template, "supplied-template"),
    (SetKind::Environment, "supplied-env"),
];

#[tokio::test]
async fn a_read_carries_every_supplied_option_attributed_to_the_service() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for (kind, name) in SETS.iter().copied() {
        let set = configuration_set(&emulator, APPLICATION, kind, name, &[], name).await;
        let reported = reported_settings(&set);
        let details = reported_details(&set);

        for SuppliedOption {
            case,
            namespace,
            option_name,
            derived,
        } in SUPPLIED
        {
            // The option is in the set at all: the platform version supplies it,
            // so it is there whether or not a value stands behind it. The
            // resource it is reported on is the service's own answer
            // (`bound_resource`), so this suite restates no binding.
            let key = (
                (*namespace).to_string(),
                (*option_name).to_string(),
                bound_resource(namespace, option_name, kind.stack()),
            );
            let in_force = reported.get(&key).cloned().unwrap_or_else(|| {
                panic!(
                    "case {case:?} in {name:?}: expected {namespace}/{option_name} in the \
                     resolved set, got {}",
                    set.body
                )
            });
            assert_eq!(
                in_force.as_deref(),
                *derived,
                "case {case:?} in {name:?}: expected {derived:?} in force, got {in_force:?}"
            );

            // And the detail about it names the service: it is the layer that put
            // the option in the set and fills what stands behind it.
            let reported_source = details
                .iter()
                .find(|(detail_key, _)| *detail_key == key)
                .map(|(_, source)| source.clone());
            let expected_source = ReportedSource::Named(
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
            );
            assert_eq!(
                reported_source,
                Some(expected_source.clone()),
                "case {case:?} in {name:?}: expected {namespace}/{option_name} owed to \
                 {expected_source:?}, got {reported_source:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_supplied_option_a_request_writes_is_held_at_the_value_it_sent() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // A namespace the catalogue describes no option of states no option NAMES
    // either, so a configuration may write the supplied flag itself — and then
    // holds it.
    let written: &[(&str, &str, &str, &str)] =
        &[(DB_INSTANCE, "HasCoupledDatabase", "true", "")];
    for (kind, name) in [
        (SetKind::Template, "written-supplied-template"),
        (SetKind::Environment, "written-supplied-env"),
    ] {
        let set = configuration_set(&emulator, APPLICATION, kind, name, written, name).await;
        let reported = reported_settings(&set);
        let details = reported_details(&set);
        for (namespace, option_name, value, _) in written {
            let case = format!("{namespace} / {option_name} in {name:?}");
            let key = (
                (*namespace).to_string(),
                (*option_name).to_string(),
                bound_resource(namespace, option_name, kind.stack()),
            );
            let in_force = reported.get(&key).cloned().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the written option reported, got {}",
                    set.body
                )
            });
            assert_eq!(
                in_force.as_deref(),
                Some(*value),
                "case {case:?}: expected the written {value:?} in force, got {in_force:?}"
            );
            // A setting the configuration itself holds is owed to the layer that
            // wrote it: the saved configuration, identified by its own name, or
            // the API that wrote it onto the running environment.
            let expected_source = match kind {
                SetKind::Template => ReportedSource::Named(
                    name.to_string(),
                    eb::state::OPTION_SOURCE_SAVED_CONFIG.to_string(),
                ),
                SetKind::Environment => ReportedSource::Named(
                    eb::state::OPTION_SOURCE_API.to_string(),
                    eb::state::OPTION_SOURCE_API.to_string(),
                ),
            };
            let reported_source = details
                .iter()
                .find(|(detail_key, _)| *detail_key == key)
                .map(|(_, source)| source.clone());
            assert_eq!(
                reported_source,
                Some(expected_source.clone()),
                "case {case:?}: expected the written option owed to {expected_source:?}, got \
                 {reported_source:?}"
            );
        }
    }
}
