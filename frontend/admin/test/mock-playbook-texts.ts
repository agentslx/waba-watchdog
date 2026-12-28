// Built-in Playbook texts of the fake `alerts` API per content locale (copied from
// backend/shared/modules/i18n/locales/*.ftl; placeholders written `{template}`).

export const MOCK_PLAYBOOK_TEXTS = {
  "en": {
    "variants": {
      "impending_marketing": {
        "what": "Meta announced that the Template {template} (WABA {waba}) will move from {from} to Marketing.",
        "why": "Marketing messages cost more than Utility messages in most Markets. They also count toward Meta's per-user marketing cap, so some of them may not be delivered (Frequency-Cap Failures)."
      },
      "impending_other": {
        "what": "Meta announced that the Template {template} (WABA {waba}) will move from {from} to {to}.",
        "why": "The Category sets the price of every message sent with this Template."
      },
      "applied_marketing": {
        "what": "Meta moved the Template {template} (WABA {waba}) from {from} to Marketing. New messages with this Template are billed as Marketing.",
        "why": "Every message now costs the Marketing rate and counts toward Meta's per-user marketing cap, so some may be blocked as Frequency-Cap Failures. You can appeal within 60 days."
      },
      "applied_other": {
        "what": "Meta moved the Template {template} (WABA {waba}) from {from} to {to}.",
        "why": "The Category sets the price of every message sent with this Template."
      }
    },
    "steps": {
      "lint_wording": "Run a Lint on the Template's wording to find the phrases that read as promotional.",
      "split_promotion": "Move any promotional content into a separate Marketing Template, so the transactional message can stay Utility.",
      "review_template": "Check the Template, its Category history and its content snapshots.",
      "appeal": "If the Template is transactional, appeal the change in WhatsApp Manager by {deadline}.",
      "resubmit_rewrite": "Rewrite the wording so it is clearly transactional and submit it as a new Template.",
      "expect_cost": "Expect a higher cost per message and check your Budgets.",
      "watch_frequency_cap": "Watch for Frequency-Cap Failures: Meta may block Marketing messages to people who recently received many of them.",
      "confirm_use": "No urgent action is needed. Check that the Template still fits how you use it."
    },
    "links": {
      "template": "View Template history",
      "lint": "Run a Lint",
      "appeal": "Open the Appeal Pack"
    },
    "labels": {
      "what": "What happened",
      "why": "Why it matters",
      "next_steps": "Next steps"
    },
    "title": {
      "impending": "Reclassification coming: {template}",
      "applied": "Template reclassified: {template}"
    },
    "summary": {
      "impending": "Meta plans to move the Template {template} from {from} to {to}.",
      "applied": "Meta moved the Template {template} from {from} to {to}."
    }
  },
  "es-419": {
    "variants": {
      "impending_marketing": {
        "what": "Meta anunció que la plantilla {template} (WABA {waba}) pasará de {from} a Marketing.",
        "why": "En la mayoría de los mercados, los mensajes de Marketing cuestan más que los de Utility. Además cuentan para el límite de marketing por usuario de Meta, así que algunos podrían no entregarse (fallos por límite de frecuencia)."
      },
      "impending_other": {
        "what": "Meta anunció que la plantilla {template} (WABA {waba}) pasará de {from} a {to}.",
        "why": "La categoría define el precio de cada mensaje que se envía con esta plantilla."
      },
      "applied_marketing": {
        "what": "Meta cambió la plantilla {template} (WABA {waba}) de {from} a Marketing. Los nuevos mensajes con esta plantilla se cobran como Marketing.",
        "why": "Cada mensaje ahora cuesta la tarifa de Marketing y cuenta para el límite de marketing por usuario de Meta, por lo que algunos podrían bloquearse como fallos por límite de frecuencia. Puedes apelar dentro de los 60 días."
      },
      "applied_other": {
        "what": "Meta cambió la plantilla {template} (WABA {waba}) de {from} a {to}.",
        "why": "La categoría define el precio de cada mensaje que se envía con esta plantilla."
      }
    },
    "steps": {
      "lint_wording": "Revisa el texto de la plantilla con Lint para encontrar las frases que suenan promocionales.",
      "split_promotion": "Pasa el contenido promocional a una plantilla de Marketing aparte, para que el mensaje transaccional siga siendo Utility.",
      "review_template": "Revisa la plantilla, su historial de categorías y sus versiones guardadas.",
      "appeal": "Si la plantilla es transaccional, apela el cambio en WhatsApp Manager antes del {deadline}.",
      "resubmit_rewrite": "Reescribe el texto para que sea claramente transaccional y envíalo como una plantilla nueva.",
      "expect_cost": "Prevé un costo mayor por mensaje y revisa tus presupuestos.",
      "watch_frequency_cap": "Vigila los fallos por límite de frecuencia: Meta puede bloquear mensajes de Marketing a personas que recibieron muchos hace poco.",
      "confirm_use": "No hace falta actuar con urgencia. Confirma que la plantilla sigue ajustándose a cómo la usas."
    },
    "links": {
      "template": "Ver historial de la plantilla",
      "lint": "Revisar con Lint",
      "appeal": "Abrir el Paquete de apelación"
    },
    "labels": {
      "what": "Qué pasó",
      "why": "Por qué importa",
      "next_steps": "Próximos pasos"
    },
    "title": {
      "impending": "Reclasificación próxima: {template}",
      "applied": "Plantilla reclasificada: {template}"
    },
    "summary": {
      "impending": "Meta prevé cambiar la plantilla {template} de {from} a {to}.",
      "applied": "Meta cambió la plantilla {template} de {from} a {to}."
    }
  },
  "pt-BR": {
    "variants": {
      "impending_marketing": {
        "what": "A Meta anunciou que o modelo {template} (WABA {waba}) vai passar de {from} para Marketing.",
        "why": "Na maioria dos mercados, mensagens de Marketing custam mais que mensagens de Utility. Elas também contam para o limite de marketing por usuário da Meta, então algumas podem não ser entregues (falhas por limite de frequência)."
      },
      "impending_other": {
        "what": "A Meta anunciou que o modelo {template} (WABA {waba}) vai passar de {from} para {to}.",
        "why": "A categoria define o preço de cada mensagem enviada com este modelo."
      },
      "applied_marketing": {
        "what": "A Meta mudou o modelo {template} (WABA {waba}) de {from} para Marketing. Novas mensagens com este modelo são cobradas como Marketing.",
        "why": "Cada mensagem agora custa a tarifa de Marketing e conta para o limite de marketing por usuário da Meta, então algumas podem ser bloqueadas como falhas por limite de frequência. Você pode recorrer em até 60 dias."
      },
      "applied_other": {
        "what": "A Meta mudou o modelo {template} (WABA {waba}) de {from} para {to}.",
        "why": "A categoria define o preço de cada mensagem enviada com este modelo."
      }
    },
    "steps": {
      "lint_wording": "Analise o texto do modelo com o Lint para encontrar as frases que soam promocionais.",
      "split_promotion": "Leve o conteúdo promocional para um modelo de Marketing separado, para que a mensagem transacional continue como Utility.",
      "review_template": "Confira o modelo, o histórico de categorias e as versões salvas do conteúdo.",
      "appeal": "Se o modelo for transacional, recorra da mudança no WhatsApp Manager até {deadline}.",
      "resubmit_rewrite": "Reescreva o texto para que fique claramente transacional e envie como um novo modelo.",
      "expect_cost": "Conte com um custo maior por mensagem e revise seus orçamentos.",
      "watch_frequency_cap": "Fique atento às falhas por limite de frequência: a Meta pode bloquear mensagens de Marketing para pessoas que receberam muitas recentemente.",
      "confirm_use": "Nenhuma ação urgente é necessária. Confirme se o modelo ainda atende ao seu uso."
    },
    "links": {
      "template": "Ver histórico do modelo",
      "lint": "Analisar com o Lint",
      "appeal": "Abrir o Pacote de recurso"
    },
    "labels": {
      "what": "O que aconteceu",
      "why": "Por que isso importa",
      "next_steps": "Próximos passos"
    },
    "title": {
      "impending": "Reclassificação prevista: {template}",
      "applied": "Modelo reclassificado: {template}"
    },
    "summary": {
      "impending": "A Meta pretende mudar o modelo {template} de {from} para {to}.",
      "applied": "A Meta mudou o modelo {template} de {from} para {to}."
    }
  },
  "id": {
    "variants": {
      "impending_marketing": {
        "what": "Meta mengumumkan bahwa template {template} (WABA {waba}) akan dipindahkan dari {from} ke Marketing.",
        "why": "Di sebagian besar pasar, pesan Marketing lebih mahal daripada pesan Utility. Pesan ini juga dihitung dalam batas pesan marketing per pengguna dari Meta, sehingga sebagian mungkin tidak terkirim (kegagalan akibat batas frekuensi)."
      },
      "impending_other": {
        "what": "Meta mengumumkan bahwa template {template} (WABA {waba}) akan dipindahkan dari {from} ke {to}.",
        "why": "Kategori menentukan harga setiap pesan yang dikirim dengan template ini."
      },
      "applied_marketing": {
        "what": "Meta memindahkan template {template} (WABA {waba}) dari {from} ke Marketing. Pesan baru dengan template ini ditagih sebagai Marketing.",
        "why": "Setiap pesan kini dikenai tarif Marketing dan dihitung dalam batas pesan marketing per pengguna dari Meta, sehingga sebagian bisa diblokir sebagai kegagalan akibat batas frekuensi. Anda dapat mengajukan banding dalam 60 hari."
      },
      "applied_other": {
        "what": "Meta memindahkan template {template} (WABA {waba}) dari {from} ke {to}.",
        "why": "Kategori menentukan harga setiap pesan yang dikirim dengan template ini."
      }
    },
    "steps": {
      "lint_wording": "Periksa teks template dengan Lint untuk menemukan frasa yang terdengar promosi.",
      "split_promotion": "Pindahkan konten promosi ke template Marketing terpisah, agar pesan transaksional tetap Utility.",
      "review_template": "Periksa template, riwayat kategorinya, dan cuplikan isinya.",
      "appeal": "Jika template ini bersifat transaksional, ajukan banding atas perubahan ini di WhatsApp Manager paling lambat {deadline}.",
      "resubmit_rewrite": "Tulis ulang teksnya agar jelas bersifat transaksional, lalu ajukan sebagai template baru.",
      "expect_cost": "Perkirakan biaya per pesan yang lebih tinggi dan periksa anggaran Anda.",
      "watch_frequency_cap": "Pantau kegagalan akibat batas frekuensi: Meta dapat memblokir pesan Marketing ke orang yang baru saja menerima banyak pesan serupa.",
      "confirm_use": "Tidak perlu tindakan mendesak. Pastikan template masih sesuai dengan cara Anda menggunakannya."
    },
    "links": {
      "template": "Lihat riwayat template",
      "lint": "Periksa dengan Lint",
      "appeal": "Buka Paket Banding"
    },
    "labels": {
      "what": "Apa yang terjadi",
      "why": "Mengapa ini penting",
      "next_steps": "Langkah berikutnya"
    },
    "title": {
      "impending": "Reklasifikasi akan terjadi: {template}",
      "applied": "Template direklasifikasi: {template}"
    },
    "summary": {
      "impending": "Meta berencana memindahkan template {template} dari {from} ke {to}.",
      "applied": "Meta memindahkan template {template} dari {from} ke {to}."
    }
  },
  "zh-CN": {
    "variants": {
      "impending_marketing": {
        "what": "Meta 已宣布，模板 {template}（WABA {waba}）将从 {from} 调整为 Marketing。",
        "why": "在大多数市场中，Marketing 消息的费用高于 Utility 消息。这些消息还会计入 Meta 的单用户营销消息上限，因此部分消息可能无法送达（频次上限导致的发送失败）。"
      },
      "impending_other": {
        "what": "Meta 已宣布，模板 {template}（WABA {waba}）将从 {from} 调整为 {to}。",
        "why": "类别决定了使用此模板发送的每条消息的价格。"
      },
      "applied_marketing": {
        "what": "Meta 已将模板 {template}（WABA {waba}）从 {from} 调整为 Marketing。使用此模板的新消息将按 Marketing 计费。",
        "why": "现在每条消息都按 Marketing 费率计费，并计入 Meta 的单用户营销消息上限，部分消息可能因频次上限而发送失败。您可在 60 天内提出申诉。"
      },
      "applied_other": {
        "what": "Meta 已将模板 {template}（WABA {waba}）从 {from} 调整为 {to}。",
        "why": "类别决定了使用此模板发送的每条消息的价格。"
      }
    },
    "steps": {
      "lint_wording": "使用 Lint 检查模板文案，找出带有推广意味的措辞。",
      "split_promotion": "将推广内容移到单独的 Marketing 模板中，让交易类消息保持 Utility 类别。",
      "review_template": "查看该模板、其类别历史和内容快照。",
      "appeal": "如果该模板属于交易类消息，请在 {deadline} 前通过 WhatsApp Manager 对此调整提出申诉。",
      "resubmit_rewrite": "将文案改写为明确的交易类内容，并作为新模板提交。",
      "expect_cost": "预计每条消息的费用会上升，请检查您的预算。",
      "watch_frequency_cap": "关注频次上限导致的发送失败：对于近期已收到较多 Marketing 消息的用户，Meta 可能会拦截新的 Marketing 消息。",
      "confirm_use": "无需紧急处理。请确认该模板仍符合您的使用方式。"
    },
    "links": {
      "template": "查看模板历史",
      "lint": "用 Lint 检查",
      "appeal": "打开申诉材料包"
    },
    "labels": {
      "what": "发生了什么",
      "why": "影响",
      "next_steps": "后续步骤"
    },
    "title": {
      "impending": "即将重新分类：{template}",
      "applied": "模板已重新分类：{template}"
    },
    "summary": {
      "impending": "Meta 计划将模板 {template} 从 {from} 调整为 {to}。",
      "applied": "Meta 已将模板 {template} 从 {from} 调整为 {to}。"
    }
  },
  "vi": {
    "variants": {
      "impending_marketing": {
        "what": "Meta đã thông báo mẫu tin nhắn {template} (WABA {waba}) sẽ được chuyển từ {from} sang Marketing.",
        "why": "Ở hầu hết các thị trường, tin nhắn Marketing có giá cao hơn tin nhắn Utility. Loại tin này cũng bị tính vào giới hạn tin marketing cho mỗi người dùng của Meta, nên một số tin có thể không được gửi đến (lỗi do giới hạn tần suất)."
      },
      "impending_other": {
        "what": "Meta đã thông báo mẫu tin nhắn {template} (WABA {waba}) sẽ được chuyển từ {from} sang {to}.",
        "why": "Danh mục quyết định giá của mỗi tin nhắn gửi bằng mẫu này."
      },
      "applied_marketing": {
        "what": "Meta đã chuyển mẫu tin nhắn {template} (WABA {waba}) từ {from} sang Marketing. Các tin nhắn mới dùng mẫu này sẽ bị tính phí theo Marketing.",
        "why": "Mỗi tin nhắn giờ được tính theo giá Marketing và bị tính vào giới hạn tin marketing cho mỗi người dùng của Meta, nên một số tin có thể bị chặn do giới hạn tần suất. Bạn có thể kháng nghị trong vòng 60 ngày."
      },
      "applied_other": {
        "what": "Meta đã chuyển mẫu tin nhắn {template} (WABA {waba}) từ {from} sang {to}.",
        "why": "Danh mục quyết định giá của mỗi tin nhắn gửi bằng mẫu này."
      }
    },
    "steps": {
      "lint_wording": "Kiểm tra nội dung mẫu bằng Lint để tìm những cụm từ mang tính quảng cáo.",
      "split_promotion": "Chuyển nội dung quảng cáo sang một mẫu Marketing riêng, để tin nhắn giao dịch vẫn giữ danh mục Utility.",
      "review_template": "Xem lại mẫu tin nhắn, lịch sử danh mục và các bản lưu nội dung.",
      "appeal": "Nếu đây là mẫu tin nhắn giao dịch, hãy kháng nghị thay đổi này trong WhatsApp Manager trước ngày {deadline}.",
      "resubmit_rewrite": "Viết lại nội dung để thể hiện rõ tính giao dịch và gửi duyệt như một mẫu mới.",
      "expect_cost": "Chi phí mỗi tin nhắn sẽ tăng, hãy kiểm tra ngân sách của bạn.",
      "watch_frequency_cap": "Theo dõi lỗi do giới hạn tần suất: Meta có thể chặn tin Marketing gửi đến những người gần đây đã nhận nhiều tin như vậy.",
      "confirm_use": "Không cần xử lý gấp. Hãy kiểm tra mẫu tin nhắn vẫn phù hợp với cách bạn đang dùng."
    },
    "links": {
      "template": "Xem lịch sử mẫu tin nhắn",
      "lint": "Kiểm tra bằng Lint",
      "appeal": "Mở Bộ hồ sơ kháng nghị"
    },
    "labels": {
      "what": "Chuyện gì đã xảy ra",
      "why": "Vì sao điều này quan trọng",
      "next_steps": "Các bước tiếp theo"
    },
    "title": {
      "impending": "Sắp bị phân loại lại: {template}",
      "applied": "Mẫu tin nhắn đã bị phân loại lại: {template}"
    },
    "summary": {
      "impending": "Meta dự kiến chuyển mẫu tin nhắn {template} từ {from} sang {to}.",
      "applied": "Meta đã chuyển mẫu tin nhắn {template} từ {from} sang {to}."
    }
  }
};
