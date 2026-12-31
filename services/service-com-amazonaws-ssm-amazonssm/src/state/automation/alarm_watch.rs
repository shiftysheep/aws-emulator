// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch alarm an automation is watched by — before it is started and while it runs —
//! and the refusal and the cancellation an alarm of it earns.
//!
//! # The rule this module implements
//!
//! `AlarmConfiguration` is "the details for the CloudWatch alarm you want to apply to an
//! automation or command", and `IgnorePollAlarmFailure` states what Systems Manager does with
//! what it reads: "When this value is *true*, your automation or command continues to run in
//! cases where we can't retrieve alarm status information from CloudWatch. In cases where we
//! successfully retrieve an alarm status of OK or INSUFFICIENT_DATA, the automation or command
//! continues to run, regardless of this value."
//!
//! So the alarms such a configuration names are POLLED — and one poll's reading is read the same
//! way whenever it is taken:
//!
//! * an alarm read in its alarming state STOPS the automation, whatever
//!   `IgnorePollAlarmFailure` says;
//! * an alarm whose status cannot be retrieved at all stops it only where that member is
//!   false;
//! * every other state the read did retrieve lets it run on.
//!
//! The poll is taken TWICE over an automation's life, and the one reading decides both:
//!
//! * BEFORE the automation is started at all ([`non_compliant_alarms`]), where alarms that do
//!   not admit it refuse the start — the automation is never created, whichever form the start
//!   took — and what the refusal states is [`non_compliant_alarms_message`];
//! * between the steps of one that IS running ([`settle_automation_alarms`]), where they stop it
//!   where it stands.
//!
//! A stopped automation ends where it stands, exactly as a `StopAutomationExecution` that
//! cancels it does ([`AutomationExecutionRecord::cancel_on_alarms`]): the step it stood at
//! ends `Cancelled`, no step after that one is ever entered, the execution reaches
//! [`super::STATUS_CANCELLED`] with [`CANCELLED_BY_ALARM_MESSAGE`] as its
//! `FailureMessage`, and the alarms that stopped it are what `TriggeredAlarms` reports —
//! "the CloudWatch alarm that was invoked by the automation" — each at the
//! `ExternalAlarmState` the read gave it.
//!
//! # What a configuration NAMES
//!
//! `Alarm$Name` is "the name of your CloudWatch alarm", so a reference is resolved as a NAME and
//! as nothing else ([`alarm_state_value`]): a reference that is not the name of an alarm the
//! account holds — an alarm's ARN among them — is one no alarm status can be retrieved for, which
//! is the reading `IgnorePollAlarmFailure` speaks about.
//!
//! # Where the alarm LIVES
//!
//! In CloudWatch, which owns the alarm and its state: an alarm is moved into its alarming
//! state by the metric it watches or by a caller forcing that state, and this module only
//! READS the state that service's own store holds, through the same shared engine this
//! store lives in ([`settle_automation_alarms`], the way
//! [`crate::state::command_metrics`] reaches that service's metric store). Nothing here
//! evaluates an alarm, and nothing here writes to CloudWatch.
//!
//! An engine carrying no CloudWatch store at all shows NOTHING about any alarm, so no
//! automation is stopped on it: the alarm has one home, and a run cannot be stopped by an
//! alarm nothing holds the state of. That is the same reading every other cross-store alarm
//! read in this tree takes of an engine without that store.
//!
//! The pass is driven from the same places the rest of the Automation clock is
//! ([`crate::state::automation_bus_events::drive_automation_event_clock`]), because an alarm
//! moves with no further Systems Manager call: a client that drives an alarm and then polls
//! the execution makes no call that would otherwise notice. It is a cancellation the CLOCK
//! made due — the alarm entered its state at an instant of its own and the service's watch of
//! it was owed from that instant — so a reporting operation may run it; it cannot make a later
//! caller see anything the clock had not already made true.

use std::time::SystemTime;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;

use crate::ops::types::{AlarmConfiguration, AlarmStateInformation};

use super::{AutomationExecutionRecord, ComAmazonawsSsmAmazonssmState};

/// The CloudWatch store a watched automation's alarms are read from: that service's OWN state
/// struct, reached through the SAME shared engine this service's store lives in.
type CloudWatchState = cloudwatch::ComAmazonawsCloudwatchGraniteserviceversion20100801State;

