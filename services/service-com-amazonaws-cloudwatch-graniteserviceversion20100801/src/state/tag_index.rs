// SPDX-License-Identifier: CC0-1.0

//! What a CROSS-SERVICE reader of this account's tagged resources needs from this service:
//! every record it holds a tag set for, under the ARN this service addresses that record by.
//!
//! The rows are derived from the very records this service's own `ListTagsForResource`,
//! `TagResource` and `UntagResource` resolve through
//! ([`super::ComAmazonawsCloudwatchGraniteserviceversion20100801State::resource_tags`]), so
//! there is no second copy of a tag or of an ARN form to keep in step: a resource created with
//! tags is in the next read of this projection, a resource deleted through this service is gone
//! from it, and nothing here needs retracting.
//!
//! A child module of [`super`] rather than more of that file: this is the one surface another
//! crate reads, and keeping it in its own file leaves the state module itself to the records and
//! the operations of this service.

use super::{
    alarm_mute_rule_arn, metric_data_query_definition_arn,
    ComAmazonawsCloudwatchGraniteserviceversion20100801State as State, alarm_arn, dashboard_arn,
    insight_rule_arn, metric_stream_arn,
};
use crate::ops::types::Tag;

/// Every resource of this service that CARRIES a tag, as `(ARN, tags)`, for an endpoint serving
/// `region`.
///
/// The kinds are the ones this service tags — "Currently, the only CloudWatch resources that can
/// be tagged are alarms, dashboards, metric streams and Contributor Insights rules."
/// (`TagResource`), plus the alarm mute rule (`PutAlarmMuteRuleInput$Tags`) and the metric data
/// query definition (`PutMetricDataQueryDefinitionInput$Tags`) this model adds — each under the
/// ARN form that resource is addressed by: an alarm's and a metric stream's own minted ARN, which
/// carries the Region the resource was written in, and the derived ARN for the kinds no read of
/// this service reports one for. A dashboard's ARN carries no Region at all, dashboards being
/// global ("All dashboards in your account are global, not region-specific.", `PutDashboard`).
///
/// A resource holding NO tag is left out rather than reported with an empty list: there is
/// nothing to project for it, and a reader of tagged resources discards it anyway.
pub fn tagged_resources(state: &State, region: &str) -> Vec<(String, Vec<Tag>)> {
    let mut rows: Vec<(String, Vec<Tag>)> = Vec::new();
    let mut record = |arn: String, tags: &[Tag]| {
        if !tags.is_empty() {
            rows.push((arn, tags.to_vec()));
        }
    };

    // The three alarm stores, each keyed by the alarm's name: an alarm ARN names an alarm
    // whichever kind it is, so all three are rows of one projection.
    for (name, stored) in &state.alarms {
        record(
            minted(stored.alarm.alarm_arn.as_deref(), region, name),
            &stored.tags,
        );
    }
    for (name, stored) in &state.composite_alarms {
        record(
            minted(stored.alarm.alarm_arn.as_deref(), region, name),
            &stored.tags,
        );
    }
    for (name, stored) in &state.log_alarms {
        record(
            minted(stored.alarm.alarm_arn.as_deref(), region, name),
            &stored.tags,
        );
    }
    for (name, stored) in &state.dashboards {
        record(dashboard_arn(name), &stored.tags);
    }
    for (key, stored) in &state.metric_streams {
        let arn = stored
            .stream
            .arn
            .clone()
            .unwrap_or_else(|| metric_stream_arn(&key.region, &key.name));
        record(arn, &stored.tags);
    }
    for (name, stored) in &state.insight_rules {
        record(insight_rule_arn(region, name), &stored.tags);
    }
    // A definition's ARN is the one its own writer and reader report, which carries the Region
    // the definition is keyed under rather than the one this endpoint serves; a mute rule's ARN
    // is read the same way.
    for (key, stored) in &state.metric_data_query_definitions {
        record(
            metric_data_query_definition_arn(&key.region, &key.id),
            &stored.tags,
        );
    }
    for (key, stored) in &state.alarm_mute_rules {
        record(alarm_mute_rule_arn(&key.region, &key.name), &stored.tags);
    }
    rows
}

/// An alarm's ARN: the one the write that stored it minted, which carries the Region that write
/// was signed for, and — for a record stored without one — the form every writer of an alarm
/// mints ([`alarm_arn`]) for the Region this endpoint serves.
fn minted(stored: Option<&str>, region: &str, name: &str) -> String {
    stored.map_or_else(|| alarm_arn(region, name), str::to_string)
}
