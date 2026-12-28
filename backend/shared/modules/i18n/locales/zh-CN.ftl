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

## Alert Channels (ticket 25)
channel-test-title = 来自 WABA Watchdog 的测试消息
channel-test-body = 此渠道已设置完成：渠道“{ $channel }”的告警将发送到这里。
channel-test-link = 管理渠道
channel-footer = 您收到此告警，是因为此渠道已添加到某个 WABA Watchdog 工作区。WABA Watchdog 只做分析和建议，绝不会更改您 WhatsApp 账户中的任何内容。
