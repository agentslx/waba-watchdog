## Catalog: zh-CN. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = 来自 WABA Watchdog 的测试通知
test-notification-body = 这是 { $workspace } 工作区的测试通知。有关您的 WABA 的告警将发送到此频道。
notification-open-dashboard = 打开控制台
open-alert-count = { $count } 条未处理告警
login-code-subject = { $code } 是您的 WABA Watchdog 登录验证码
login-code-body =
    您的 WABA Watchdog 登录验证码为 { $code }。

    请在 { $minutes } 分钟内在登录页面输入。该验证码仅可使用一次。

    如果您没有申请此验证码，请忽略本邮件。没有验证码，任何人都无法登录。我们绝不会要求您提供验证码。

## 告警（ticket 23）：邮件和应用中的告警文本与 Playbook。
alert-impending-title = 即将重新分类：{ $template }
alert-applied-title = 模板已重新分类：{ $template }
alert-impending-summary = Meta 计划将模板 { $template } 从 { $from } 调整为 { $to }。
alert-applied-summary = Meta 已将模板 { $template } 从 { $from } 调整为 { $to }。
alert-cost-impact-exact = 预计成本影响：最近 { $days } 天为 { $amount }（已送达 { $volume } 条消息 × 每条 { $gap }）。
alert-cost-impact-range = 预计成本影响：最近 { $days } 天为 { $min } 至 { $max }（已送达 { $volume } 条消息；每条价差为 { $gap_min } 至 { $gap_max }，取决于接收方 Market）。
alert-cost-impact-volume-unknown = 成本影响未知：尚不知道该 Template 最近 30 天的发送量。
alert-cost-impact-gap-unknown = 成本影响未知：Rate Card 中没有这两个 Category 的价差。
alert-category-current = 当前类别
alert-category-previous = 原类别
alert-label-what = 发生了什么
alert-label-why = 影响
alert-label-next-steps = 后续步骤
alert-label-open = 打开告警
alert-email-footer = 您收到此邮件，是因为您是该 WABA Watchdog 工作区的所有者。WABA Watchdog 只做分析和建议，绝不会更改您 WhatsApp 账户中的任何内容。
playbook-impending-marketing-what = Meta 已宣布，模板 { $template }（WABA { $waba }）将从 { $from } 调整为 Marketing。
playbook-impending-marketing-why = 在大多数市场中，Marketing 消息的费用高于 Utility 消息。这些消息还会计入 Meta 的单用户营销消息上限，因此部分消息可能无法送达（频次上限导致的发送失败）。
playbook-impending-other-what = Meta 已宣布，模板 { $template }（WABA { $waba }）将从 { $from } 调整为 { $to }。
playbook-impending-other-why = 类别决定了使用此模板发送的每条消息的价格。
playbook-applied-marketing-what = Meta 已将模板 { $template }（WABA { $waba }）从 { $from } 调整为 Marketing。使用此模板的新消息将按 Marketing 计费。
playbook-applied-marketing-why = 现在每条消息都按 Marketing 费率计费，并计入 Meta 的单用户营销消息上限，部分消息可能因频次上限而发送失败。您可在 60 天内提出申诉。
playbook-applied-other-what = Meta 已将模板 { $template }（WABA { $waba }）从 { $from } 调整为 { $to }。
playbook-applied-other-why = 类别决定了使用此模板发送的每条消息的价格。
playbook-applies-on = Meta 将于 { $date } 生效此调整。
playbook-applies-unknown = Meta 未说明生效时间；此类调整通常在 24 小时内或下月初生效。
playbook-first-seen = 这是我们首次读取该模板时发现的，可能发生在您连接该 WABA 之前。
playbook-step-lint-wording = 使用 Lint 检查模板文案，找出带有推广意味的措辞。
playbook-step-split-promotion = 将推广内容移到单独的 Marketing 模板中，让交易类消息保持 Utility 类别。
playbook-step-review-template = 查看该模板、其类别历史和内容快照。
playbook-step-appeal = 如果该模板属于交易类消息，请在 { $deadline } 前通过 WhatsApp Manager 对此调整提出申诉。
playbook-step-resubmit-rewrite = 将文案改写为明确的交易类内容，并作为新模板提交。
playbook-step-expect-cost = 预计每条消息的费用会上升，请检查您的预算。
playbook-step-watch-frequency-cap = 关注频次上限导致的发送失败：对于近期已收到较多 Marketing 消息的用户，Meta 可能会拦截新的 Marketing 消息。
playbook-step-confirm-use = 无需紧急处理。请确认该模板仍符合您的使用方式。
playbook-link-template = 查看模板历史
playbook-link-lint = 用 Lint 检查
playbook-link-appeal = 打开申诉材料包
alert-quality-title = 质量评级下降：{ $phone }
alert-quality-summary = { $phone } 的质量评级从{ $from }变为{ $to }。
alert-quality-green = 高 (GREEN)
alert-quality-yellow = 中 (YELLOW)
alert-quality-red = 低 (RED)
alert-quality-unrated = 尚未评级
playbook-quality-yellow-what = { $phone }（WABA { $waba }）的质量评级从{ $from }变为{ $to }。
playbook-quality-yellow-why = Meta 根据用户对您近期消息的反应来评定质量，包括屏蔽、举报和较低的已读率。中等评级是一个警示：如果继续降为低，Meta 可能停止提高该号码的消息发送上限，或对该号码加以限制。
playbook-quality-red-what = { $phone }（WABA { $waba }）的质量评级从{ $from }变为{ $to }。
playbook-quality-red-why = 低评级说明很多用户屏蔽或举报了您近期的消息。Meta 可能降低该号码的消息发送上限或对其加以限制，您接下来的消息可能无法送达客户。
playbook-quality-first-seen = 这是我们首次读取该电话号码时的评级，下降可能发生在您连接该 WABA 之前。
playbook-step-review-recent-sends = 查看下降前不久发送的内容：使用了哪些模板、发给了哪些名单、发送频率如何。
playbook-step-pause-cold-sends = 暂停或放缓 Marketing 消息，尤其是发给近期没有联系过的用户的消息。
playbook-step-check-opt-in = 只向已同意接收消息的用户发送，并让用户能方便地退订（例如提供停止接收按钮）。
playbook-step-check-quality-insights = 在 WhatsApp Manager 中依次打开“电话号码”和“洞察”，查看 Meta 对该号码的质量详情。
playbook-step-review-phone-number = 在此查看该电话号码及其质量评级。评级恢复后，此提醒会自动解决。
playbook-link-phone_number = 查看电话号码

