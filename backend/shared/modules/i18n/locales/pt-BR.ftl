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
login-code-subject = { $code } é o seu código de acesso ao WABA Watchdog
login-code-body =
    Seu código de acesso ao WABA Watchdog é { $code }.

    Digite-o na página de login em até { $minutes } minutos. O código só pode ser usado uma vez.

    Se você não solicitou este código, ignore este e-mail. Ninguém consegue entrar sem ele. Nunca pediremos que você o compartilhe.

## Alertas (ticket 23): textos de Alertas e Playbooks, no e-mail e no app.
alert-impending-title = Reclassificação prevista: { $template }
alert-applied-title = Modelo reclassificado: { $template }
alert-impending-summary = A Meta pretende mudar o modelo { $template } de { $from } para { $to }.
alert-applied-summary = A Meta mudou o modelo { $template } de { $from } para { $to }.
alert-cost-impact-exact = Impacto de custo estimado: { $amount } nos últimos { $days } dias ({ $volume } mensagens entregues × { $gap } por mensagem).
alert-cost-impact-range = Impacto de custo estimado: de { $min } a { $max } nos últimos { $days } dias ({ $volume } mensagens entregues; diferença de preço de { $gap_min } a { $gap_max } por mensagem, conforme o Market do destinatário).
alert-cost-impact-volume-unknown = Impacto de custo desconhecido: o volume do Template nos últimos 30 dias ainda não é conhecido.
alert-cost-impact-gap-unknown = Impacto de custo desconhecido: não há uma diferença de preços da Rate Card disponível para estas Categories.
alert-category-current = sua categoria atual
alert-category-previous = sua categoria anterior
alert-label-what = O que aconteceu
alert-label-why = Por que isso importa
alert-label-next-steps = Próximos passos
alert-label-open = Abrir o Alerta
alert-email-footer = Você recebe este e-mail porque é o proprietário deste espaço de trabalho do WABA Watchdog. O WABA Watchdog apenas analisa e recomenda: ele nunca altera nada na sua conta do WhatsApp.
playbook-impending-marketing-what = A Meta anunciou que o modelo { $template } (WABA { $waba }) vai passar de { $from } para Marketing.
playbook-impending-marketing-why = Na maioria dos mercados, mensagens de Marketing custam mais que mensagens de Utility. Elas também contam para o limite de marketing por usuário da Meta, então algumas podem não ser entregues (falhas por limite de frequência).
playbook-impending-other-what = A Meta anunciou que o modelo { $template } (WABA { $waba }) vai passar de { $from } para { $to }.
playbook-impending-other-why = A categoria define o preço de cada mensagem enviada com este modelo.
playbook-applied-marketing-what = A Meta mudou o modelo { $template } (WABA { $waba }) de { $from } para Marketing. Novas mensagens com este modelo são cobradas como Marketing.
playbook-applied-marketing-why = Cada mensagem agora custa a tarifa de Marketing e conta para o limite de marketing por usuário da Meta, então algumas podem ser bloqueadas como falhas por limite de frequência. Você pode recorrer em até 60 dias.
playbook-applied-other-what = A Meta mudou o modelo { $template } (WABA { $waba }) de { $from } para { $to }.
playbook-applied-other-why = A categoria define o preço de cada mensagem enviada com este modelo.
playbook-applies-on = A Meta aplica a mudança em { $date }.
playbook-applies-unknown = A Meta não informou quando; mudanças assim costumam valer em até 24 horas ou no início do mês seguinte.
playbook-first-seen = Identificamos isso na primeira leitura do modelo, então pode ter acontecido antes de você conectar a WABA.
playbook-step-lint-wording = Analise o texto do modelo com o Lint para encontrar as frases que soam promocionais.
playbook-step-split-promotion = Leve o conteúdo promocional para um modelo de Marketing separado, para que a mensagem transacional continue como Utility.
playbook-step-review-template = Confira o modelo, o histórico de categorias e as versões salvas do conteúdo.
playbook-step-appeal = Se o modelo for transacional, recorra da mudança no WhatsApp Manager até { $deadline }.
playbook-step-resubmit-rewrite = Reescreva o texto para que fique claramente transacional e envie como um novo modelo.
playbook-step-expect-cost = Conte com um custo maior por mensagem e revise seus orçamentos.
playbook-step-watch-frequency-cap = Fique atento às falhas por limite de frequência: a Meta pode bloquear mensagens de Marketing para pessoas que receberam muitas recentemente.
playbook-step-confirm-use = Nenhuma ação urgente é necessária. Confirme se o modelo ainda atende ao seu uso.
playbook-link-template = Ver histórico do modelo
playbook-link-lint = Analisar com o Lint
playbook-link-appeal = Abrir o Pacote de recurso
alert-quality-title = Classificação de qualidade caiu: { $phone }
alert-quality-summary = A classificação de qualidade de { $phone } passou de { $from } para { $to }.
alert-quality-green = alta (GREEN)
alert-quality-yellow = média (YELLOW)
alert-quality-red = baixa (RED)
alert-quality-unrated = não avaliada
playbook-quality-yellow-what = A classificação de qualidade de { $phone } (WABA { $waba }) passou de { $from } para { $to }.
playbook-quality-yellow-why = A Meta avalia a qualidade pela reação das pessoas às suas mensagens recentes: bloqueios, denúncias e baixas taxas de leitura. Uma classificação média é um sinal de alerta. Se cair para baixa, a Meta pode parar de aumentar o limite de mensagens deste número ou restringi-lo.
playbook-quality-red-what = A classificação de qualidade de { $phone } (WABA { $waba }) passou de { $from } para { $to }.
playbook-quality-red-why = Uma classificação baixa significa que muitas pessoas bloquearam ou denunciaram suas mensagens recentes. A Meta pode reduzir o limite de mensagens deste número ou restringi-lo, e suas próximas mensagens podem não chegar aos clientes.
playbook-quality-first-seen = Essa era a classificação na primeira leitura do número de telefone, então a queda pode ter acontecido antes de você conectar a WABA.
playbook-step-review-recent-sends = Veja o que você enviou logo antes da queda: quais modelos, para quais listas e com que frequência.
playbook-step-pause-cold-sends = Pause ou reduza as mensagens de Marketing, principalmente para pessoas que não recebem contato seu há algum tempo.
playbook-step-check-opt-in = Envie apenas para quem aceitou receber mensagens e facilite o descadastro (por exemplo, com um botão de parar).
playbook-step-check-quality-insights = No WhatsApp Manager, abra Números de telefone e depois Insights para ver os detalhes de qualidade da Meta para este número.
playbook-step-review-phone-number = Confira aqui o número de telefone e a classificação de qualidade. Este alerta é resolvido automaticamente quando a classificação se recupera.
playbook-link-phone_number = Ver o número de telefone

