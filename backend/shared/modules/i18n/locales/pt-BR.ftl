## Catalog: pt-BR. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: SaaS Template, Slack, Discord, Telegram.

test-notification-title = Notificação de teste do SaaS Template
test-notification-body = Esta é uma notificação de teste do espaço de trabalho { $workspace }. As notificações deste espaço de trabalho chegarão a este canal.
notification-open-dashboard = Abrir painel
unread-notification-count =
    { $count ->
        [one] { $count } notificação não lida
       *[other] { $count } notificações não lidas
    }
login-code-subject = { $code } é o seu código de acesso ao SaaS Template
login-code-body =
    Seu código de acesso ao SaaS Template é { $code }.

    Digite-o na página de login em até { $minutes } minutos. O código só pode ser usado uma vez.

    Se você não solicitou este código, ignore este e-mail. Ninguém consegue entrar sem ele. Nunca pediremos que você o compartilhe.
