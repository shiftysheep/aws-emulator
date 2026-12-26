// SPDX-License-Identifier: CC0-1.0

//! What a submitted DASH manifest configuration is judged against before an origin endpoint
//! is stored with it: the members that only a DVB-DASH manifest carries against the
//! manifest's own profile list, the fixed `availabilityStartTime` against the granularity
//! and the range that member's own doc states, the UTC timing block's source against the
//! mode beside it, the period triggers against each other, and the minimum update period
//! against the segment target duration the SAME write materialises for the endpoint.
//!
//! The sibling of [`super::manifest_filters`] and [`super::manifest_start_tag`], and the
//! same CLASS of rule: each member's own doc or the model's own
//! `ValidationExceptionType` states a requirement the request boundary cannot express —
//! some relate the member to ANOTHER member of the same manifest, one states a granularity
//! and a range no constraint trait can carry on a timestamp, and one relates a manifest
//! member to a value the write itself settles for the endpoint — so all of them are the
//! handler's to read. Both writers of an endpoint's manifest set (`CreateOriginEndpoint`
//! and `UpdateOriginEndpoint`) read this one reading, so the two cannot disagree about
//! which DASH manifests an endpoint can be stored with.

use super::*;

/// One DASH manifest configuration a request's manifest set carries, with its 0-based
/// position in the request's list — which is what a refusal has to name.
#[derive(Debug, Clone, Copy)]
pub struct SubmittedDashManifest<'a> {
    /// The manifest's position in `DashManifests`.
    pub index: usize,
    /// The configuration the request carried there.
    pub manifest: &'a CreateDashManifestConfiguration,
}

impl SubmittedDashManifest<'_> {
    /// The member path one member INSIDE this manifest is at, as a validation message names
    /// it: the DASH family's request member, the manifest's position (spelled the way
    /// [`element_path`] spells every list element of this service), then the member within
    /// the manifest.
    fn member_path(&self, member: &str) -> String {
        format!(
            "{}.{member}",
            element_path(ManifestFamily::Dash.member(), self.index)
        )
    }
}

/// Every DASH manifest configuration a request's manifest set carries, in the order the
/// request listed them — so a refusal below is a function of the request rather than of
/// which manifest the service happens to read first.
///
/// Read off the one family that declares these members: `Profiles`, `BaseUrls` and
/// `DvbSettings` are members of `CreateDashManifestConfiguration` alone, and
/// `AvailabilityStartTimeConfiguration` likewise, so no other family contributes an entry.
/// A request that carries no DASH manifest at all carries none of them.
pub fn submitted_dash_manifests(
    dash_manifests: Option<&[CreateDashManifestConfiguration]>,
) -> Vec<SubmittedDashManifest<'_>> {
    dash_manifests.map_or_else(Vec::new, |manifests| {
        manifests
            .iter()
            .enumerate()
            .map(|(index, manifest)| SubmittedDashManifest { index, manifest })
            .collect()
    })
}

/// The `DashProfile` value a DASH manifest names to be a DVB-DASH manifest — the only
/// value that enum declares (`smithy_query(query="shape", shape="DashProfile")`), and the
/// profile every member below is documented "for use with" only.
const DVB_DASH_PROFILE: &str = "DVB_DASH";

/// The `ValidationExceptionType` a DASH manifest that carries a DVB-DASH-only member
/// without naming that profile is refused with, from the model's
/// `ValidationExceptionType` enum.
pub const VALIDATION_DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE: &str =
    "DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE";

/// One member a DASH manifest may carry only when it names the DVB-DASH profile: where
/// the member sits inside its structure, what a refusal calls it, and whether a structure
/// carries it.
struct DvbOnlyMember<Carrier> {
    /// The member inside `Carrier`, as a validation message names it (lowerCamel, as on
    /// the wire).
    member: &'static str,
    /// What the member is called in the sentence the refusal states.
    label: &'static str,
    /// Whether a structure carries it.
    present: fn(&Carrier) -> bool,
}

