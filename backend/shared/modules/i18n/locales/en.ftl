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

## Alerts (ticket 23): Alert texts and Playbooks, in email and the app.
## Arguments: $template (Template name), $from / $to (Category names), $waba,
## $date / $deadline (YYYY-MM-DD in the Workspace time zone).
alert-impending-title = Reclassification coming: { $template }
alert-applied-title = Template reclassified: { $template }
alert-impending-summary = Meta plans to move the Template { $template } from { $from } to { $to }.
alert-applied-summary = Meta moved the Template { $template } from { $from } to { $to }.
alert-cost-impact-exact = Estimated cost impact: { $amount } for the last { $days } days ({ $volume } delivered messages × { $gap } per message).
alert-cost-impact-range = Estimated cost impact: { $min } to { $max } for the last { $days } days ({ $volume } delivered messages; price gap { $gap_min } to { $gap_max } per message, depending on the recipient Market).
alert-cost-impact-volume-unknown = Cost impact unknown: the Template volume for the last 30 days is not known yet.
alert-cost-impact-gap-unknown = Cost impact unknown: no Rate Card price gap is available for these Categories.
alert-category-current = its current Category
alert-category-previous = its previous Category
alert-label-what = What happened
alert-label-why = Why it matters
alert-label-next-steps = Next steps
alert-label-open = Open the Alert
alert-email-footer = You receive this email because you own this WABA Watchdog Workspace. WABA Watchdog only analyzes and advises: it never changes anything in your WhatsApp account.
playbook-impending-marketing-what = Meta announced that the Template { $template } (WABA { $waba }) will move from { $from } to Marketing.
playbook-impending-marketing-why = Marketing messages cost more than Utility messages in most Markets. They also count toward Meta's per-user marketing cap, so some of them may not be delivered (Frequency-Cap Failures).
playbook-impending-other-what = Meta announced that the Template { $template } (WABA { $waba }) will move from { $from } to { $to }.
playbook-impending-other-why = The Category sets the price of every message sent with this Template.
playbook-applied-marketing-what = Meta moved the Template { $template } (WABA { $waba }) from { $from } to Marketing. New messages with this Template are billed as Marketing.
playbook-applied-marketing-why = Every message now costs the Marketing rate and counts toward Meta's per-user marketing cap, so some may be blocked as Frequency-Cap Failures. You can appeal within 60 days.
playbook-applied-other-what = Meta moved the Template { $template } (WABA { $waba }) from { $from } to { $to }.
playbook-applied-other-why = The Category sets the price of every message sent with this Template.
playbook-applies-on = Meta applies the change on { $date }.
playbook-applies-unknown = Meta did not say when; such changes usually apply within 24 hours or at the start of next month.
playbook-first-seen = We found this when we first read the Template, so it may have happened before you connected the WABA.
playbook-step-lint-wording = Run a Lint on the Template's wording to find the phrases that read as promotional.
playbook-step-split-promotion = Move any promotional content into a separate Marketing Template, so the transactional message can stay Utility.
playbook-step-review-template = Check the Template, its Category history and its content snapshots.
playbook-step-appeal = If the Template is transactional, appeal the change in WhatsApp Manager by { $deadline }.
playbook-step-resubmit-rewrite = Rewrite the wording so it is clearly transactional and submit it as a new Template.
playbook-step-expect-cost = Expect a higher cost per message and check your Budgets.
playbook-step-watch-frequency-cap = Watch for Frequency-Cap Failures: Meta may block Marketing messages to people who recently received many of them.
playbook-step-confirm-use = No urgent action is needed. Check that the Template still fits how you use it.
playbook-link-template = View Template history
playbook-link-lint = Run a Lint
playbook-link-appeal = Open the Appeal Pack
alert-quality-title = Quality Rating dropped: { $phone }
alert-quality-summary = The Quality Rating of { $phone } went from { $from } to { $to }.
alert-quality-green = high (GREEN)
alert-quality-yellow = medium (YELLOW)
alert-quality-red = low (RED)
alert-quality-unrated = not rated
playbook-quality-yellow-what = The Quality Rating of { $phone } (WABA { $waba }) went from { $from } to { $to }.
playbook-quality-yellow-why = Meta rates quality from how people reacted to your recent messages: blocks, reports and low read rates. A medium rating is a warning. If it falls to low, Meta can stop raising this number's messaging limit or restrict the number.
playbook-quality-red-what = The Quality Rating of { $phone } (WABA { $waba }) went from { $from } to { $to }.
playbook-quality-red-why = A low rating means many people blocked or reported your recent messages. Meta can lower this number's messaging limit or restrict it, so your next messages may not reach your customers.
playbook-quality-first-seen = This was the rating when we first read the Phone Number, so the drop may have happened before you connected the WABA.
playbook-step-review-recent-sends = Find what you sent just before the drop: which Templates, to which lists and how often.
playbook-step-pause-cold-sends = Pause or slow down Marketing messages, above all to people who have not heard from you recently.
playbook-step-check-opt-in = Send only to people who opted in, and make opting out easy (for example with a stop button).
playbook-step-check-quality-insights = In WhatsApp Manager, open Phone numbers, then Insights, to see Meta's quality details for this number.
playbook-step-review-phone-number = Check the Phone Number and its Quality Rating here. This Alert resolves itself when the rating is back.
playbook-link-phone_number = View the Phone Number