## Alert Channels (ticket 25)
channel-test-title = 来自 WABA Watchdog 的测试消息
channel-test-body = 此渠道已设置完成：渠道“{ $channel }”的告警将发送到这里。
channel-test-link = 管理渠道
channel-footer = 您收到此告警，是因为此渠道已添加到某个 WABA Watchdog 工作区。WABA Watchdog 只做分析和建议，绝不会更改您 WhatsApp 账户中的任何内容。
## Budget Alerts (ticket 32)
budget-scope-workspace = 您的 Workspace
budget-scope-waba = WABA { $waba }
budget-conversion-missing = 部分预估支出使用其他货币且没有汇率，因此按原货币评估。
alert-budget-warning-title = 每日预算接近上限：{ $scope }
alert-budget-warning-summary = { $scope } 的预估支出已达到 { $date } 预算的 { $percent }：{ $spent } / { $budget }。
alert-budget-exceeded-title = 每日预算已达上限：{ $scope }
alert-budget-exceeded-summary = { $scope } 的预估支出已达到 { $date } 的预算：{ $spent } / { $budget }。
playbook-budget-warning-what = { $scope } 在 { $date } 的预估支出已达到每日预算的 { $percent }：{ $spent } / { $budget }。
playbook-budget-warning-why = 按当前速度，每日预算可能会在当天结束前被超出。请检查今天支出的主要原因，并决定是减缓发送还是提高预算。
playbook-budget-exceeded-what = { $scope } 在 { $date } 的预估支出已达到每日预算：{ $spent } / { $budget }。
playbook-budget-exceeded-why = 达到预算后发送的消息仍会产生费用。请检查今天支出的主要原因，并决定是暂停部分发送还是提高预算。
playbook-step-review-spend = 打开预估支出并查看明细，了解今天支出的主要原因。
playbook-step-raise-budget = 提高每日预算，或在当天剩余时间减缓发送。
playbook-link-spend = 打开预估支出
playbook-link-budget = 打开预算设置

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = 频次上限失败激增：WABA { $waba }
alert-frequency-cap-summary = 在 { $window } 分钟的窗口内，WABA { $waba } 上有 { $count } 条消息因 Meta 的单用户 Marketing 上限而被拦截，发送失败。
playbook-frequency-cap-what = WABA { $waba } 上有大量消息因 Meta 的单用户 Marketing 上限被拦截而失败（频次上限失败）。
playbook-frequency-cap-why = Meta 限制每个人在短时间内能收到多少条 Marketing 消息。当发送量达到该上限时，Meta 不会将消息发给这个人，因此对方永远收不到。这种情况常发生在 Template 被重新归类为 Marketing 后，或营销活动一次性发送给大量联系人时。 该窗口以状态的发送时间为准，因此延迟到达的状态可能显示较早的窗口。
playbook-step-pause-marketing = 暂停或放慢 Marketing 发送，直到激增停止。频次上限失败表示 Meta 将这些消息按营销消息拦截了。
playbook-step-wait-for-cap-reset = 等 Marketing 上限窗口重置后，再向同一批人发送。Meta 的上限是按每个人在短时间内计算的。
