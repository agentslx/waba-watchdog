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

## Alertas (ticket 23): textos de Alertas y Playbooks, en el correo y en la app.
alert-impending-title = Reclasificación próxima: { $template }
alert-applied-title = Plantilla reclasificada: { $template }
alert-impending-summary = Meta prevé cambiar la plantilla { $template } de { $from } a { $to }.
alert-applied-summary = Meta cambió la plantilla { $template } de { $from } a { $to }.
alert-cost-impact-exact = Impacto de costo estimado: { $amount } en los últimos { $days } días ({ $volume } mensajes entregados × { $gap } por mensaje).
alert-cost-impact-range = Impacto de costo estimado: de { $min } a { $max } en los últimos { $days } días ({ $volume } mensajes entregados; diferencia de precio de { $gap_min } a { $gap_max } por mensaje, según el Market del destinatario).
alert-cost-impact-volume-unknown = Impacto de costo desconocido: aún no se conoce el volumen del Template de los últimos 30 días.
alert-cost-impact-gap-unknown = Impacto de costo desconocido: no hay una brecha de precios de la Rate Card disponible para estas Categories.
alert-category-current = su categoría actual
alert-category-previous = su categoría anterior
alert-label-what = Qué pasó
alert-label-why = Por qué importa
alert-label-next-steps = Próximos pasos
alert-label-open = Abrir la Alerta
alert-email-footer = Recibes este correo porque eres el propietario de este espacio de trabajo de WABA Watchdog. WABA Watchdog solo analiza y recomienda: nunca modifica nada en tu cuenta de WhatsApp.
playbook-impending-marketing-what = Meta anunció que la plantilla { $template } (WABA { $waba }) pasará de { $from } a Marketing.
playbook-impending-marketing-why = En la mayoría de los mercados, los mensajes de Marketing cuestan más que los de Utility. Además cuentan para el límite de marketing por usuario de Meta, así que algunos podrían no entregarse (fallos por límite de frecuencia).
playbook-impending-other-what = Meta anunció que la plantilla { $template } (WABA { $waba }) pasará de { $from } a { $to }.
playbook-impending-other-why = La categoría define el precio de cada mensaje que se envía con esta plantilla.
playbook-applied-marketing-what = Meta cambió la plantilla { $template } (WABA { $waba }) de { $from } a Marketing. Los nuevos mensajes con esta plantilla se cobran como Marketing.
playbook-applied-marketing-why = Cada mensaje ahora cuesta la tarifa de Marketing y cuenta para el límite de marketing por usuario de Meta, por lo que algunos podrían bloquearse como fallos por límite de frecuencia. Puedes apelar dentro de los 60 días.
playbook-applied-other-what = Meta cambió la plantilla { $template } (WABA { $waba }) de { $from } a { $to }.
playbook-applied-other-why = La categoría define el precio de cada mensaje que se envía con esta plantilla.
playbook-applies-on = Meta aplicará el cambio el { $date }.
playbook-applies-unknown = Meta no indicó cuándo; estos cambios suelen aplicarse en 24 horas o a inicios del mes siguiente.
playbook-first-seen = Lo detectamos la primera vez que leímos la plantilla, así que pudo ocurrir antes de que conectaras la WABA.
playbook-step-lint-wording = Revisa el texto de la plantilla con Lint para encontrar las frases que suenan promocionales.
playbook-step-split-promotion = Pasa el contenido promocional a una plantilla de Marketing aparte, para que el mensaje transaccional siga siendo Utility.
playbook-step-review-template = Revisa la plantilla, su historial de categorías y sus versiones guardadas.
playbook-step-appeal = Si la plantilla es transaccional, apela el cambio en WhatsApp Manager antes del { $deadline }.
playbook-step-resubmit-rewrite = Reescribe el texto para que sea claramente transaccional y envíalo como una plantilla nueva.
playbook-step-expect-cost = Prevé un costo mayor por mensaje y revisa tus presupuestos.
playbook-step-watch-frequency-cap = Vigila los fallos por límite de frecuencia: Meta puede bloquear mensajes de Marketing a personas que recibieron muchos hace poco.
playbook-step-confirm-use = No hace falta actuar con urgencia. Confirma que la plantilla sigue ajustándose a cómo la usas.
playbook-link-template = Ver historial de la plantilla
playbook-link-lint = Revisar con Lint
playbook-link-appeal = Abrir el Paquete de apelación
alert-quality-title = Bajó la calificación de calidad: { $phone }
alert-quality-summary = La calificación de calidad de { $phone } pasó de { $from } a { $to }.
alert-quality-green = alta (GREEN)
alert-quality-yellow = media (YELLOW)
alert-quality-red = baja (RED)
alert-quality-unrated = sin calificar
playbook-quality-yellow-what = La calificación de calidad de { $phone } (WABA { $waba }) pasó de { $from } a { $to }.
playbook-quality-yellow-why = Meta califica la calidad según cómo reaccionaron las personas a tus mensajes recientes: bloqueos, denuncias y tasas de lectura bajas. Una calificación media es una advertencia. Si llega a baja, Meta puede dejar de aumentar el límite de mensajes de este número o restringirlo.
playbook-quality-red-what = La calificación de calidad de { $phone } (WABA { $waba }) pasó de { $from } a { $to }.
playbook-quality-red-why = Una calificación baja significa que muchas personas bloquearon o denunciaron tus mensajes recientes. Meta puede reducir el límite de mensajes de este número o restringirlo, y tus próximos mensajes podrían no llegar a tus clientes.
playbook-quality-first-seen = Esta era la calificación la primera vez que leímos el número de teléfono, así que la baja pudo ocurrir antes de que conectaras la WABA.
playbook-step-review-recent-sends = Revisa lo que enviaste justo antes de la baja: qué plantillas, a qué listas y con qué frecuencia.
playbook-step-pause-cold-sends = Pausa o reduce los mensajes de Marketing, sobre todo a personas que no reciben noticias tuyas hace tiempo.
playbook-step-check-opt-in = Envía solo a personas que aceptaron recibir mensajes y facilita darse de baja (por ejemplo, con un botón para dejar de recibirlos).
playbook-step-check-quality-insights = En WhatsApp Manager, abre Números de teléfono y luego Estadísticas para ver los detalles de calidad de Meta para este número.
playbook-step-review-phone-number = Revisa aquí el número de teléfono y su calificación de calidad. Esta alerta se resuelve sola cuando la calificación se recupera.
playbook-link-phone_number = Ver el número de teléfono

