// SPDX-License-Identifier: CC0-1.0

//! The SETTINGS `DescribeOptionGroupOptions` publishes for the memcached option.
//!
//! THE RULE: `OptionGroupOption$OptionGroupOptionSettings` is "the option settings that are
//! available (and the default value) for each option in an option group"
//! (`smithy_query(query="shape",shape="OptionGroupOption,OptionGroupOptionSetting")`), so an
//! option reports EVERY setting its published option table defines — not the subset that
//! configures the option's own plugin — each with the default, apply type, allowed-value
//! domain and modifiability that table publishes.
//!
//! The memcached option is the case that separates the rule from the plugin: beside the six
//! settings that configure the InnoDB memcached plugin, its published table defines the eight
//! memcached DAEMON options as settings of their own, because the option starts the daemon
//! and so carries the protocol it speaks, its slab-chunk sizes, its connection ceiling and
//! its verbosity. The table below is that whole published list — its source is the memcached
//! option-settings table of the Amazon RDS User Guide, the same published table this report
//! reports from — and its rows span what the rule generalises over: an allowed-value domain
//! that is a value enumeration, one that is a `low-high` range and one that is absent, a
//! default that is empty and defaults that are not, and settings this report had previously
//! left out entirely.
//!
//! That a setting this report publishes is also one a group may configure — its value
//! replacing the value in use while `DefaultValue` keeps reporting the published default — is
//! pinned over the same table by `tests/all/option_group_setting_catalog.rs`; this suite pins
//! what the REPORT publishes.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and every
//! assertion reads the XML the emulator answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// The engine that publishes the memcached option, and the option's own name.
const ENGINE: &str = "mysql";
const OPTION: &str = "MEMCACHED";

/// One published setting: its name, its default value and its allowed-value domain (empty
/// where the setting is free-form and the report carries no `AllowedValues` member at all).
type PublishedSetting = (&'static str, &'static str, &'static str);

/// Every setting the memcached option's published table defines, with the default value and
/// allowed-value domain published for it.
///
/// Written out here rather than read from the crate under test, so this suite is an
/// independent expectation of what the report must publish.
const PUBLISHED_SETTINGS: [PublishedSetting; 14] = [
    ("DAEMON_MEMCACHED_R_BATCH_SIZE", "1", "1-1073741824"),
    ("DAEMON_MEMCACHED_W_BATCH_SIZE", "1", "1-1073741824"),
    ("DAEMON_MEMCACHED_OPTION", "", ""),
    ("INNODB_API_DISABLE_ROWLOCK", "0", "0,1"),
    ("INNODB_API_ENABLE_MDL", "0", "0,1"),
    ("INNODB_API_TRX_LEVEL", "0", "0-3"),
    ("BACKLOG_QUEUE_LIMIT", "1024", "1-2048"),
    ("BINDING_PROTOCOL", "auto", "auto,ascii,binary"),
    ("CAS_DISABLED", "0", "0,1"),
    ("CHUNK_SIZE", "48", "1-48"),
    ("CHUNK_SIZE_GROWTH_FACTOR", "1.25", "1-2"),
    ("ERROR_ON_MEMORY_EXHAUSTED", "0", "0,1"),
    ("MAX_SIMULTANEOUS_CONNECTIONS", "1024", "10-1024"),
    ("VERBOSITY", "v", "v,vv,vvv"),
];

/// The two values `ApplyType` publishes.
const APPLY_TYPES: [&str; 2] = ["DYNAMIC", "STATIC"];

/// Every entry of the report that is about the memcached option: the report holds one entry
/// per major engine version of the engine, and each entry publishes the option's settings.
async fn memcached_entries(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeOptionGroupOptions",
            &[
                ("EngineName", ENGINE.to_string()),
                ("MaxRecords", "100".to_string()),
            ],
        )
        .await,
    );
    let entries: Vec<String> = subtrees(&body, "OptionGroupOption")
        .into_iter()
        .filter(|entry| text(entry, "Name") == OPTION)
        .collect();
    assert!(
        !entries.is_empty(),
        "case {case:?}: {ENGINE} must publish the {OPTION} option, got {body}"
    );
    entries
}

/// The `<SettingName>` of every setting an entry reports, in the order reported.
fn reported_setting_names(entry: &str) -> Vec<String> {
    subtrees(entry, "OptionGroupOptionSetting")
        .iter()
        .map(|setting| text(setting, "SettingName"))
        .collect()
}

#[tokio::test]
async fn the_report_publishes_every_setting_the_option_table_defines() {
    let router = emulator();
    let case = "memcached option settings";
    let mut published: Vec<String> = PUBLISHED_SETTINGS
        .iter()
        .map(|(name, _, _)| (*name).to_string())
        .collect();
    published.sort();
    for entry in memcached_entries(&router, case).await {
        let case = format!(
            "{case} at major engine version {}",
            text(&entry, "MajorEngineVersion")
        );
        let mut reported = reported_setting_names(&entry);
        reported.sort();
        assert_eq!(
            reported, published,
            "case {case:?}: expected the published settings {published:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn each_published_setting_is_reported_with_its_published_definition() {
    let router = emulator();
    let case = "memcached setting definitions";
    let entry = memcached_entries(&router, case)
        .await
        .into_iter()
        .next()
        .expect("checked by memcached_entries");
    for (name, default_value, allowed_values) in PUBLISHED_SETTINGS {
        let case = format!("{case}: setting {name}");
        let settings: Vec<String> = subtrees(&entry, "OptionGroupOptionSetting")
            .into_iter()
            .filter(|setting| text(setting, "SettingName") == name)
            .collect();
        assert_eq!(
            settings.len(),
            1,
            "case {case:?}: expected exactly one setting of that name, got {}",
            settings.len()
        );
        let setting = &settings[0];
        let reported_default = optional_text(setting, "DefaultValue").unwrap_or_default();
        assert_eq!(
            reported_default, default_value,
            "case {case:?}: expected the published default {default_value:?}, got \
             {reported_default:?}"
        );
        // A free-form setting publishes no value domain, and then carries no `AllowedValues`
        // member at all rather than an empty one.
        let reported_allowed = optional_text(setting, "AllowedValues");
        let expected_allowed = (!allowed_values.is_empty()).then(|| allowed_values.to_string());
        assert_eq!(
            reported_allowed, expected_allowed,
            "case {case:?}: expected AllowedValues {expected_allowed:?}, got \
             {reported_allowed:?}"
        );
        let apply_type = text(setting, "ApplyType");
        assert!(
            APPLY_TYPES.contains(&apply_type.as_str()),
            "case {case:?}: expected an apply type among {APPLY_TYPES:?}, got {apply_type:?}"
        );
        let description = text(setting, "SettingDescription");
        assert!(
            !description.is_empty(),
            "case {case:?}: every published setting describes itself, got {description:?}"
        );
        let modifiable = text(setting, "IsModifiable");
        assert_eq!(
            modifiable, "true",
            "case {case:?}: a setting the table publishes a domain for is a group's to \
             configure, got IsModifiable {modifiable:?}"
        );
    }
}