/// The members of ONE base URL that only a DVB-DASH manifest carries, in the order the
/// model declares them.
///
/// Both state the restriction in their own doc: `DashBaseUrl$DvbPriority` is "For use with
/// DVB-DASH profiles only. The priority of this location for servings segments" and
/// `DashBaseUrl$DvbWeight` "For use with DVB-DASH profiles only. The weighting for source
/// locations that have the same priority"
/// (`smithy_query(query="shape", shape="DashBaseUrl")`).
const DVB_ONLY_BASE_URL_MEMBERS: &[DvbOnlyMember<DashBaseUrl>] = &[
    DvbOnlyMember {
        member: "dvbPriority",
        label: "DvbPriority",
        present: |base_url| base_url.dvb_priority.is_some(),
    },
    DvbOnlyMember {
        member: "dvbWeight",
        label: "DvbWeight",
        present: |base_url| base_url.dvb_weight.is_some(),
    },
];

/// The members of the DASH manifest configuration ITSELF that only a DVB-DASH manifest
/// carries, in the order the model declares them.
///
/// `CreateDashManifestConfiguration$DvbSettings` states the restriction in its own doc —
/// "For endpoints that use the DVB-DASH profile only. The font download and error
/// reporting information that you want MediaPackage to pass through to the manifest" — as
/// does the shape it targets ("For endpoints that use the DVB-DASH profile only")
/// (`smithy_query(query="shape", shape="CreateDashManifestConfiguration")`).
const DVB_ONLY_MANIFEST_MEMBERS: &[DvbOnlyMember<CreateDashManifestConfiguration>] =
    &[DvbOnlyMember {
        member: "dvbSettings",
        label: "DvbSettings",
        present: |manifest| manifest.dvb_settings.is_some(),
    }];

/// Whether a DASH manifest configuration names the DVB-DASH profile.
fn names_dvb_dash_profile(manifest: &CreateDashManifestConfiguration) -> bool {
    manifest.profiles.as_ref().is_some_and(|profiles| {
        profiles
            .iter()
            .any(|profile| profile == DVB_DASH_PROFILE)
    })
}

/// The first DVB-DASH-only member one manifest configuration carries, as `(member path
/// inside the manifest, label)`, or `None` when it carries none.
///
/// Walked in the order the model declares the members, so the first one a manifest carries
/// is the one its refusal names: the base URLs' own members (each base URL in list order)
/// before the manifest's own, exactly as `CreateDashManifestConfiguration` declares
/// `BaseUrls` before `DvbSettings`.
fn dvb_only_member(manifest: &CreateDashManifestConfiguration) -> Option<(String, &'static str)> {
    let base_urls = manifest.base_urls.as_deref().unwrap_or_default();
    let in_base_urls = base_urls.iter().enumerate().find_map(|(index, base_url)| {
        let carried = DVB_ONLY_BASE_URL_MEMBERS
            .iter()
            .find(|member| (member.present)(base_url))?;
        Some((
            format!("{}.{}", element_path("baseUrls", index), carried.member),
            carried.label,
        ))
    });
    in_base_urls.or_else(|| {
        DVB_ONLY_MANIFEST_MEMBERS
            .iter()
            .find(|member| (member.present)(manifest))
            .map(|carried| (carried.member.to_string(), carried.label))
    })
}

/// The first DVB-DASH-only member a request carries on a DASH manifest that does not name
/// the DVB-DASH profile, as the modeled `ValidationException` to answer it with, or `None`
/// when every such member sits on a manifest whose `Profiles` name it.
///
/// Each of these members configures something only the DVB-DASH profile puts in the MPD —
/// the subtitle font download and the playback-device error reporting
/// ([`DVB_ONLY_MANIFEST_MEMBERS`]), and a base URL's DVB priority and weighting
/// ([`DVB_ONLY_BASE_URL_MEMBERS`]) — so each is documented for that profile only, and a
/// manifest whose own `Profiles` list does not name it could never emit the value. The
/// model names `DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE` for exactly that
/// combination, so it is refused rather than stored and echoed by every later read. About
/// two members of the SAME request, so both writers of an endpoint's manifest set settle it
/// before the store is consulted.
pub fn dash_dvb_profile_violation(
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        if names_dvb_dash_profile(entry.manifest) {
            return None;
        }
        let (member, label) = dvb_only_member(entry.manifest)?;
        Some(validation_failed(
            &entry.member_path(&member),
            &format!(
                "{label} can only be configured on a DASH manifest whose Profiles include \
                 {DVB_DASH_PROFILE}. To use {label}, add the {DVB_DASH_PROFILE} profile to \
                 the manifest"
            ),
            VALIDATION_DASH_DVB_ATTRIBUTES_WITHOUT_DVB_DASH_PROFILE,
        ))
    })
}

