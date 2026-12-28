// SPDX-License-Identifier: CC0-1.0

//! What a request to a browser session's STREAM address names, and what the LIVE VIEW of a
//! session answers.
//!
//! `StartBrowserSession` announces two addresses per session — the automation stream a client
//! "establish[es] a WebSocket connection to … for sending commands and receiving responses"
//! and the live view stream it connects to "to receive visual updates from the browser
//! session" (source: smithy_query query="shape" shape="AutomationStream,LiveViewStream") — so
//! each is an address a client DIALS. This module is the other half of the live view's address:
//! it reads back the layout the announcement composed
//! ([`crate::state::BrowserSessionStreamRecord::materialized`], whose segments are the ones
//! read here, so the address announced and the address served cannot drift) and renders the
//! frame a connection to it receives.
//!
//! The frame is the session's own screen — the surface its viewport fixes, with its pointer
//! where the OS-level actions performed on it left it ([`crate::state::BrowserSurface`]) — so
//! the live view and `InvokeBrowser`'s `screenshot` show one session rather than two pictures
//! of it. Reading it changes nothing about the session.

use super::browser::{
    AUTOMATION_STREAM_SEGMENT, LIVE_VIEW_STREAM_SEGMENT, STREAM_PATH_PREFIX,
    STREAM_SESSIONS_SEGMENT,
};
use super::{BrowserSessionRecord, BrowserSurface};

/// Which of a session's two streams an address names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserStream {
    /// The bidirectional channel a browser-automation client drives the session over.
    Automation,
    /// The stream an embedded live view reads the session's screen from.
    LiveView,
}

/// The stream of one session a request target addresses: which session, on which browser, and
/// which of its two streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressedBrowserStream {
    /// The browser the session runs on, as the announced address spells it.
    pub browser_identifier: String,
    /// The session the stream belongs to.
    pub session_id: String,
    /// Which stream of it the address names.
    pub stream: BrowserStream,
}

/// The stream `uri` addresses, or `None` for a target that addresses none of them.
///
/// Read off the request TARGET alone, in either the origin form (`/a/b`) or the absolute form
/// (`https://host/a/b`) a request can spell it in, through the tree's one reader for that
/// ([`::service_common::request_path`]); each identifier is decoded the way the protocol's own
/// path-label deserializer decodes one ([`::service_common::percent_decode_path_label`]), so a
/// client that escaped a character of an identifier addresses the same session as one that did
/// not. A target carrying anything beyond the stream's own segment addresses no stream: this
/// plane serves the exact addresses it announced and nothing beneath them.
#[must_use]
pub fn addressed_browser_stream(uri: &str) -> Option<AddressedBrowserStream> {
    let path = ::service_common::request_path(uri).trim_end_matches('/');
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let [prefix, browser, sessions, session, stream] = segments.as_slice() else {
        return None;
    };
    if *prefix != STREAM_PATH_PREFIX || *sessions != STREAM_SESSIONS_SEGMENT {
        return None;
    }
    let stream = match *stream {
        AUTOMATION_STREAM_SEGMENT => BrowserStream::Automation,
        LIVE_VIEW_STREAM_SEGMENT => BrowserStream::LiveView,
        _ => return None,
    };
    let browser_identifier = ::service_common::percent_decode_path_label(browser);
    let session_id = ::service_common::percent_decode_path_label(session);
    if browser_identifier.is_empty() || session_id.is_empty() {
        return None;
    }
    Some(AddressedBrowserStream {
        browser_identifier,
        session_id,
        stream,
    })
}

/// The media type a live view frame is served as: the PNG image of the session's screen, which
/// is the one encoding this emulator renders a browser surface in
/// ([`crate::state::BrowserSurface::render_png`]).
pub const BROWSER_LIVE_VIEW_MEDIA_TYPE: &str = "image/png";