## Alert Channels (ticket 25): 'send test' and the footer of Alerts sent to added Channels.
channel-test-title = Test message from WABA Watchdog
channel-test-body = This Channel is set up: Alerts for the Channel “{ $channel }” will arrive here.
channel-test-link = Manage Channels
channel-footer = You receive this Alert because this Channel was added to a WABA Watchdog Workspace. WABA Watchdog only analyzes and advises: it never changes anything in your WhatsApp account.
## Budget Alerts (ticket 32): daily Budget threshold signals from spend.
budget-scope-workspace = your Workspace
budget-scope-waba = WABA { $waba }
budget-conversion-missing = Some Estimated Spend was in another currency without an exchange rate, so it was evaluated in its original currency.
alert-budget-warning-title = Daily Budget nearly reached: { $scope }
alert-budget-warning-summary = Estimated Spend for { $scope } reached { $percent } of its { $date } Budget: { $spent } of { $budget }.
alert-budget-exceeded-title = Daily Budget reached: { $scope }
alert-budget-exceeded-summary = Estimated Spend for { $scope } reached its { $date } Budget: { $spent } of { $budget }.
playbook-budget-warning-what = Estimated Spend for { $scope } reached { $percent } of its daily Budget on { $date }: { $spent } of { $budget }.
playbook-budget-warning-why = At this pace the daily Budget may be exceeded before the day ends. Check what drives today's spend and decide whether to slow down or raise the Budget.
playbook-budget-exceeded-what = Estimated Spend for { $scope } reached its daily Budget on { $date }: { $spent } of { $budget }.
playbook-budget-exceeded-why = Messages sent after the Budget is reached still cost money. Check what drives today's spend and decide whether to pause some sending or raise the Budget.
playbook-step-review-spend = Open Estimated Spend and check the breakdown to see what drove today's spend.
playbook-step-raise-budget = Raise the daily Budget, or slow down sending for the rest of the day.
playbook-link-spend = Open Estimated Spend
playbook-link-budget = Open Budget settings

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = Frequency-Cap Failures spiked: WABA { $waba }
alert-frequency-cap-summary = { $count } messages failed because Meta's per-user Marketing cap blocked them on WABA { $waba } in a { $window }-minute window.
playbook-frequency-cap-what = Many messages on WABA { $waba } failed because Meta's per-user Marketing cap blocked them (Frequency-Cap Failures).
playbook-frequency-cap-why = Meta limits how many Marketing messages each person receives in a short period. When a send reaches that cap, Meta does not deliver the message to that person, so they never see it. This often happens after a Template is reclassified as Marketing or when a campaign sends to many people at once. The window is the status's send time, so a status that arrives late can show an older window.
playbook-step-pause-marketing = Pause or slow down Marketing sends until the spike stops. Frequency-Cap Failures mean Meta blocked these messages as marketing.
playbook-step-wait-for-cap-reset = Wait for the marketing cap window to reset before sending to the same people again. Meta's cap is per person over a short period.