## Alert Channels (ticket 25)
channel-test-title = Mensagem de teste do WABA Watchdog
channel-test-body = Este canal está configurado: os Alertas do canal “{ $channel }” chegarão aqui.
channel-test-link = Gerenciar canais
channel-footer = Você recebe este Alerta porque este canal foi adicionado a um espaço de trabalho do WABA Watchdog. O WABA Watchdog apenas analisa e recomenda: ele nunca altera nada na sua conta do WhatsApp.
## Budget Alerts (ticket 32)
budget-scope-workspace = seu Workspace
budget-scope-waba = WABA { $waba }
budget-conversion-missing = Parte do gasto estimado estava em outra moeda sem taxa de câmbio, então foi avaliado na moeda original.
alert-budget-warning-title = Orçamento diário quase atingido: { $scope }
alert-budget-warning-summary = O gasto estimado de { $scope } atingiu { $percent } do orçamento de { $date }: { $spent } de { $budget }.
alert-budget-exceeded-title = Orçamento diário atingido: { $scope }
alert-budget-exceeded-summary = O gasto estimado de { $scope } atingiu o orçamento de { $date }: { $spent } de { $budget }.
playbook-budget-warning-what = O gasto estimado de { $scope } atingiu { $percent } do orçamento diário em { $date }: { $spent } de { $budget }.
playbook-budget-warning-why = Nesse ritmo, o orçamento diário pode ser ultrapassado antes do fim do dia. Veja o que impulsiona o gasto de hoje e decida se deve reduzir os envios ou aumentar o orçamento.
playbook-budget-exceeded-what = O gasto estimado de { $scope } atingiu o orçamento diário em { $date }: { $spent } de { $budget }.
playbook-budget-exceeded-why = Mensagens enviadas depois de atingir o orçamento ainda custam dinheiro. Veja o que impulsiona o gasto de hoje e decida se deve pausar alguns envios ou aumentar o orçamento.
playbook-step-review-spend = Abra o gasto estimado e veja a divisão para entender o que impulsionou o gasto de hoje.
playbook-step-raise-budget = Aumente o orçamento diário ou reduza os envios pelo resto do dia.
playbook-link-spend = Abrir o gasto estimado
playbook-link-budget = Abrir as configurações de orçamento

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = Falhas por limite de frequência aumentaram: WABA { $waba }
alert-frequency-cap-summary = { $count } mensagens falharam porque o limite de Marketing por usuário da Meta as bloqueou no WABA { $waba } em uma janela de { $window } minutos.
playbook-frequency-cap-what = Muitas mensagens no WABA { $waba } falharam porque o limite de Marketing por usuário da Meta as bloqueou (falhas por limite de frequência).
playbook-frequency-cap-why = A Meta limita quantas mensagens Marketing cada pessoa recebe em um curto período. Quando um envio atinge esse limite, a Meta não entrega a mensagem à pessoa, então ela nunca a vê. Isso costuma acontecer depois que um Template é reclassificado como Marketing ou quando uma campanha envia para muitas pessoas de uma vez. A janela é o horário de envio do status, então um status que chega tarde pode mostrar uma janela mais antiga.
playbook-step-pause-marketing = Pause ou reduza os envios Marketing até o pico parar. Falhas por limite de frequência significam que a Meta bloqueou essas mensagens como marketing.
playbook-step-wait-for-cap-reset = Aguarde a janela do limite de Marketing reiniciar antes de enviar novamente para as mesmas pessoas. O limite da Meta é por pessoa em um curto período.