/// The granularity `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime` is
/// required to be on, in seconds: its doc requires an hourly value, "meaning that the
/// minutes, seconds, and fractional seconds must be zero".
const AVAILABILITY_START_TIME_GRANULARITY_SECS: i64 = 3_600;

/// How far in the past the same member is required to be, in seconds: its doc requires a
/// value "at least 14 days before the current time".
const AVAILABILITY_START_TIME_MIN_AGE_SECS: i64 = 14 * 24 * 60 * 60;

/// The member path, relative to its manifest, the union's single member is at.
const FIXED_AVAILABILITY_START_TIME_MEMBER: &str =
    "availabilityStartTimeConfiguration.fixedAvailabilityStartTime";

/// The first fixed availability start time a request carries that the member's own doc
/// does not admit, as the modeled `ValidationException` to answer it with, or `None` when
/// every submitted instant satisfies all three requirements.
///
/// `FixedAvailabilityStartTime` is the instant the DASH MPD's `availabilityStartTime`
/// attribute anchors the presentation timeline to, and its own doc states three
/// requirements no constraint trait can carry on a timestamp: the value "must have hourly
/// granularity, meaning that the minutes, seconds, and fractional seconds must be zero",
/// "must be on or after `2024-01-01T00:00:00Z`" — the same instant the service applies to
/// a manifest that names no block at all
/// ([`DEFAULT_DASH_AVAILABILITY_START_TIME_SECS`]) — and "must be at least 14 days before
/// the current time". A value outside any of them would anchor a timeline the packager
/// could not publish, so it is refused rather than stored and echoed by every later read.
/// Judged against `now`, the instant the write is being made at, exactly as the stored
/// record's own timestamps are.
pub fn dash_availability_start_time_violation(
    now: ::aws_smithy_types::DateTime,
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        let DashAvailabilityStartTimeConfiguration::FixedAvailabilityStartTime(start) = entry
            .manifest
            .availability_start_time_configuration
            .as_ref()?;
        let secs = start.secs();
        let requirement = if secs % AVAILABILITY_START_TIME_GRANULARITY_SECS != 0
            || start.subsec_nanos() != 0
        {
            "Member must have hourly granularity, with zero minutes, seconds and \
             fractional seconds"
        } else if secs < DEFAULT_DASH_AVAILABILITY_START_TIME_SECS {
            "Member must have a value on or after 2024-01-01T00:00:00Z"
        } else if now.secs().saturating_sub(secs) < AVAILABILITY_START_TIME_MIN_AGE_SECS {
            "Member must have a value at least 14 days before the current time"
        } else {
            return None;
        };
        Some(validation_failed(
            &entry.member_path(FIXED_AVAILABILITY_START_TIME_MEMBER),
            &format!("{requirement}. {CHECK_THE_VALUE}"),
            // The model's `ValidationExceptionType` enum names no value for this member,
            // so the refusal carries the value it names for a member that is wrong in a way
            // none of its other values describes — the same one the request boundary
            // reports for a constraint class the enum does not name (see
            // `refusals::validation_exception_type`).
            "MEMBER_INVALID",
        ))
    })
}

/// The one `DashUtcTimingMode` value that carries the UTC time in the manifest itself
/// instead of naming a server for the player to read it from — the DIRECT mode the model's
/// discriminator names. The enum declares `HTTP_HEAD`, `HTTP_ISO`, `HTTP_XSDATE` and this
/// one (`smithy_query(query="shape", shape="DashUtcTimingMode")`), so every OTHER value is
/// a method for fetching the time from a source.
const DIRECT_UTC_TIMING_MODE: &str = "UTC_DIRECT";

