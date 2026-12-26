## Catalog: pt-BR. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = Notificação de teste do WABA Watchdog
test-notification-body = Esta é uma notificação de teste do espaço de trabalho { $workspace }. Os alertas sobre suas WABAs chegarão a este canal.
notification-open-dashboard = Abrir painel
open-alert-count =
    { $count ->
        [one] { $count } alerta aberto
       *[other] { $count } alertas abertos
    }
