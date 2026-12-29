// SPDX-License-Identifier: CC0-1.0

//! WHICH capability set an attendee created WITHOUT a `Capabilities` member receives —
//! stated once for the three operations that create attendees (`CreateAttendee`,
//! `BatchCreateAttendee` and `CreateMeetingWithAttendees` all resolve an absent set through
//! [`super::admit_attendee`]).
//!
//! The resolution is a function of the meeting's `MeetingFeatures` alone: the defaults are
//! the meeting's own, so two attendees admitted to one meeting with no set of their own hold
//! the same one, whichever route created them.

use super::*;

/// The capabilities an attendee created without any gets, for a meeting with `features`.
///
/// The rule, one axis at a time: the default is the STRONGEST value the meeting leaves
/// available on that axis — `SendReceive` for an axis whose effective maximum resolution is
/// a resolution, `None` for an axis the meeting caps at `None`, since `AttendeeCapabilities`
/// documents that a meeting capping an axis at `None` rejects every request asking to send
/// or receive that medium ([`super::capability_problem`]) — and the VIDEO default is then
/// raised to the least value the resolved content default requires, because "content
/// `SendReceive` requires video to be at least `Receive`".
///
/// That raise is the case the model states outright: "If meeting features is defined as
/// `Video:MaxResolution:None` but `Content:MaxResolution` is defined as something other than
/// `None` and attendee capabilities are not defined in the API request, then the default
/// attendee video capability is set to `Receive` and attendee content capability is set to
/// `SendReceive`." The three other configurations follow from the same two steps: a meeting
/// that caps NEITHER axis at `None` defaults all three members to `SendReceive`, a meeting
/// capping only content takes content to `None` beside `SendReceive` video, and a meeting
/// capping both takes video to `None` as well — content asks for nothing there, so nothing
/// requires video to receive.
///
/// `Audio` is `SendReceive` for every meeting: `MeetingFeaturesConfiguration` caps no audio
/// medium (`AudioFeatures` carries only `EchoReduction`), so no feature of a meeting takes
/// the documented default of "send and receive capabilities on all media channels"
/// (`CreateAttendeeRequest$Capabilities`) away from that member.
pub fn default_capabilities(
    features: Option<&MeetingFeaturesConfiguration>,
) -> AttendeeCapabilities {
    let video_available = video_max_resolution(features) != RESOLUTION_NONE;
    let content_available = content_max_resolution(features) != RESOLUTION_NONE;
    let content = if content_available {
        CAPABILITY_SEND_RECEIVE
    } else {
        CAPABILITY_NONE
    };
    let video = if video_available {
        CAPABILITY_SEND_RECEIVE
    } else if receives(content) {
        // Documented: content `SendReceive` requires video to be at least `Receive`.
        CAPABILITY_RECEIVE
    } else {
        CAPABILITY_NONE
    };
    AttendeeCapabilities {
        audio: CAPABILITY_SEND_RECEIVE.to_string(),
        video: video.to_string(),
        content: content.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{ContentFeatures, VideoFeatures};

    /// The values of the model's `VideoResolution` enum, with the absent member beside them
    /// (`smithy_query(query="shape",shape="VideoResolution",
    /// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`
    /// -> `None | HD | FHD`).
    const VIDEO_RESOLUTIONS: &[Option<&str>] = &[None, Some("None"), Some("HD"), Some("FHD")];

    /// The values of the model's `ContentResolution` enum, from the same query
    /// (-> `None | FHD | UHD`), with the absent member beside them.
    const CONTENT_RESOLUTIONS: &[Option<&str>] = &[None, Some("None"), Some("FHD"), Some("UHD")];

    /// A configuration naming the maximum resolutions the arguments carry and nothing else;
    /// no configuration at all when neither axis names one, which is what a meeting created
    /// without features holds ([`super::super::configured_meeting_features`]).
    fn configuration(
        video_resolution: Option<&str>,
        content_resolution: Option<&str>,
    ) -> Option<MeetingFeaturesConfiguration> {
        if video_resolution.is_none() && content_resolution.is_none() {
            return None;
        }
        Some(MeetingFeaturesConfiguration {
            audio: None,
            video: video_resolution.map(|resolution| VideoFeatures {
                max_resolution: Some(resolution.to_string()),
            }),
            content: content_resolution.map(|resolution| ContentFeatures {
                max_resolution: Some(resolution.to_string()),
            }),
            attendee: None,
        })
    }

    /// One row of the table below: the case, the two maximum resolutions the meeting names
    /// (`None` for an axis that names none) and the expected `Audio`/`Video`/`Content`.
    type Row = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        [&'static str; 3],
    );

    /// The resolved set as a triple, so a row reads in the order the shape declares.
    fn triple(resolved: &AttendeeCapabilities) -> [&str; 3] {
        [&resolved.audio, &resolved.video, &resolved.content]
    }

    /// RULE: per axis, the default is the strongest capability the meeting's maximum
    /// resolution for that axis leaves available, with video raised to `Receive` when the
    /// resolved content default needs video reception.
    ///
    /// The table is the whole product of the two published resolution enums with the absent
    /// member of each axis, so every configuration that moves either axis is a row — not only
    /// the one the documentation spells out.
    #[test]
    fn the_defaults_are_the_strongest_capability_each_axis_leaves_available() {
        // (case, Video.MaxResolution, Content.MaxResolution, expected Audio/Video/Content).
        let cases: &[Row] = &[
            (
                "no MeetingFeatures at all",
                None,
                None,
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "the documented default content resolution, video left absent",
                None,
                Some("FHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "the top content resolution, video left absent",
                None,
                Some("UHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "content capped at None, video left absent",
                None,
                Some("None"),
                ["SendReceive", "SendReceive", "None"],
            ),
            (
                "the documented default video resolution, content left absent",
                Some("HD"),
                None,
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "both documented default resolutions, stated explicitly",
                Some("HD"),
                Some("FHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "the documented default video resolution beside the top content resolution",
                Some("HD"),
                Some("UHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "content capped at None beside the default video resolution",
                Some("HD"),
                Some("None"),
                ["SendReceive", "SendReceive", "None"],
            ),
            (
                "the top video resolution, content left absent",
                Some("FHD"),
                None,
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "the top video resolution beside the default content resolution",
                Some("FHD"),
                Some("FHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "the top resolution of both axes",
                Some("FHD"),
                Some("UHD"),
                ["SendReceive", "SendReceive", "SendReceive"],
            ),
            (
                "content capped at None beside the top video resolution",
                Some("FHD"),
                Some("None"),
                ["SendReceive", "SendReceive", "None"],
            ),
            (
                // The case `AttendeeCapabilities` spells out, with the content resolution
                // left to its documented default.
                "video capped at None, content left absent",
                Some("None"),
                None,
                ["SendReceive", "Receive", "SendReceive"],
            ),
            (
                // The same case, with the content resolution named.
                "video capped at None beside the default content resolution",
                Some("None"),
                Some("FHD"),
                ["SendReceive", "Receive", "SendReceive"],
            ),
            (
                "video capped at None beside the top content resolution",
                Some("None"),
                Some("UHD"),
                ["SendReceive", "Receive", "SendReceive"],
            ),
            (
                "both axes capped at None",
                Some("None"),
                Some("None"),
                ["SendReceive", "None", "None"],
            ),
        ];

        // The table covers the whole product, so no configuration of either axis is missing.
        assert_eq!(
            cases.len(),
            VIDEO_RESOLUTIONS.len() * CONTENT_RESOLUTIONS.len(),
            "the table must span every pair of published resolutions and the absent member \
             of each axis, got {} rows for {} pairs",
            cases.len(),
            VIDEO_RESOLUTIONS.len() * CONTENT_RESOLUTIONS.len()
        );

        for (case, video_resolution, content_resolution, expected) in cases {
            let features = configuration(*video_resolution, *content_resolution);
            let resolved = default_capabilities(features.as_ref());
            assert_eq!(
                triple(&resolved),
                *expected,
                "case {case:?}: expected the documented defaults {expected:?}, got {:?}",
                triple(&resolved)
            );
        }
    }

    /// RULE (the same one, as the invariants it has to keep): a default never asks for a
    /// medium the meeting caps at `None`, except the video `Receive` the documentation
    /// prescribes to carry a content default of `SendReceive`; and the resolved set always
    /// satisfies the co-requirement that content reception needs video reception, so an
    /// attendee created without a set is never admitted holding one an update of the same
    /// set would be refused for.
    #[test]
    fn the_defaults_satisfy_the_documented_corner_cases() {
        for video_resolution in VIDEO_RESOLUTIONS {
            for content_resolution in CONTENT_RESOLUTIONS {
                let features = configuration(*video_resolution, *content_resolution);
                let resolved = default_capabilities(features.as_ref());
                let case = format!(
                    "Video:MaxResolution:{video_resolution:?}, \
                     Content:MaxResolution:{content_resolution:?}"
                );

                if content_max_resolution(features.as_ref()) == RESOLUTION_NONE {
                    assert!(
                        !sends_or_receives(&resolved.content),
                        "case {case:?}: a meeting capping content at None must not default \
                         content to a value asking for that medium, got {:?}",
                        resolved.content
                    );
                }
                if receives(&resolved.content) {
                    assert!(
                        receives(&resolved.video),
                        "case {case:?}: content {:?} requires video to be at least Receive, \
                         got {:?}",
                        resolved.content,
                        resolved.video
                    );
                }
                if video_max_resolution(features.as_ref()) == RESOLUTION_NONE {
                    let expected = if receives(&resolved.content) {
                        CAPABILITY_RECEIVE
                    } else {
                        CAPABILITY_NONE
                    };
                    assert_eq!(
                        resolved.video, expected,
                        "case {case:?}: a meeting capping video at None defaults video to \
                         {expected:?} — Receive only where it carries content reception — \
                         got {:?}",
                        resolved.video
                    );
                }
                assert_eq!(
                    resolved.audio, CAPABILITY_SEND_RECEIVE,
                    "case {case:?}: no meeting feature caps audio, so the audio default \
                     stays {CAPABILITY_SEND_RECEIVE:?}, got {:?}",
                    resolved.audio
                );
            }
        }
    }
}