/// The media type the sentence naming no session is served as, so nothing of it is read as
/// markup by whatever opened the address.
pub const BROWSER_LIVE_VIEW_REFUSAL_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// WHAT a connection to `session`'s live view receives a picture of: the screen its viewport
/// fixes and the point its pointer stands at, read off the session itself.
///
/// Kept apart from the encoding below so the image is rendered with no guard on this service's
/// store held: what the frame is OF is a read of the session, while encoding it is work whose
/// size the session's own viewport fixes.
#[must_use]
pub fn browser_live_view_screen(
    session: &BrowserSessionRecord,
) -> (BrowserSurface, Option<(i32, i32)>) {
    (session.surface(), session.input.pointer)
}

/// The frame a connection to that live view receives: the `screen` as it stands right now, with
/// the pointer where the actions performed on the session left it — the same image
/// `InvokeBrowser`'s own `screenshot` action answers with
/// ([`BrowserSessionRecord::screenshot_png`] composes exactly this pair).
///
/// `None` only when the image could not be encoded at the session's own dimensions, which is
/// what a screenshot of such a surface reports too.
#[must_use]
pub fn browser_live_view_frame(screen: (BrowserSurface, Option<(i32, i32)>)) -> Option<Vec<u8>> {
    let (surface, pointer) = screen;
    surface.render_png(pointer)
}

/// What a fetch of a live view address no live session of this emulator stands behind is told:
/// the session that address names is not one a live view can be received from — it was never
/// started here, or it is no longer `READY`.
///
/// The sentence names the session the ADDRESS carries and nothing else this emulator holds, so
/// a fetch neither reports anything of a session it did not address nor enumerates what the
/// account has.
#[must_use]
pub fn browser_live_view_no_session(session_id: &str) -> String {
    format!("No live browser session {session_id} is reachable at this address.\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one layout both halves use: an address composed by the start is read back as the
    /// session it names, for either stream.
    #[test]
    fn an_announced_address_is_read_back_as_the_session_it_names() {
        for (browser, session, stream, segment) in [
            (
                "aws.browser.v1",
                "01M8TWK51Q1MP8J68PP61GMZ2R",
                BrowserStream::Automation,
                "automation",
            ),
            (
                "sim2realprobe_brw_e8540bfc-mcdesbgmji",
                "1a26adc25b80000000000000001",
                BrowserStream::LiveView,
                "live-view",
            ),
        ] {
            let announced = super::super::BrowserSessionStreamRecord::materialized(
                "127.0.0.1:9297",
                browser,
                session,
            );
            let endpoint = match stream {
                BrowserStream::Automation => announced.automation_endpoint,
                BrowserStream::LiveView => announced.live_view_endpoint,
            };
            let case = format!("{browser}/{session}/{segment}");
            let read = addressed_browser_stream(&endpoint).unwrap_or_else(|| {
                panic!("case {case:?}: the announced address {endpoint:?} named no stream")
            });
            assert_eq!(
                read,
                AddressedBrowserStream {
                    browser_identifier: browser.to_string(),
                    session_id: session.to_string(),
                    stream,
                },
                "case {case:?}: {endpoint:?} was read as {read:?}"
            );
        }
    }

    /// Addresses that name no stream of a session: a shorter path, a deeper one, another
    /// trailing segment, and the service's own modelled session routes.
    #[test]
    fn no_other_address_names_a_stream() {
        for target in [
            "/browser-streams/aws.browser.v1/sessions/s1",
            "/browser-streams/aws.browser.v1/sessions/s1/automation/frames",
            "/browser-streams/aws.browser.v1/sessions/s1/recording",
            "/browser-streams/aws.browser.v1/streams/s1/automation",
            "/browser-streams//sessions/s1/automation",
            "/browser-streams/aws.browser.v1/sessions//automation",
            "/browsers/aws.browser.v1/sessions/get?sessionId=s1",
            "/",
        ] {
            let read = addressed_browser_stream(target);
            assert!(
                read.is_none(),
                "case {target:?}: expected no stream address, got {read:?}"
            );
        }
    }
}
