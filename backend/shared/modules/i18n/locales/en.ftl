## Catalog: en (source of truth). Every other locale must have exactly these keys.
## Never translate: SaaS Template, Slack, Discord, Telegram.

test-notification-title = Test notification from SaaS Template
test-notification-body = This is a test notification for the { $workspace } workspace. Notifications for this workspace will arrive in this channel.
notification-open-dashboard = Open dashboard
unread-notification-count =
    { $count ->
        [one] { $count } unread notification
       *[other] { $count } unread notifications
    }
login-code-subject = { $code } is your SaaS Template sign-in code
login-code-body =
    Your sign-in code for SaaS Template is { $code }.

    Enter it on the sign-in page within { $minutes } minutes. The code works once.

    If you did not ask for this code, you can ignore this email. Nobody can sign in without it. We will never ask you to share it.