/// The member path, relative to its manifest, the UTC timing block is at — the structure
/// that holds both members the rule below relates, which is what its refusal names.
const UTC_TIMING_MEMBER: &str = "utcTiming";

/// The `ValidationExceptionType` a DASH manifest whose timing mode carries the time itself
/// and is given a timing source as well is refused with, from the model's
/// `ValidationExceptionType` enum.
pub const VALIDATION_DIRECT_MODE_WITH_TIMING_SOURCE: &str = "DIRECT_MODE_WITH_TIMING_SOURCE";

/// The `ValidationExceptionType` a DASH manifest whose timing mode reads the time from a
/// source it was given none of is refused with, from the same enum.
pub const VALIDATION_TIMING_SOURCE_MISSING: &str = "TIMING_SOURCE_MISSING";

/// The first UTC timing block a request carries whose timing mode and timing source
/// disagree, as the modeled `ValidationException` to answer it with, or `None` when every
/// submitted block names a source exactly when its mode needs one.
///
/// `DashUtcTiming` tells a player how to synchronise to UTC wall-clock time, and its two
/// members answer that together: `TimingSource` is "the method that the player uses to
/// synchronize to coordinated universal time (UTC) wall clock time", so a mode that reads
/// the time from a source cannot be served without one, and the one mode that publishes the
/// time in the MPD itself ([`DIRECT_UTC_TIMING_MODE`]) has nothing to read a source for.
/// The model names a discriminator for each half — `TIMING_SOURCE_MISSING` and
/// `DIRECT_MODE_WITH_TIMING_SOURCE` — so a block whose halves disagree is refused rather
/// than stored and echoed by every later read. A block that names no mode at all relates
/// nothing, so this rule constrains neither of its members.
pub fn dash_utc_timing_violation(
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        let timing = entry.manifest.utc_timing.as_ref()?;
        let mode = timing.timing_mode.as_deref()?;
        let names_source = timing.timing_source.is_some();
        let (requirement, exception_type) = if mode == DIRECT_UTC_TIMING_MODE {
            names_source.then_some((
                "Member must not name a timing source when its timing mode carries the UTC \
                 time in the manifest itself",
                VALIDATION_DIRECT_MODE_WITH_TIMING_SOURCE,
            ))
        } else {
            (!names_source).then_some((
                "Member must name a timing source when its timing mode reads the UTC time \
                 from one",
                VALIDATION_TIMING_SOURCE_MISSING,
            ))
        }?;
        Some(validation_failed(
            &entry.member_path(UTC_TIMING_MEMBER),
            &format!("{requirement}. {CHECK_THE_VALUE}"),
            exception_type,
        ))
    })
}

/// The `DashPeriodTrigger` value that names no trigger at all — "Leave this value empty to
/// indicate that the manifest is contained all in one period"
/// (`smithy_query(query="shape", shape="DashPeriodTrigger")` declares `AVAILS`,
/// `DRM_KEY_ROTATION`, `SOURCE_CHANGES`, `SOURCE_DISRUPTIONS` and this one).
const PERIOD_TRIGGER_NONE: &str = "NONE";

/// The member path, relative to its manifest, the period trigger list is at.
const PERIOD_TRIGGERS_MEMBER: &str = "periodTriggers";

/// The `ValidationExceptionType` a period trigger list that asks for one period and for a
/// period break at once is refused with, from the model's `ValidationExceptionType` enum.
pub const VALIDATION_PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES: &str =
    "PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES";

