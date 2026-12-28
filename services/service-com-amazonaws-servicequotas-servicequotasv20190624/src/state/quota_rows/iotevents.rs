// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Events's published default-quota catalog.

use super::*;

/// AWS IoT Events's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotevents` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotevents` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the sentence published under
/// it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names, so those rows are left to the default-quota-set gap
/// rather than published under another quota's code.
///
/// This service words a plane of the account as `for this account` and a plane of one model
/// as what is allowed IN that model, and one of its sentences carries no closing stop: the
/// rows below carry the sentence published under their own code as it is published, stop or
/// no stop.
pub(in crate::state) fn iotevents_quotas() -> Vec<QuotaRow> {
    vec![
        // The STATE plane of one detector model: what the model itself may hold.
        quota("States per detector model", 20.0)
            .code("L-0B548925")
            .describe("The maximum number of states allowed in a detector model."),
        // The ALARM MODEL and DETECTOR MODEL planes of the account, and the analyses of a
        // detector model that may be running at once.
        quota("Maximum alarm models per account", 200.0)
            .code("L-134442DD")
            .describe("The maximum number of alarm models for this account."),
        quota("Number of detector model analyses in RUNNING status", 10.0)
            .code("L-18935129")
            .describe(
                "The maximum number of detector model analyses in RUNNING status for this \
                 account.",
            ),
        quota("Detector models", 50.0)
            .code("L-279A67DA")
            .describe("The maximum number of Detector models for this account."),
        // The recipients ONE notification action of an alarm model may name, whose
        // published sentence carries no closing stop.
        quota(
            "Maximum number of recipients per notification action in an alarm model",
            10.0,
        )
        .code("L-DE2C2CBE")
        .describe(
            "The maximum number of recipients that can be specified in a notification action \
             in an alarm model",
        ),
        // The INPUT plane of the account, at the limit a source available here states for
        // its code, described by the form this service words an account plane with — the
        // sentence its sourced account rows carry around their own plane.
        quota("Inputs", 50.0)
            .code("L-C031B6B8")
            .describe("The maximum number of inputs for this account."),
        // The STATE VARIABLES one detector model DEFINITION may declare: a plane of the
        // model rather than of the account, so the row carries the form this service words a
        // model plane with (`L-0B548925`, what is allowed IN a detector model) around what
        // its own name counts, and it is replaced the moment its own sentence can be sourced
        // (see the module header).
        quota("State variables per detector model definition", 50.0)
            .code("L-46EA5101")
            .describe("The maximum number of state variables allowed in a detector model."),
        // The TRIGGER EXPRESSIONS plane and the ALARM message rate, each at the limit a
        // source available here states for its code. Neither plane's own sentence is among
        // that data and neither is a plane this service's sourced sentences word — one is
        // counted on no plane those sentences name, the other is a RATE this service
        // publishes no sourced row of — so both publish none rather than a wording chosen
        // here. The WINDOW the message rate is published over is not among that data either,
        // so the row publishes none rather than one named in this file.
        quota("Trigger expressions", 20.0).code("L-BE1D061A"),
        quota("Maximum messages per alarm per second", 10.0).code("L-C4A5E0B8"),
        // The shortest timer a detector model may set, which this service publishes MEASURED
        // in seconds and as a limit that cannot be raised.
        //
        // SOURCE: the "Quotas" chapter of the AWS IoT Events Developer Guide, whose timer
        // row states that a timer's duration is at least this many seconds and that the
        // limit is fixed.
        quota("Minimum timer duration", 60.0)
            .code("L-D86BAB00")
            .unit("Seconds")
            .fixed(),
    ]
}
