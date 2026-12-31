// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch monitors an instance refresh is started under.
//!
//! "The names of one or more CloudWatch alarms to monitor for the instance refresh"
//! (`smithy_query(query="doc",shape="AlarmSpecification",member="Alarms")`): the alarms a
//! refresh's `Preferences.AlarmSpecification` names are the monitors Amazon EC2 Auto
//! Scaling watches that refresh against, so a refresh is not allowed to BEGIN while one of
//! them is already sounding — the replacement it would roll out is the very thing the
//! monitor is objecting to. Amazon EC2 Auto Scaling refuses such a request with
//! `ValidationError` and the sentence [`MONITOR_IN_ALARM_MESSAGE`], and creates nothing.
//!
//! The alarms belong to CloudWatch, so their state is read out of the account's OWN
//! CloudWatch store through the shared engine — the same store `PutMetricAlarm` writes,
//! `SetAlarmState` forces and `DescribeAlarms` reports. Nothing about an alarm is copied
//! into this service's store, so a refresh is never gated on a state the alarm no longer
//! holds.
//!
//! A monitor the request names is RESOLVED before the refresh is admitted: a name that store
//! holds no alarm under is no monitor at all, so a refresh asked to run under it would run
//! with nothing watching it — which is the very thing the member exists to arrange. Amazon EC2
//! Auto Scaling refuses such a request with `ValidationError` and
//! [`MISSING_MONITORS_LEAD`] followed by the names it could not resolve
//! ([`missing_monitors_message`]), and creates nothing; the identical request is accepted once
//! the alarms exist. Resolved BEFORE the states are weighed, because a name that resolves to no
//! alarm has no state to weigh.
//!
//! LOCKING. CloudWatch's store is taken here for the one read and released when it ends,
//! and this module is called with this service's own store UNLOCKED, so no request holds
//! two stores at once ([`crate::state::scaling_policies`] takes the same discipline).

use std::collections::BTreeSet;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use crate::ops::types::AlarmSpecification;

/// What Amazon EC2 Auto Scaling answers a request that asks to start a refresh while one of
/// the monitors it names is sounding.
///
/// Fixed text: it names neither the request's alarms nor its group, so the same sentence is
/// answered whichever monitor is in alarm.
pub const MONITOR_IN_ALARM_MESSAGE: &str =
    "A CloudWatch monitor is in alarm. The instance refresh cannot start.";

/// The alarms a specification MONITORS, in the order it names them, with blank names and
/// repeats dropped.
///
/// The one reading of that member, so the gate below and anything else that asks which
/// monitors a refresh runs under are about the same set.
#[must_use]
pub fn monitored_alarms(specification: Option<&AlarmSpecification>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    specification
        .and_then(|specification| specification.alarms.as_ref())
        .into_iter()
        .flatten()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .filter(|name| seen.insert((*name).to_string()))
        .map(str::to_string)
        .collect()
}

/// The monitors of `specification` that are in the `ALARM` state right now, in the order
/// the specification names them.
///
/// Call it with this service's own store guard RELEASED. A specification that names no
/// monitor, and an engine carrying no CloudWatch store, read as nothing sounding: there is
/// no monitor for either to have gated on.
#[must_use]
pub fn sounding_monitors<Eng: Send + Sync + 'static>(
    engine: &Eng,
    specification: Option<&AlarmSpecification>,
) -> Vec<String> {
    let monitored = monitored_alarms(specification);
    if monitored.is_empty() {
        return Vec::new();
    }
    let Some(store) = cloudwatch::state::service_state(engine) else {
        return Vec::new();
    };
    let store = store.lock();
    monitored
        .into_iter()
        .filter(|name| {
            store.alarm_state_value(name).as_deref()
                == Some(cloudwatch::state::ALARM_STATE_ALARM)
        })
        .collect()
}

/// Whether any monitor `specification` names is sounding, which is what refuses the start of
/// a refresh.
#[must_use]
pub fn a_monitor_is_in_alarm<Eng: Send + Sync + 'static>(
    engine: &Eng,
    specification: Option<&AlarmSpecification>,
) -> bool {
    !sounding_monitors(engine, specification).is_empty()
}

/// The most monitors one refresh may be watched against: "the names of one or more CloudWatch
/// alarms to monitor for the instance refresh. You can specify up to 10 alarms"
/// (`smithy_query(query="doc",shape="AlarmSpecification",member="Alarms")`).
///
/// The cap is the RULE the member documents, not a figure read off any one request, which is
/// why the sentence below states it from here.
pub const MAX_MONITORS: usize = 10;

/// What Amazon EC2 Auto Scaling answers a specification naming more monitors than that.
///
/// Fixed text apart from the cap itself: it names none of the alarms the request listed and
/// not the group either, so the same sentence is answered however many over the cap the
/// specification went.
#[must_use]
pub fn too_many_monitors_message() -> String {
    format!(
        "The CloudWatch alarm specification contains more than the maximum allowed number of \
         alarms ({MAX_MONITORS})."
    )
}

/// Whether `specification` names more monitors than a refresh may be watched against.
///
/// Counted over the member AS SENT — every entry the list carries — because the cap is on what
/// the specification states, not on the distinct names it resolves to
/// ([`monitored_alarms`], which is the reading of the monitors a refresh really runs under).
#[must_use]
pub fn too_many_monitors(specification: Option<&AlarmSpecification>) -> bool {
    specification
        .and_then(|specification| specification.alarms.as_ref())
        .is_some_and(|alarms| alarms.len() > MAX_MONITORS)
}

/// The fixed lead of the sentence a request naming a monitor that does not exist is refused
/// with.
///
/// Fixed text: the names the request could not resolve follow it as the bracketed list
/// [`missing_monitors_message`] renders, so the sentence states WHICH monitors the account
/// holds no alarm for and nothing else of the request.
pub const MISSING_MONITORS_LEAD: &str =
    "One or more of the following CloudWatch alarms do not exist or are not valid: ";

/// What Amazon EC2 Auto Scaling answers a request naming monitors the account holds no alarm
/// for: the fixed lead, then the unresolved names as a bracketed list.
///
/// The names come from the REQUEST, in the order it names them, so the sentence tells the
/// caller which of the monitors it asked for is the one that does not exist.
#[must_use]
pub fn missing_monitors_message(missing: &[String]) -> String {
    format!("{MISSING_MONITORS_LEAD}[{}]", missing.join(", "))
}

/// The monitors of `specification` the account holds NO alarm under, in the order the
/// specification names them.
///
/// Call it with this service's own store guard RELEASED, exactly as [`sounding_monitors`] is
/// called. A name is resolved against every kind of alarm one name can hold
/// (`cloudwatch::state::ComAmazonawsCloudwatchGraniteserviceversion20100801State::alarm_kind`),
/// because "this name must be unique within the Amazon Web Services account and Region" — one
/// name names one alarm whatever kind it is. A specification that names no monitor resolves
/// nothing, and an engine carrying no CloudWatch store at all resolves nothing either: there is
/// no store for a name to be absent from.
#[must_use]
pub fn missing_monitors<Eng: Send + Sync + 'static>(
    engine: &Eng,
    specification: Option<&AlarmSpecification>,
) -> Vec<String> {
    let monitored = monitored_alarms(specification);
    if monitored.is_empty() {
        return Vec::new();
    }
    let Some(store) = cloudwatch::state::service_state(engine) else {
        return Vec::new();
    };
    let store = store.lock();
    monitored
        .into_iter()
        .filter(|name| store.alarm_kind(name).is_none())
        .collect()
}
