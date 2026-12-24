// SPDX-License-Identifier: CC0-1.0

//! Value equality for the modelled shapes a campaign record holds.
//!
//! Every writer of a campaign member asks whether the value it was handed is the one the
//! record already holds, because a write of the value already held is a write of nothing:
//! the record keeps the value it had and its `lastModifiedTime` stays where it was
//! ([`super::write_member`]). That question is "do these two describe the same
//! configuration", which is structural equality over the shapes' own members.
//!
//! The shapes themselves are rendered from the Smithy model (`crate::ops::types`), which
//! derives only `Debug`, `Clone` and `Default` on them and is re-rendered by the next
//! model update — so the comparison lives HERE, beside the record it serves, rather than
//! as an edit to a generated file the next update would drop.
//!
//! `Eq` is implemented for no shape below: the dialer capacities and bandwidth
//! allocations in this tree are `Double` members, and `f64` is not `Eq`.

use crate::ops::types::*;

/// Structural `PartialEq` for a generated structure shape, over the members named.
///
/// Every member of these shapes is itself comparable (a string, a number, a boolean, a
/// list or map of those, or another shape this module gives an impl to), so comparing
/// them all is value equality for the shape: two structures are equal when they describe
/// the same thing. Naming every member of the shape is what makes it so — a member left
/// out would be a member a writer could change without the record reporting a change.
macro_rules! structural_eq {
    ($shape:ty { $($member:ident),* $(,)? }) => {
        impl PartialEq for $shape {
            fn eq(&self, _other: &Self) -> bool {
                true $(&& self.$member == _other.$member)*
            }
        }
    };
}

/// Structural `PartialEq` for a generated union shape: equal only when both sides carry
/// the SAME variant and the two payloads are equal, so a configuration of one kind is
/// never equal to a configuration of another.
macro_rules! structural_union_eq {
    ($shape:ty { $($variant:ident),* $(,)? }) => {
        impl PartialEq for $shape {
            fn eq(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$variant(ours), Self::$variant(theirs)) => ours == theirs,)*
                    #[allow(unreachable_patterns)]
                    _ => false,
                }
            }
        }
    };
}

// `ChannelSubtypeConfig` and the per-channel trees below it.
structural_eq!(ChannelSubtypeConfig {
    telephony,
    sms,
    email,
    whats_app,
    task,
});
structural_eq!(TelephonyChannelSubtypeConfig {
    capacity,
    connect_queue_id,
    outbound_mode,
    default_outbound_config,
});
structural_union_eq!(TelephonyOutboundMode {
    Progressive,
    Predictive,
    Agentless,
    Preview,
});
structural_eq!(ProgressiveConfig {
    bandwidth_allocation,
});
structural_eq!(PredictiveConfig {
    bandwidth_allocation,
    pacing_strategies,
});
structural_union_eq!(PacingStrategy { abandonmentRate });
structural_eq!(AbandonmentRatePacingConfig {
    target_rate,
    connection_start_point,
    connection_threshold_seconds,
    evaluation_window,
});
structural_eq!(AgentlessConfig {});
structural_eq!(PreviewConfig {
    bandwidth_allocation,
    timeout_config,
    agent_actions,
});
structural_eq!(TimeoutConfig {
    duration_in_seconds,
});
structural_eq!(TelephonyOutboundConfig {
    connect_contact_flow_id,
    connect_source_phone_number,
    answer_machine_detection_config,
    ring_timeout,
});
structural_eq!(AnswerMachineDetectionConfig {
    enable_answer_machine_detection,
    await_answer_machine_prompt,
});
structural_eq!(SmsChannelSubtypeConfig {
    capacity,
    outbound_mode,
    default_outbound_config,
});
structural_union_eq!(SmsOutboundMode { Agentless });
structural_eq!(SmsOutboundConfig {
    connect_source_phone_number_arn,
    wisdom_template_arn,
});
structural_eq!(EmailChannelSubtypeConfig {
    capacity,
    outbound_mode,
    default_outbound_config,
});
structural_union_eq!(EmailOutboundMode { Agentless });
structural_eq!(EmailOutboundConfig {
    connect_source_email_address,
    source_email_address_display_name,
    wisdom_template_arn,
});
structural_eq!(WhatsAppChannelSubtypeConfig {
    capacity,
    outbound_mode,
    default_outbound_config,
});
structural_union_eq!(WhatsAppOutboundMode { Agentless });
structural_eq!(WhatsAppOutboundConfig {
    connect_source_phone_number_arn,
    wisdom_template_arn,
});
structural_eq!(TaskChannelSubtypeConfig {
    capacity,
    connect_queue_id,
    outbound_mode,
    default_outbound_config,
});
structural_union_eq!(TaskOutboundMode { Agentless });
structural_eq!(TaskOutboundConfig {
    contact_flow_id,
    task_template_id,
});

// The campaign's source, schedule and entry limits.
structural_union_eq!(Source {
    customerProfilesSegmentArn,
    eventTrigger,
});
structural_eq!(EventTrigger {
    customer_profiles_domain_arn,
});
structural_eq!(Schedule {
    start_time,
    end_time,
    refresh_frequency,
});
structural_eq!(EntryLimitsConfig {
    max_entry_count,
    min_entry_interval,
});

// `CommunicationTimeConfig` and the windows below it.
structural_eq!(CommunicationTimeConfig {
    local_time_zone_config,
    telephony,
    sms,
    email,
    whats_app,
});
structural_eq!(LocalTimeZoneConfig {
    default_time_zone,
    local_time_zone_detection,
    local_time_zone_detection_scope,
});
structural_eq!(TimeWindow {
    open_hours,
    restricted_periods,
});
structural_union_eq!(OpenHours { dailyHours });
structural_eq!(TimeRange { start_time, end_time });
structural_union_eq!(RestrictedPeriods { restrictedPeriodList });
structural_eq!(RestrictedPeriod {
    name,
    start_date,
    end_date,
});

// `CommunicationLimitsConfig` and the limits below it.
structural_eq!(CommunicationLimitsConfig {
    all_channel_subtypes,
    instance_limits_handling,
});
structural_union_eq!(CommunicationLimits {
    communicationLimitsList
});
structural_eq!(CommunicationLimit {
    max_count_per_recipient,
    frequency,
    unit,
});