## Alert Channels (ticket 25)
channel-test-title = Mensaje de prueba de WABA Watchdog
channel-test-body = Este canal está configurado: las Alertas del canal “{ $channel }” llegarán aquí.
channel-test-link = Administrar canales
channel-footer = Recibes esta Alerta porque este canal se agregó a un espacio de trabajo de WABA Watchdog. WABA Watchdog solo analiza y recomienda: nunca modifica nada en tu cuenta de WhatsApp.
## Budget Alerts (ticket 32)
budget-scope-workspace = tu Workspace
budget-scope-waba = WABA { $waba }
budget-conversion-missing = Parte del gasto estimado estaba en otra moneda sin tipo de cambio, así que se evaluó en su moneda original.
alert-budget-warning-title = Presupuesto diario casi alcanzado: { $scope }
alert-budget-warning-summary = El gasto estimado de { $scope } alcanzó el { $percent } de su presupuesto del { $date }: { $spent } de { $budget }.
alert-budget-exceeded-title = Presupuesto diario alcanzado: { $scope }
alert-budget-exceeded-summary = El gasto estimado de { $scope } alcanzó su presupuesto del { $date }: { $spent } de { $budget }.
playbook-budget-warning-what = El gasto estimado de { $scope } alcanzó el { $percent } de su presupuesto diario del { $date }: { $spent } de { $budget }.
playbook-budget-warning-why = A este ritmo, el presupuesto diario podría superarse antes de que termine el día. Revisa qué impulsa el gasto de hoy y decide si reducir los envíos o subir el presupuesto.
playbook-budget-exceeded-what = El gasto estimado de { $scope } alcanzó su presupuesto diario del { $date }: { $spent } de { $budget }.
playbook-budget-exceeded-why = Los mensajes enviados después de alcanzar el presupuesto siguen costando dinero. Revisa qué impulsa el gasto de hoy y decide si pausar algunos envíos o subir el presupuesto.
playbook-step-review-spend = Abre el gasto estimado y revisa el desglose para ver qué impulsó el gasto de hoy.
playbook-step-raise-budget = Sube el presupuesto diario o reduce los envíos durante el resto del día.
playbook-link-spend = Abrir el gasto estimado
playbook-link-budget = Abrir la configuración de presupuestos

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = Los fallos por límite de frecuencia aumentaron: WABA { $waba }
alert-frequency-cap-summary = { $count } mensajes fallaron porque el límite de Marketing por usuario de Meta los bloqueó en el WABA { $waba } en una ventana de { $window } minutos.
playbook-frequency-cap-what = Muchos mensajes del WABA { $waba } fallaron porque el límite de Marketing por usuario de Meta los bloqueó (fallos por límite de frecuencia).
playbook-frequency-cap-why = Meta limita cuántos mensajes Marketing recibe cada persona en un período corto. Cuando un envío alcanza ese límite, Meta no entrega el mensaje a esa persona, así que nunca lo ve. Esto suele ocurrir después de que un Template se reclasifica como Marketing o cuando una campaña envía a muchas personas a la vez. La ventana es el momento en que se envió el estado, por lo que un estado que llega tarde puede mostrar una ventana anterior.
playbook-step-pause-marketing = Pausa o reduce los envíos Marketing hasta que termine el pico. Los fallos por límite de frecuencia indican que Meta bloqueó estos mensajes como marketing.
playbook-step-wait-for-cap-reset = Espera a que se reinicie la ventana del límite de Marketing antes de volver a enviar a las mismas personas. El límite de Meta es por persona durante un período corto.