/// `AutomationExecution$FailureMessage` — "a message describing why an execution has failed" —
/// of an automation its monitored alarms stopped.
///
/// FIXED text naming what stopped it, and carrying nothing of the request: which alarms they
/// were is reported by `TriggeredAlarms` beside it, not by this sentence.
pub const CANCELLED_BY_ALARM_MESSAGE: &str = "Cancelled due to Alarm(s)";

/// The `ExternalAlarmState` an alarm READ in CloudWatch's alarming state is reported at, taken
/// through that service's own constant so the two services cannot disagree about how that state
/// is spelled.
pub const TRIGGERED_STATE_ALARM: &str = cloudwatch::ALARM_STATE_ALARM;

/// The `ExternalAlarmState` an alarm whose status could NOT be retrieved is reported at: the
/// other value that enum declares, and the one a state nothing could be read for is.
pub const TRIGGERED_STATE_UNKNOWN: &str = "UNKNOWN";

/// What a start the alarms of its own `AlarmConfiguration` do not admit is refused with, up to
/// the alarms it names: the FIXED text of that refusal.
///
/// The variable part after it is the alarms themselves, each stated as the reference the request
/// gave beside the state the poll read it at ([`non_compliant_alarms_message`]).
pub const NON_COMPLIANT_ALARMS_PREFIX: &str =
    "The following Cloudwatch alarm(s) were not in a compliant state: ";

/// What that refusal states one alarm's polled state after, between the reference and the state.
pub const NON_COMPLIANT_ALARM_STATE_PREFIX: &str = " in state: ";

/// What separates two alarms in that refusal, for a configuration naming more than one.
const NON_COMPLIANT_ALARM_SEPARATOR: &str = ", ";

/// The most watched executions one pass judges.
///
/// Well above the concurrent automations one account runs in one Region
/// ([`super::MAX_CONCURRENT_EXECUTIONS`]) and above the records one store retains, so no
/// realistic store is cut short by it; a store holding more contributes the first ones walked,
/// which is the "what cannot be finished being read shows nothing" reading every cross-store
/// read in this tree takes.
pub const MAX_WATCHED_EXECUTIONS: usize = 512;

/// The most alarms one stopped run REPORTS as having been invoked: the modelled
/// `AlarmStateInformationList` is `@length 1..1`, and so is the `AlarmList` a configuration
/// names its alarms in, so one run is stopped by at most one alarm and the report is held to
/// the length the member accepts.
pub const MAX_TRIGGERED_ALARMS: usize = 1;

/// One RUNNING execution the alarms of its own `AlarmConfiguration` are watching: which
/// execution it is, the alarms to read, and what it asked be done when one of them cannot be
/// read.
#[derive(Debug, Clone)]
pub struct AlarmWatch {
    /// The `(region, execution id)` key the store holds the execution under.
    key: (String, String),
    /// `AlarmConfiguration$Alarms`: "the name of the CloudWatch alarm specified in the
    /// configuration".
    alarms: Vec<String>,
    /// `AlarmConfiguration$IgnorePollAlarmFailure`, which decides only what an alarm that
    /// could not be READ does.
    ignore_poll_alarm_failure: bool,
}

impl ComAmazonawsSsmAmazonssmState {
    /// Every execution this store holds that an `AlarmConfiguration` of its own is WATCHING.
    ///
    /// An execution that has ENDED is running nothing an alarm could stop, which is the same
    /// condition a stop stands down on ([`AutomationExecutionRecord::stop`]); a configuration
    /// naming no alarm watches nothing.
    pub(crate) fn automation_alarm_watches(&self) -> Vec<AlarmWatch> {
        self.automation_executions
            .iter()
            .filter(|(_, execution)| !execution.ended())
            .filter_map(|(key, execution)| {
                let configured = execution.alarm_configuration.as_ref()?;
                let alarms = configured_alarm_names(Some(configured));
                (!alarms.is_empty()).then(|| AlarmWatch {
                    key: key.clone(),
                    alarms,
                    ignore_poll_alarm_failure: configured.ignore_poll_alarm_failure,
                })
            })
            .take(MAX_WATCHED_EXECUTIONS)
            .collect()
    }

