// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules its siblings and the owning crates
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: ONE invocation of ONE `python3.x` function whose deployment package ships
//! nothing but its handler module, making an AWS SDK call to each of three destination services
//! whose wires differ — Amazon SNS (`awsQuery`), Amazon SQS (`awsJson1_0`) and EventBridge
//! (`awsJson1_1`) — with each row asserting both what the SDK gave the handler and what the
//! destination held afterwards, and with the execution role's policies deciding which call was
//! served and which was refused with the destination's own authorization code.
//!
//! Who holds those rules now, each over a table of its own:
//!
//! * the SDK being on a package-only handler's import path, and the publication reaching every
//!   subscriber of the topic — [`crate::lambda_handler_publish_reaches_every_topic_subscriber`]
//!   and [`crate::lambda_in_function_sns_publish_client_forms`], the latter over the client forms
//!   a handler may build;
//! * the queue call and the policy shapes that decide it —
//!   [`crate::lambda_in_function_sqs_authorization`], which drives the whole table this file
//!   drove one row of;
//! * the EventBridge call, its authorization and a package carrying no SDK of its own —
//!   [`crate::lambda_in_function_events_authorization`];
//! * the granularity of one publication's decision and the text it carries — the AWS Lambda
//!   crate's own `handler_notification_fan_out`; the publication's refusal wording — the
//!   EventBridge crate's own `handler_execution_role_publication`.
//!
//! What is knowingly given up: those three calls made from a SINGLE invocation rather than from
//! three, i.e. one handler binding three protocols in one run. Every protocol binding, every
//! authorization decision and every destination effect is still asserted by the suites above.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace and every router suite, and the x86-64 release refuses to link
//! a binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release, so the gate refuses every fix until that reach comes down.
//! A second driving of rules siblings already pin over wider tables is where the reach is bought
//! most cheaply, which is why so many files beside this one are husks too. It asserts nothing, on
//! purpose, and is to be removed by any change that can delete a path.
