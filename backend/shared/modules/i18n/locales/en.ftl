## Catalog: en (source of truth). Every other locale must have exactly these keys.
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = Test notification from WABA Watchdog
test-notification-body = This is a test notification for the { $workspace } workspace. Alerts about your WABAs will arrive in this channel.
notification-open-dashboard = Open dashboard
open-alert-count =
    { $count ->
        [one] { $count } open Alert
       *[other] { $count } open Alerts
    }
login-code-subject = { $code } is your WABA Watchdog sign-in code
login-code-body =
    Your sign-in code for WABA Watchdog is { $code }.

    Enter it on the sign-in page within { $minutes } minutes. The code works once.

    If you did not ask for this code, you can ignore this email. Nobody can sign in without it. We will never ask you to share it.
