## Catalog: id. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = Notifikasi uji dari WABA Watchdog
test-notification-body = Ini adalah notifikasi uji untuk ruang kerja { $workspace }. Peringatan tentang WABA Anda akan dikirim ke saluran ini.
notification-open-dashboard = Buka dasbor
open-alert-count = { $count } peringatan terbuka
login-code-subject = { $code } adalah kode masuk WABA Watchdog Anda
login-code-body =
    Kode masuk WABA Watchdog Anda adalah { $code }.

    Masukkan kode ini di halaman masuk dalam { $minutes } menit. Kode hanya dapat digunakan satu kali.

    Jika Anda tidak meminta kode ini, abaikan email ini. Tidak ada yang dapat masuk tanpa kode ini. Kami tidak akan pernah meminta Anda membagikannya.

## Peringatan (ticket 23): teks Peringatan dan Playbook, di email dan aplikasi.
alert-impending-title = Reklasifikasi akan terjadi: { $template }
alert-applied-title = Template direklasifikasi: { $template }
alert-impending-summary = Meta berencana memindahkan template { $template } dari { $from } ke { $to }.
alert-applied-summary = Meta memindahkan template { $template } dari { $from } ke { $to }.
alert-category-current = kategorinya saat ini
alert-category-previous = kategorinya sebelumnya
alert-label-what = Apa yang terjadi
alert-label-why = Mengapa ini penting
alert-label-next-steps = Langkah berikutnya
alert-label-open = Buka Peringatan
alert-email-footer = Anda menerima email ini karena Anda pemilik ruang kerja WABA Watchdog ini. WABA Watchdog hanya menganalisis dan memberi saran: kami tidak pernah mengubah apa pun di akun WhatsApp Anda.
playbook-impending-marketing-what = Meta mengumumkan bahwa template { $template } (WABA { $waba }) akan dipindahkan dari { $from } ke Marketing.
playbook-impending-marketing-why = Di sebagian besar pasar, pesan Marketing lebih mahal daripada pesan Utility. Pesan ini juga dihitung dalam batas pesan marketing per pengguna dari Meta, sehingga sebagian mungkin tidak terkirim (kegagalan akibat batas frekuensi).
playbook-impending-other-what = Meta mengumumkan bahwa template { $template } (WABA { $waba }) akan dipindahkan dari { $from } ke { $to }.
playbook-impending-other-why = Kategori menentukan harga setiap pesan yang dikirim dengan template ini.
playbook-applied-marketing-what = Meta memindahkan template { $template } (WABA { $waba }) dari { $from } ke Marketing. Pesan baru dengan template ini ditagih sebagai Marketing.
playbook-applied-marketing-why = Setiap pesan kini dikenai tarif Marketing dan dihitung dalam batas pesan marketing per pengguna dari Meta, sehingga sebagian bisa diblokir sebagai kegagalan akibat batas frekuensi. Anda dapat mengajukan banding dalam 60 hari.
playbook-applied-other-what = Meta memindahkan template { $template } (WABA { $waba }) dari { $from } ke { $to }.
playbook-applied-other-why = Kategori menentukan harga setiap pesan yang dikirim dengan template ini.
playbook-applies-on = Meta menerapkan perubahan ini pada { $date }.
playbook-applies-unknown = Meta tidak menyebutkan waktunya; perubahan seperti ini biasanya berlaku dalam 24 jam atau di awal bulan berikutnya.
playbook-first-seen = Kami menemukan ini saat pertama kali membaca template, jadi mungkin sudah terjadi sebelum Anda menghubungkan WABA.
playbook-step-lint-wording = Periksa teks template dengan Lint untuk menemukan frasa yang terdengar promosi.
playbook-step-split-promotion = Pindahkan konten promosi ke template Marketing terpisah, agar pesan transaksional tetap Utility.
playbook-step-review-template = Periksa template, riwayat kategorinya, dan cuplikan isinya.
playbook-step-appeal = Jika template ini bersifat transaksional, ajukan banding atas perubahan ini di WhatsApp Manager paling lambat { $deadline }.
playbook-step-resubmit-rewrite = Tulis ulang teksnya agar jelas bersifat transaksional, lalu ajukan sebagai template baru.
playbook-step-expect-cost = Perkirakan biaya per pesan yang lebih tinggi dan periksa anggaran Anda.
playbook-step-watch-frequency-cap = Pantau kegagalan akibat batas frekuensi: Meta dapat memblokir pesan Marketing ke orang yang baru saja menerima banyak pesan serupa.
playbook-step-confirm-use = Tidak perlu tindakan mendesak. Pastikan template masih sesuai dengan cara Anda menggunakannya.
playbook-link-template = Lihat riwayat template
playbook-link-lint = Periksa dengan Lint
playbook-link-appeal = Buka Paket Banding

## Alert Channels (ticket 25)
channel-test-title = Pesan uji dari WABA Watchdog
channel-test-body = Saluran ini sudah siap: Peringatan untuk saluran “{ $channel }” akan masuk ke sini.
channel-test-link = Kelola saluran
channel-footer = Anda menerima Peringatan ini karena saluran ini ditambahkan ke ruang kerja WABA Watchdog. WABA Watchdog hanya menganalisis dan memberi saran: kami tidak pernah mengubah apa pun di akun WhatsApp Anda.