    /// Stop every execution whose watched alarms have stopped it, as of `now`.
    ///
    /// `stopped` pairs one watch with the alarms of its own configuration that stopped it,
    /// read out of the CloudWatch store by [`settle_automation_alarms`] — the only component
    /// that holds an alarm's state. The execution has to still BE the one that was watched:
    /// the pass read this store, let its guard go to read CloudWatch, and an execution that
    /// has ended meanwhile is running nothing to stop
    /// ([`AutomationExecutionRecord::cancel_on_alarms`] stands down on it).
    pub(crate) fn cancel_automations_on_alarms(
        &mut self,
        now: SystemTime,
        stopped: &[(AlarmWatch, Vec<AlarmStateInformation>)],
    ) {
        for (watch, triggered) in stopped {
            let (region, execution_id) = &watch.key;
            if let Some(execution) = self.automation_execution_mut(region, execution_id) {
                execution.cancel_on_alarms(triggered.clone(), now);
            }
        }
    }
}

impl AutomationExecutionRecord {
    /// STOP this execution where it stands because the alarms watching it stopped it.
    ///
    /// The automation ends exactly as a cancelling stop ends it
    /// ([`AutomationExecutionRecord::stop`] with [`super::STOP_TYPE_CANCEL`]) — the one path a
    /// cancellation of a running automation takes, so a cancellation an alarm earned and one a
    /// caller asked for cannot leave an execution differently: the step it stood at is opened
    /// if nothing had opened it yet and ends `Cancelled`, the handler that step's `onCancel`
    /// names is processed, and no other step is ever entered.
    ///
    /// What the alarms add is the account of WHY: the fixed
    /// [`CANCELLED_BY_ALARM_MESSAGE`], written after the cancellation so what the execution
    /// reports it stopped for is this and not whatever the `onCancel` handler came to, and the
    /// alarms themselves on the execution and on the step the cancellation ended, which is
    /// what `TriggeredAlarms` reports for each.
    ///
    /// An execution that has ENDED is running nothing to stop, and a poll that found no alarm
    /// stopping it stops nothing.
    pub(crate) fn cancel_on_alarms(
        &mut self,
        triggered: Vec<AlarmStateInformation>,
        now: SystemTime,
    ) {
        if self.ended() || triggered.is_empty() {
            return;
        }
        self.triggered_alarms.clone_from(&triggered);
        self.open_the_step_it_is_stopped_at(now);
        if let Some(step) = self.current.and_then(|index| self.steps.get_mut(index)) {
            step.triggered_alarms = triggered;
        }
        self.cancel_where_it_stands(now);
        self.failure_message = Some(CANCELLED_BY_ALARM_MESSAGE.to_string());
    }

    /// The alarms a read reports as invoked by this automation, or nothing at all when none
    /// were: the modelled `AlarmStateInformationList` carries between one and one entry, so an
    /// empty list is no list to report.
    pub(crate) fn reported_triggered_alarms(&self) -> Option<Vec<AlarmStateInformation>> {
        (!self.triggered_alarms.is_empty()).then(|| self.triggered_alarms.clone())
    }
}

/// Settle what the CloudWatch alarms the running automations are watched by make of them: the
/// ONE pass that polls those alarms and stops the runs they stop.
///
/// Called with NO guard of this store held: it takes this store's lock to read which
/// executions are being watched, releases it, reads the alarm states out of the CloudWatch
/// store, and only then takes this store's lock again to stop what those alarms stopped — the
/// one-directional, guard-free discipline every other cross-store access in this crate follows
/// ([`crate::state::command_metrics::publish_due_command_metrics`]), which is what keeps a
/// cycle between the stores unreachable.
pub fn settle_automation_alarms<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    // ONE instant for the whole pass, read before anything is, so the cancellations it records
    // are stamped with the instant the pass polled at rather than with whenever each of them
    // was written.
    let now = SystemTime::now();
    // The guard this statement takes is a TEMPORARY: it is released at the end of the
    // statement, so nothing below holds it.
    let watches = state.lock().automation_alarm_watches();
    if watches.is_empty() {
        return;
    }
    // Resolved only once something is being watched, and BEFORE this store is written: with no
    // CloudWatch on this engine there is nothing to read about any alarm, so no automation is
    // stopped.
    let Some(alarms) = cloudwatch::service_state(engine) else {
        return;
    };
    let stopped: Vec<(AlarmWatch, Vec<AlarmStateInformation>)> = {
        let store = alarms.lock();
        watches
            .into_iter()
            .filter_map(|watch| {
                let triggered = triggering_alarms(&store, &watch);
                (!triggered.is_empty()).then_some((watch, triggered))
            })
            .collect()
    };
    if stopped.is_empty() {
        return;
    }
    state.lock().cancel_automations_on_alarms(now, &stopped);
}