/// The first period trigger list a request carries that names no trigger together with a
/// trigger, as the modeled `ValidationException` to answer it with, or `None` when every
/// submitted list either names [`PERIOD_TRIGGER_NONE`] alone or names it not at all.
///
/// `PeriodTriggers` is the set of events the packager starts a new MPD period at, and
/// `NONE` is the member's way of spelling "no event at all" — the manifest is "contained
/// all in one period". A list that names it beside a trigger therefore asks for one period
/// and for a period break at the same time, which is why the model names
/// `PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES`, so it is refused rather than
/// stored and echoed by every later read.
pub fn dash_period_triggers_violation(
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        let triggers = entry.manifest.period_triggers.as_deref()?;
        let names_none = triggers.iter().any(|trigger| trigger == PERIOD_TRIGGER_NONE);
        let names_a_trigger = triggers.iter().any(|trigger| trigger != PERIOD_TRIGGER_NONE);
        (names_none && names_a_trigger).then(|| {
            validation_failed(
                &entry.member_path(PERIOD_TRIGGERS_MEMBER),
                &format!(
                    "Member must not name {PERIOD_TRIGGER_NONE} together with another \
                     period trigger. {CHECK_THE_VALUE}"
                ),
                VALIDATION_PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES,
            )
        })
    })
}

/// The member path, relative to its manifest, the minimum update period is at.
const MIN_UPDATE_PERIOD_MEMBER: &str = "minUpdatePeriodSeconds";

/// The `ValidationExceptionType` a minimum update period shorter than the endpoint's
/// segment target duration is refused with, from the model's `ValidationExceptionType`
/// enum.
pub const VALIDATION_UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION: &str =
    "UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION";

/// The minimum update period MediaPackage applies to a DASH manifest configuration
/// submitted without one — the value the recorded service reports for such a manifest,
/// inside the member's modelled `@range(1, 3600)`.
///
/// The member carries no `@default` trait and its doc names no value, so what the service
/// applies is settled by what it answers. The applied period is NOT judged against the
/// endpoint's segment target duration the way a SUBMITTED one is
/// ([`dash_min_update_period_violation`]): the recorded service reports this period beside
/// the segment duration it applies itself, so the rule is about the value a request names.
pub const DEFAULT_DASH_MIN_UPDATE_PERIOD_SECONDS: i32 = 2;

/// The minimum buffer time MediaPackage applies to a DASH manifest configuration submitted
/// without one — the value the recorded service reports for such a manifest, inside the
/// member's modelled `@range(0, 3600)`; the member carries no `@default` trait and its doc
/// ("minimum amount of content (in seconds) that a player must keep available in the
/// buffer") names no value, so this comes from what the service answers.
pub const DEFAULT_DASH_MIN_BUFFER_TIME_SECONDS: i32 = 5;

/// The segment template format MediaPackage applies to a DASH manifest configuration
/// submitted without one. `DashSegmentTemplateFormat` declares exactly one value —
/// `NUMBER_WITH_TIMELINE`, "the `$Number$` variable is used in the `media` URL [and] a full
/// `SegmentTimeline` object is presented in each `SegmentTemplate`" — so it is the only
/// format a manifest can be packaged in, named or not.
pub const DEFAULT_DASH_SEGMENT_TEMPLATE_FORMAT: &str = "NUMBER_WITH_TIMELINE";

/// The manifest layout MediaPackage applies to a DASH manifest configuration submitted
/// without a `Compactness`. The model states the default inside the member's own doc: of
/// the two values `DashCompactness` declares, "`STANDARD` indicates a default manifest,
/// which is compacted [and] `NONE` indicates a full manifest".
pub const DEFAULT_DASH_COMPACTNESS: &str = "STANDARD";

/// How MediaPackage represents the audio timeline of a DASH manifest configuration
/// submitted without an `AudioTimelinePattern`. Of the two values
/// `DashAudioTimelinePattern` declares, `PATTERNED` is the opt-in that "reduces manifest
/// size by expressing repeating segment durations as a pattern", and `NONE` is the
/// explicit timeline that "lists each audio segment" — the one the recorded service
/// reports for a manifest that asked for neither.
pub const DEFAULT_DASH_AUDIO_TIMELINE_PATTERN: &str = "NONE";

