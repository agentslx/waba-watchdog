## Catalog: es-419. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = Notificación de prueba de WABA Watchdog
test-notification-body = Esta es una notificación de prueba del espacio de trabajo { $workspace }. Las alertas sobre tus WABA llegarán a este canal.
notification-open-dashboard = Abrir panel
open-alert-count =
    { $count ->
        [one] { $count } alerta abierta
       *[other] { $count } alertas abiertas
    }
login-code-subject = { $code } es tu código de acceso a WABA Watchdog
login-code-body =
    Tu código de acceso a WABA Watchdog es { $code }.

    Ingrésalo en la página de inicio de sesión en los próximos { $minutes } minutos. El código solo se puede usar una vez.

    Si no solicitaste este código, puedes ignorar este correo. Nadie puede iniciar sesión sin él. Nunca te pediremos que lo compartas.