/// The alarms of one watch that STOP the execution it is over, each at the
/// `ExternalAlarmState` the read gave it; empty when none of them does, which is an execution
/// that runs on.
fn triggering_alarms(store: &CloudWatchState, watch: &AlarmWatch) -> Vec<AlarmStateInformation> {
    polled_alarms(store, &watch.alarms, watch.ignore_poll_alarm_failure)
}

/// The alarms of `configuration` that do NOT admit an automation as of this instant, each at the
/// `ExternalAlarmState` the poll read it at; empty when every one of them does, which is a start
/// the alarms admit and a run they let carry on.
///
/// Taken with NO guard of this service's store held, the way [`settle_automation_alarms`] takes
/// its own: the CloudWatch store is reached through the shared engine and locked on its own.
///
/// An engine carrying no CloudWatch store shows nothing about any alarm, so nothing it names is
/// non-compliant — the same reading [`settle_automation_alarms`] takes of such an engine.
pub fn non_compliant_alarms<Eng: Send + Sync + 'static>(
    engine: &Eng,
    configuration: Option<&AlarmConfiguration>,
) -> Vec<AlarmStateInformation> {
    let names = configured_alarm_names(configuration);
    if names.is_empty() {
        return Vec::new();
    }
    let ignore_poll_alarm_failure =
        configuration.is_some_and(|configured| configured.ignore_poll_alarm_failure);
    let Some(alarms) = cloudwatch::service_state(engine) else {
        return Vec::new();
    };
    let store = alarms.lock();
    polled_alarms(&store, &names, ignore_poll_alarm_failure)
}

/// How a refusal states the alarms that did not admit the call: the fixed
/// [`NON_COMPLIANT_ALARMS_PREFIX`], then each alarm as the reference the request gave it by and
/// the state the poll read it at.
#[must_use]
pub fn non_compliant_alarms_message(alarms: &[AlarmStateInformation]) -> String {
    let listed: Vec<String> = alarms
        .iter()
        .map(|alarm| {
            format!(
                "{}{NON_COMPLIANT_ALARM_STATE_PREFIX}{}",
                alarm.name, alarm.state
            )
        })
        .collect();
    format!(
        "{NON_COMPLIANT_ALARMS_PREFIX}{}",
        listed.join(NON_COMPLIANT_ALARM_SEPARATOR)
    )
}

