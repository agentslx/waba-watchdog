## Catalog: es-419. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: SaaS Template, Slack, Discord, Telegram.

test-notification-title = Notificación de prueba de SaaS Template
test-notification-body = Esta es una notificación de prueba del espacio de trabajo { $workspace }. Las notificaciones de este espacio de trabajo llegarán a este canal.
notification-open-dashboard = Abrir panel
unread-notification-count =
    { $count ->
        [one] { $count } notificación sin leer
       *[other] { $count } notificaciones sin leer
    }
login-code-subject = { $code } es tu código de acceso a SaaS Template
login-code-body =
    Tu código de acceso a SaaS Template es { $code }.

    Ingrésalo en la página de inicio de sesión en los próximos { $minutes } minutos. El código solo se puede usar una vez.

    Si no solicitaste este código, puedes ignorar este correo. Nadie puede iniciar sesión sin él. Nunca te pediremos que lo compartas.