/// The period triggers MediaPackage applies to a DASH manifest configuration submitted
/// without a `PeriodTriggers` list — every trigger that breaks the manifest into periods,
/// in the order `DashPeriodTrigger` declares them, which is what the recorded service
/// reports for such a manifest. The one value left out is `NONE`, the value that asks for
/// a manifest "contained all in one period" and which the model refuses beside any other
/// ([`dash_period_triggers_violation`]).
pub const DEFAULT_DASH_PERIOD_TRIGGERS: &[&str] = &[
    "AVAILS",
    "DRM_KEY_ROTATION",
    "SOURCE_CHANGES",
    "SOURCE_DISRUPTIONS",
];

/// `submitted`, or the service's own value for a DASH manifest member that names none.
fn dash_default(submitted: Option<String>, applied: &str) -> Option<String> {
    Some(submitted.unwrap_or_else(|| applied.to_string()))
}

/// The segment template format a stored DASH manifest reports.
pub fn materialized_dash_segment_template_format(submitted: Option<String>) -> Option<String> {
    dash_default(submitted, DEFAULT_DASH_SEGMENT_TEMPLATE_FORMAT)
}

/// The manifest compactness a stored DASH manifest reports.
pub fn materialized_dash_compactness(submitted: Option<String>) -> Option<String> {
    dash_default(submitted, DEFAULT_DASH_COMPACTNESS)
}

/// The audio timeline pattern a stored DASH manifest reports.
pub fn materialized_dash_audio_timeline_pattern(submitted: Option<String>) -> Option<String> {
    dash_default(submitted, DEFAULT_DASH_AUDIO_TIMELINE_PATTERN)
}

/// The minimum update period a stored DASH manifest reports.
pub fn materialized_dash_min_update_period_seconds(submitted: Option<i32>) -> Option<i32> {
    Some(submitted.unwrap_or(DEFAULT_DASH_MIN_UPDATE_PERIOD_SECONDS))
}

/// The minimum buffer time a stored DASH manifest reports.
pub fn materialized_dash_min_buffer_time_seconds(submitted: Option<i32>) -> Option<i32> {
    Some(submitted.unwrap_or(DEFAULT_DASH_MIN_BUFFER_TIME_SECONDS))
}

/// The period triggers a stored DASH manifest reports: the submitted list, or the
/// triggers the service applies to a manifest configuration that named none.
pub fn materialized_dash_period_triggers(submitted: Option<Vec<String>>) -> Option<Vec<String>> {
    Some(submitted.unwrap_or_else(|| {
        DEFAULT_DASH_PERIOD_TRIGGERS
            .iter()
            .map(|trigger| (*trigger).to_string())
            .collect()
    }))
}

/// The first minimum update period a request carries that is shorter than the endpoint's
/// segment target duration, as the modeled `ValidationException` to answer it with, or
/// `None` when every submitted period is at least that long.
///
/// `MinUpdatePeriodSeconds` is the "minimum amount of time (in seconds) that the player
/// should wait before requesting updates to the manifest", and a refetch can only ever
/// reveal new content once a whole segment has been packaged, so a period shorter than the
/// endpoint's segment target duration asks every player to refetch a manifest that cannot
/// have changed — which is why the model names
/// `UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION`. The duration compared against is the one
/// the SAME write materialises for the endpoint
/// ([`materialized_segment_duration_seconds`]), whether the request named it or the service
/// applied its own, exactly as [`start_tag_time_offset_violation`] reads it, so a refused
/// period and a stored one cannot disagree about the endpoint's segment duration.
pub fn dash_min_update_period_violation(
    segment_duration_seconds: i32,
    submitted: &[SubmittedDashManifest<'_>],
) -> Option<ValidationException> {
    submitted.iter().find_map(|entry| {
        let period = entry.manifest.min_update_period_seconds?;
        (period < segment_duration_seconds).then(|| {
            validation_failed(
                &entry.member_path(MIN_UPDATE_PERIOD_MEMBER),
                &format!(
                    "Member must have value greater than or equal to the segment target \
                     duration. {CHECK_THE_VALUE}"
                ),
                VALIDATION_UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION,
            )
        })
    })
}