/// The alarm NAMES `configuration` names, and nothing for a call that carries no configuration
/// at all: `Alarm$Name` is `@length 1..255` and matches no blank string, so a name that is empty
/// names no alarm.
fn configured_alarm_names(configuration: Option<&AlarmConfiguration>) -> Vec<String> {
    configuration
        .map(|configured| {
            configured
                .alarms
                .iter()
                .map(|alarm| alarm.name.clone())
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The alarms of `names` that do not let an automation proceed, each at the
/// `ExternalAlarmState` the read gave it.
///
/// The three readings `IgnorePollAlarmFailure` distinguishes, in the words its own
/// documentation states them in: an alarm read in the alarming state stops the run whatever
/// that member says, a status that could not be retrieved stops it unless the member says to
/// continue, and "an alarm status of OK or INSUFFICIENT_DATA" — any state the read DID retrieve
/// other than the alarming one — lets it run on regardless of the member.
///
/// The ONE reading, so the poll a start is judged by and the poll a running automation is judged
/// by cannot come to disagree about what an alarm says.
fn polled_alarms(
    store: &CloudWatchState,
    names: &[String],
    ignore_poll_alarm_failure: bool,
) -> Vec<AlarmStateInformation> {
    names
        .iter()
        .filter_map(|name| {
            let triggered = |state: &str| AlarmStateInformation {
                name: name.clone(),
                state: state.to_string(),
            };
            match alarm_state_value(store, name) {
                Some(state) if state == cloudwatch::ALARM_STATE_ALARM => {
                    Some(triggered(TRIGGERED_STATE_ALARM))
                }
                Some(_) => None,
                None => {
                    (!ignore_poll_alarm_failure).then(|| triggered(TRIGGERED_STATE_UNKNOWN))
                }
            }
        })
        .take(MAX_TRIGGERED_ALARMS)
        .collect()
}

/// The `StateValue` the account's CloudWatch store holds the alarm NAMED `name` at, whichever
/// kind of alarm it is; `None` when nothing could be read for that name.
///
/// All three kinds are consulted because a configuration names an alarm and not the kind of
/// alarm behind it, and "this name must be unique within the Amazon Web Services account and
/// Region" (`PutLogAlarmInput$AlarmName`, and the same sentence on the other alarm writers), so
/// one name names at most one of them.
///
/// The lookup is by NAME and by nothing else: `Alarm$Name` is "the name of your CloudWatch
/// alarm", where a composite alarm's rule may reference a child "using either alarm names or
/// ARNs" (`PutCompositeAlarmInput$AlarmRule`) and CloudWatch's own reader of a RULE reference
/// (`ComAmazonawsCloudwatchGraniteserviceversion20100801State::alarm_state_value`) resolves both
/// forms for that reason. So this reader cannot be that one: a reference written as an ARN is no
/// alarm name, and no alarm status can be retrieved for it.
///
/// A name the store holds no alarm of, and an alarm it holds no state for, both answer `None`:
/// either way there is no alarm status to retrieve, which is the case
/// `IgnorePollAlarmFailure` speaks about.
fn alarm_state_value(store: &CloudWatchState, name: &str) -> Option<String> {
    store
        .alarms
        .get(name)
        .and_then(|stored| stored.alarm.state_value.clone())
        .or_else(|| {
            store
                .composite_alarms
                .get(name)
                .and_then(|stored| stored.alarm.state_value.clone())
        })
        .or_else(|| {
            store
                .log_alarms
                .get(name)
                .and_then(|stored| stored.alarm.state_value.clone())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::EXTERNAL_ALARM_STATE_VALUES;

    /// RULE: the two states a triggered alarm is reported at are values of the modelled
    /// `ExternalAlarmState` enum, so nothing this module publishes is outside what the member
    /// accepts.
    #[test]
    fn the_triggered_states_are_modelled_external_alarm_states() {
        for state in [TRIGGERED_STATE_ALARM, TRIGGERED_STATE_UNKNOWN] {
            assert!(
                EXTERNAL_ALARM_STATE_VALUES.contains(&state),
                "case {state:?}: expected one of {EXTERNAL_ALARM_STATE_VALUES:?}, got {state:?}"
            );
        }
    }

    /// RULE: which alarms stop a watched run follows `IgnorePollAlarmFailure`'s own account of
    /// the three readings — the alarming state stops it either way, a status that could not be
    /// retrieved stops it only where poll failures are not ignored, and every other retrieved
    /// state lets it run on.
    ///
    /// The rows span the states CloudWatch's `StateValue` declares (that service's own
    /// `ALARM_STATE_OK`, `ALARM_STATE_ALARM` and `ALARM_STATE_INSUFFICIENT_DATA` constants), an
    /// alarm the store holds none of, and an alarm it holds with no state at all, against both
    /// values of the member.
    #[test]
    fn only_an_alarming_or_unreadable_alarm_stops_a_watched_run() {
        // (case, the state the store holds for the alarm, the state the poll reports, if any)
        let readings: &[(&str, Option<&str>, Option<&str>)] = &[
            ("the alarming state", Some(cloudwatch::ALARM_STATE_ALARM), Some(TRIGGERED_STATE_ALARM)),
            ("the healthy state", Some(cloudwatch::ALARM_STATE_OK), None),
            (
                "not enough data to grade it",
                Some(cloudwatch::ALARM_STATE_INSUFFICIENT_DATA),
                None,
            ),
            ("no alarm of that name", None, Some(TRIGGERED_STATE_UNKNOWN)),
        ];
        for (case, held, reported) in readings {
            for ignore in [false, true] {
                let mut store = CloudWatchState::default();
                if let Some(held) = held {
                    store.alarms.insert(
                        "watched".to_string(),
                        cloudwatch::StoredAlarm {
                            alarm: ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::ops::types::MetricAlarm {
                                alarm_name: Some("watched".to_string()),
                                state_value: Some((*held).to_string()),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                }
                let watch = AlarmWatch {
                    key: ("us-west-2".to_string(), "e".to_string()),
                    alarms: vec!["watched".to_string()],
                    ignore_poll_alarm_failure: ignore,
                };
                // An unreadable status is the ONE reading the member changes.
                let expected = match reported {
                    Some(state) if *state == TRIGGERED_STATE_UNKNOWN && ignore => None,
                    other => *other,
                };
                let triggered = triggering_alarms(&store, &watch);
                let answered = triggered.first().map(|alarm| alarm.state.as_str());
                assert_eq!(
                    answered, expected,
                    "case {case:?} with IgnorePollAlarmFailure {ignore}: expected \
                     {expected:?}, got {answered:?}"
                );
                assert!(
                    triggered.iter().all(|alarm| alarm.name == "watched"),
                    "case {case:?} with IgnorePollAlarmFailure {ignore}: expected the \
                     configured alarm to be named, got {triggered:?}"
                );
            }
        }
    }

    /// RULE: `Alarm$Name` is a NAME — a reference written as anything else, an alarm's own ARN
    /// among them, is a reference no alarm status can be retrieved for, so it polls `UNKNOWN`.
    ///
    /// The rows span the forms a client writes an alarm reference in: the name itself, for each
    /// kind of alarm CloudWatch holds under one name space; the alarm's ARN in both the
    /// partition-qualified form CloudWatch reports and a bare one; a name differing from the
    /// held one only in case; and a name nothing holds at all.
    #[test]
    fn only_an_alarms_name_resolves_to_an_alarm_and_every_other_reference_polls_unknown() {
        let held = "watched";
        let mut store = CloudWatchState::default();
        store.alarms.insert(
            held.to_string(),
            cloudwatch::StoredAlarm {
                alarm: ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::ops::types::MetricAlarm {
                    alarm_name: Some(held.to_string()),
                    state_value: Some(cloudwatch::ALARM_STATE_OK.to_string()),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        store.log_alarms.insert(
            "logged".to_string(),
            cloudwatch::StoredLogAlarm {
                alarm: ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::ops::types::LogAlarm {
                    alarm_name: Some("logged".to_string()),
                    state_value: Some(cloudwatch::ALARM_STATE_ALARM.to_string()),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        // (case, the reference the configuration names, the state the poll reports, if any)
        let references: &[(&str, &str, Option<&str>)] = &[
            ("the name of a metric alarm the account holds", held, None),
            (
                "the name of a log alarm the account holds, which is alarming",
                "logged",
                Some(TRIGGERED_STATE_ALARM),
            ),
            (
                "that same alarm's ARN, the form CloudWatch reports it in",
                "arn:aws:cloudwatch:us-west-2:000000000000:alarm:watched",
                Some(TRIGGERED_STATE_UNKNOWN),
            ),
            (
                "an ARN of another partition",
                "arn:aws-us-gov:cloudwatch:us-gov-west-1:000000000000:alarm:watched",
                Some(TRIGGERED_STATE_UNKNOWN),
            ),
            (
                "the name in another case",
                "WATCHED",
                Some(TRIGGERED_STATE_UNKNOWN),
            ),
            (
                "a name the account holds no alarm of",
                "never-written",
                Some(TRIGGERED_STATE_UNKNOWN),
            ),
        ];
        for (case, reference, expected) in references {
            let polled = polled_alarms(&store, &[(*reference).to_string()], false);
            let answered = polled.first().map(|alarm| alarm.state.as_str());
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {reference:?} to poll {expected:?}, got {polled:?}"
            );
            assert!(
                polled.iter().all(|alarm| alarm.name == *reference),
                "case {case:?}: expected the reference to be named as the request gave it, got \
                 {polled:?}"
            );
        }
    }

    /// RULE: a refusal earned by non-compliant alarms states the fixed sentence and then each
    /// alarm as the reference the request gave beside the state the poll read it at.
    #[test]
    fn the_refusal_states_each_alarm_and_the_state_it_polled_at() {
        for (case, polled, expected) in [
            (
                "one alarm that is alarming",
                vec![AlarmStateInformation {
                    name: "fleet-health".to_string(),
                    state: TRIGGERED_STATE_ALARM.to_string(),
                }],
                "The following Cloudwatch alarm(s) were not in a compliant state: fleet-health \
                 in state: ALARM",
            ),
            (
                "one reference nothing could be read for",
                vec![AlarmStateInformation {
                    name: "arn:aws:cloudwatch:us-west-2:000000000000:alarm:fleet-health"
                        .to_string(),
                    state: TRIGGERED_STATE_UNKNOWN.to_string(),
                }],
                "The following Cloudwatch alarm(s) were not in a compliant state: \
                 arn:aws:cloudwatch:us-west-2:000000000000:alarm:fleet-health in state: UNKNOWN",
            ),
        ] {
            let stated = non_compliant_alarms_message(&polled);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
