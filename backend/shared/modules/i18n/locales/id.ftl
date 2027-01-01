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
alert-cost-impact-exact = Perkiraan dampak biaya: { $amount } selama { $days } hari terakhir ({ $volume } pesan terkirim × { $gap } per pesan).
alert-cost-impact-range = Perkiraan dampak biaya: { $min } hingga { $max } selama { $days } hari terakhir ({ $volume } pesan terkirim; selisih harga { $gap_min } hingga { $gap_max } per pesan, tergantung Market penerima).
alert-cost-impact-volume-unknown = Dampak biaya belum diketahui: volume Template selama 30 hari terakhir belum diketahui.
alert-cost-impact-gap-unknown = Dampak biaya belum diketahui: tidak ada selisih harga Rate Card untuk Category ini.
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
alert-quality-title = Rating kualitas turun: { $phone }
alert-quality-summary = Rating kualitas { $phone } berubah dari { $from } menjadi { $to }.
alert-quality-green = tinggi (GREEN)
alert-quality-yellow = sedang (YELLOW)
alert-quality-red = rendah (RED)
alert-quality-unrated = belum dinilai
playbook-quality-yellow-what = Rating kualitas { $phone } (WABA { $waba }) berubah dari { $from } menjadi { $to }.
playbook-quality-yellow-why = Meta menilai kualitas dari reaksi penerima terhadap pesan terbaru Anda: pemblokiran, laporan, dan tingkat baca yang rendah. Rating sedang adalah peringatan. Jika turun menjadi rendah, Meta dapat berhenti menaikkan batas pesan nomor ini atau membatasi nomor tersebut.
playbook-quality-red-what = Rating kualitas { $phone } (WABA { $waba }) berubah dari { $from } menjadi { $to }.
playbook-quality-red-why = Rating rendah berarti banyak penerima memblokir atau melaporkan pesan terbaru Anda. Meta dapat menurunkan batas pesan nomor ini atau membatasinya, sehingga pesan berikutnya mungkin tidak sampai ke pelanggan.
playbook-quality-first-seen = Ini adalah rating saat kami pertama kali membaca nomor telepon tersebut, jadi penurunannya mungkin terjadi sebelum Anda menghubungkan WABA.
playbook-step-review-recent-sends = Periksa apa yang Anda kirim tepat sebelum penurunan: template apa, ke daftar mana, dan seberapa sering.
playbook-step-pause-cold-sends = Hentikan sementara atau kurangi pesan Marketing, terutama ke orang yang sudah lama tidak Anda hubungi.
playbook-step-check-opt-in = Kirim hanya ke orang yang sudah memberi persetujuan, dan permudah mereka berhenti berlangganan (misalnya dengan tombol berhenti).
playbook-step-check-quality-insights = Di WhatsApp Manager, buka Nomor telepon, lalu Insight, untuk melihat detail kualitas dari Meta untuk nomor ini.
playbook-step-review-phone-number = Periksa nomor telepon dan rating kualitasnya di sini. Peringatan ini selesai dengan sendirinya saat rating pulih.
playbook-link-phone_number = Lihat nomor telepon

## Alert Channels (ticket 25)
channel-test-title = Pesan uji dari WABA Watchdog
channel-test-body = Saluran ini sudah siap: Peringatan untuk saluran “{ $channel }” akan masuk ke sini.
channel-test-link = Kelola saluran
channel-footer = Anda menerima Peringatan ini karena saluran ini ditambahkan ke ruang kerja WABA Watchdog. WABA Watchdog hanya menganalisis dan memberi saran: kami tidak pernah mengubah apa pun di akun WhatsApp Anda.
## Budget Alerts (ticket 32)
budget-scope-workspace = Workspace Anda
budget-scope-waba = WABA { $waba }
budget-conversion-missing = Sebagian perkiraan pengeluaran dalam mata uang lain tanpa kurs, jadi dinilai dalam mata uang aslinya.
alert-budget-warning-title = Anggaran harian hampir tercapai: { $scope }
alert-budget-warning-summary = Perkiraan pengeluaran untuk { $scope } mencapai { $percent } dari anggaran { $date }: { $spent } dari { $budget }.
alert-budget-exceeded-title = Anggaran harian tercapai: { $scope }
alert-budget-exceeded-summary = Perkiraan pengeluaran untuk { $scope } mencapai anggaran { $date }: { $spent } dari { $budget }.
playbook-budget-warning-what = Perkiraan pengeluaran untuk { $scope } mencapai { $percent } dari anggaran harian pada { $date }: { $spent } dari { $budget }.
playbook-budget-warning-why = Dengan laju ini, anggaran harian bisa terlampaui sebelum hari berakhir. Periksa apa yang mendorong pengeluaran hari ini dan putuskan apakah akan memperlambat pengiriman atau menaikkan anggaran.
playbook-budget-exceeded-what = Perkiraan pengeluaran untuk { $scope } mencapai anggaran harian pada { $date }: { $spent } dari { $budget }.
playbook-budget-exceeded-why = Pesan yang dikirim setelah anggaran tercapai tetap dikenai biaya. Periksa apa yang mendorong pengeluaran hari ini dan putuskan apakah akan menghentikan sebagian pengiriman atau menaikkan anggaran.
playbook-step-review-spend = Buka perkiraan pengeluaran dan lihat rinciannya untuk mengetahui apa yang mendorong pengeluaran hari ini.
playbook-step-raise-budget = Naikkan anggaran harian, atau perlambat pengiriman untuk sisa hari ini.
playbook-link-spend = Buka perkiraan pengeluaran
playbook-link-budget = Buka pengaturan anggaran

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = Kegagalan batas frekuensi melonjak: WABA { $waba }
alert-frequency-cap-summary = { $count } pesan gagal karena batas Marketing per pengguna dari Meta memblokirnya di WABA { $waba } dalam jendela { $window } menit.
playbook-frequency-cap-what = Banyak pesan di WABA { $waba } gagal karena batas Marketing per pengguna dari Meta memblokirnya (kegagalan batas frekuensi).
playbook-frequency-cap-why = Meta membatasi berapa banyak pesan Marketing yang diterima setiap orang dalam waktu singkat. Saat pengiriman mencapai batas itu, Meta tidak mengirimkan pesan kepada orang tersebut, sehingga mereka tidak pernah melihatnya. Ini sering terjadi setelah Template direklasifikasi menjadi Marketing atau saat kampanye mengirim ke banyak orang sekaligus. Jendela ini mengikuti waktu status dikirim, sehingga status yang datang terlambat dapat menampilkan jendela yang lebih lama.
playbook-step-pause-marketing = Hentikan sementara atau perlambat pengiriman Marketing sampai lonjakan berhenti. Kegagalan batas frekuensi berarti Meta memblokir pesan-pesan ini sebagai pemasaran.
playbook-step-wait-for-cap-reset = Tunggu jendela batas Marketing direset sebelum mengirim lagi ke orang yang sama. Batas dari Meta berlaku per orang dalam waktu singkat.
