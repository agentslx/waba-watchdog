## Catalog: vi. Keys must match en.ftl exactly (tests/catalog_parity.rs).
## Never translate: WABA Watchdog, WABA, Meta, WhatsApp, BSP, Utility, Marketing,
## Authentication, Service, Slack, Discord, Telegram.

test-notification-title = Thông báo thử nghiệm từ WABA Watchdog
test-notification-body = Đây là thông báo thử nghiệm cho không gian làm việc { $workspace }. Các cảnh báo về WABA của bạn sẽ được gửi đến kênh này.
notification-open-dashboard = Mở bảng điều khiển
open-alert-count = { $count } cảnh báo đang mở
login-code-subject = { $code } là mã đăng nhập WABA Watchdog của bạn
login-code-body =
    Mã đăng nhập WABA Watchdog của bạn là { $code }.

    Vui lòng nhập mã trên trang đăng nhập trong vòng { $minutes } phút. Mã chỉ dùng được một lần.

    Nếu bạn không yêu cầu mã này, hãy bỏ qua email này. Không ai có thể đăng nhập nếu không có mã. Chúng tôi sẽ không bao giờ yêu cầu bạn chia sẻ mã.

## Cảnh báo (ticket 23): nội dung Cảnh báo và Playbook, trong email và ứng dụng.
alert-impending-title = Sắp bị phân loại lại: { $template }
alert-applied-title = Mẫu tin nhắn đã bị phân loại lại: { $template }
alert-impending-summary = Meta dự kiến chuyển mẫu tin nhắn { $template } từ { $from } sang { $to }.
alert-applied-summary = Meta đã chuyển mẫu tin nhắn { $template } từ { $from } sang { $to }.
alert-cost-impact-exact = Tác động chi phí ước tính: { $amount } trong { $days } ngày qua ({ $volume } tin nhắn đã giao × { $gap } mỗi tin).
alert-cost-impact-range = Tác động chi phí ước tính: từ { $min } đến { $max } trong { $days } ngày qua ({ $volume } tin nhắn đã giao; chênh lệch giá từ { $gap_min } đến { $gap_max } mỗi tin, tùy theo Market của người nhận).
alert-cost-impact-volume-unknown = Tác động chi phí chưa biết: chưa có số lượng tin nhắn của Template trong 30 ngày qua.
alert-cost-impact-gap-unknown = Tác động chi phí chưa biết: chưa có khoảng chênh lệch giá trên Rate Card cho các Category này.
alert-category-current = danh mục hiện tại
alert-category-previous = danh mục trước đó
alert-label-what = Chuyện gì đã xảy ra
alert-label-why = Vì sao điều này quan trọng
alert-label-next-steps = Các bước tiếp theo
alert-label-open = Mở cảnh báo
alert-email-footer = Bạn nhận được email này vì bạn là chủ sở hữu không gian làm việc WABA Watchdog này. WABA Watchdog chỉ phân tích và đưa ra khuyến nghị, không bao giờ thay đổi bất cứ điều gì trong tài khoản WhatsApp của bạn.
playbook-impending-marketing-what = Meta đã thông báo mẫu tin nhắn { $template } (WABA { $waba }) sẽ được chuyển từ { $from } sang Marketing.
playbook-impending-marketing-why = Ở hầu hết các thị trường, tin nhắn Marketing có giá cao hơn tin nhắn Utility. Loại tin này cũng bị tính vào giới hạn tin marketing cho mỗi người dùng của Meta, nên một số tin có thể không được gửi đến (lỗi do giới hạn tần suất).
playbook-impending-other-what = Meta đã thông báo mẫu tin nhắn { $template } (WABA { $waba }) sẽ được chuyển từ { $from } sang { $to }.
playbook-impending-other-why = Danh mục quyết định giá của mỗi tin nhắn gửi bằng mẫu này.
playbook-applied-marketing-what = Meta đã chuyển mẫu tin nhắn { $template } (WABA { $waba }) từ { $from } sang Marketing. Các tin nhắn mới dùng mẫu này sẽ bị tính phí theo Marketing.
playbook-applied-marketing-why = Mỗi tin nhắn giờ được tính theo giá Marketing và bị tính vào giới hạn tin marketing cho mỗi người dùng của Meta, nên một số tin có thể bị chặn do giới hạn tần suất. Bạn có thể kháng nghị trong vòng 60 ngày.
playbook-applied-other-what = Meta đã chuyển mẫu tin nhắn { $template } (WABA { $waba }) từ { $from } sang { $to }.
playbook-applied-other-why = Danh mục quyết định giá của mỗi tin nhắn gửi bằng mẫu này.
playbook-applies-on = Meta sẽ áp dụng thay đổi vào ngày { $date }.
playbook-applies-unknown = Meta chưa cho biết thời điểm; các thay đổi như vậy thường áp dụng trong vòng 24 giờ hoặc vào đầu tháng sau.
playbook-first-seen = Chúng tôi phát hiện điều này khi đọc mẫu tin nhắn lần đầu, nên có thể nó đã xảy ra trước khi bạn kết nối WABA.
playbook-step-lint-wording = Kiểm tra nội dung mẫu bằng Lint để tìm những cụm từ mang tính quảng cáo.
playbook-step-split-promotion = Chuyển nội dung quảng cáo sang một mẫu Marketing riêng, để tin nhắn giao dịch vẫn giữ danh mục Utility.
playbook-step-review-template = Xem lại mẫu tin nhắn, lịch sử danh mục và các bản lưu nội dung.
playbook-step-appeal = Nếu đây là mẫu tin nhắn giao dịch, hãy kháng nghị thay đổi này trong WhatsApp Manager trước ngày { $deadline }.
playbook-step-resubmit-rewrite = Viết lại nội dung để thể hiện rõ tính giao dịch và gửi duyệt như một mẫu mới.
playbook-step-expect-cost = Chi phí mỗi tin nhắn sẽ tăng, hãy kiểm tra ngân sách của bạn.
playbook-step-watch-frequency-cap = Theo dõi lỗi do giới hạn tần suất: Meta có thể chặn tin Marketing gửi đến những người gần đây đã nhận nhiều tin như vậy.
playbook-step-confirm-use = Không cần xử lý gấp. Hãy kiểm tra mẫu tin nhắn vẫn phù hợp với cách bạn đang dùng.
playbook-link-template = Xem lịch sử mẫu tin nhắn
playbook-link-lint = Kiểm tra bằng Lint
playbook-link-appeal = Mở Bộ hồ sơ kháng nghị
alert-quality-title = Xếp hạng chất lượng giảm: { $phone }
alert-quality-summary = Xếp hạng chất lượng của { $phone } đã chuyển từ { $from } sang { $to }.
alert-quality-green = cao (GREEN)
alert-quality-yellow = trung bình (YELLOW)
alert-quality-red = thấp (RED)
alert-quality-unrated = chưa được xếp hạng
playbook-quality-yellow-what = Xếp hạng chất lượng của { $phone } (WABA { $waba }) đã chuyển từ { $from } sang { $to }.
playbook-quality-yellow-why = Meta đánh giá chất lượng dựa trên phản ứng của người nhận với các tin nhắn gần đây của bạn: chặn, báo cáo và tỷ lệ đọc thấp. Xếp hạng trung bình là một lời cảnh báo. Nếu giảm xuống thấp, Meta có thể ngừng nâng hạn mức tin nhắn của số này hoặc hạn chế số này.
playbook-quality-red-what = Xếp hạng chất lượng của { $phone } (WABA { $waba }) đã chuyển từ { $from } sang { $to }.
playbook-quality-red-why = Xếp hạng thấp nghĩa là nhiều người đã chặn hoặc báo cáo các tin nhắn gần đây của bạn. Meta có thể giảm hạn mức tin nhắn của số này hoặc hạn chế nó, nên các tin nhắn tiếp theo có thể không đến được khách hàng.
playbook-quality-first-seen = Đây là xếp hạng khi chúng tôi đọc số điện thoại lần đầu, nên việc giảm hạng có thể đã xảy ra trước khi bạn kết nối WABA.
playbook-step-review-recent-sends = Xem lại những gì bạn gửi ngay trước khi giảm hạng: mẫu tin nhắn nào, gửi tới danh sách nào và tần suất ra sao.
playbook-step-pause-cold-sends = Tạm dừng hoặc giảm tin nhắn Marketing, nhất là với những người lâu rồi không nhận tin từ bạn.
playbook-step-check-opt-in = Chỉ gửi cho người đã đồng ý nhận tin và giúp họ dễ dàng hủy nhận (ví dụ bằng nút dừng nhận tin).
playbook-step-check-quality-insights = Trong WhatsApp Manager, mở Số điện thoại rồi Thông tin chi tiết để xem chi tiết chất lượng Meta đánh giá cho số này.
playbook-step-review-phone-number = Kiểm tra số điện thoại và xếp hạng chất lượng tại đây. Cảnh báo này sẽ tự được giải quyết khi xếp hạng phục hồi.
playbook-link-phone_number = Xem số điện thoại

## Alert Channels (ticket 25)
channel-test-title = Tin nhắn thử từ WABA Watchdog
channel-test-body = Kênh này đã được thiết lập: cảnh báo của kênh “{ $channel }” sẽ được gửi đến đây.
channel-test-link = Quản lý kênh
channel-footer = Bạn nhận được cảnh báo này vì kênh này đã được thêm vào một không gian làm việc WABA Watchdog. WABA Watchdog chỉ phân tích và đưa ra khuyến nghị, không bao giờ thay đổi bất cứ điều gì trong tài khoản WhatsApp của bạn.
## Budget Alerts (ticket 32)
budget-scope-workspace = Workspace của bạn
budget-scope-waba = WABA { $waba }
budget-conversion-missing = Một phần chi tiêu ước tính dùng đơn vị tiền khác nhưng không có tỷ giá, nên được đánh giá theo đơn vị tiền gốc.
alert-budget-warning-title = Ngân sách hằng ngày sắp đạt: { $scope }
alert-budget-warning-summary = Chi tiêu ước tính của { $scope } đã đạt { $percent } ngân sách ngày { $date }: { $spent } trên { $budget }.
alert-budget-exceeded-title = Đã đạt ngân sách hằng ngày: { $scope }
alert-budget-exceeded-summary = Chi tiêu ước tính của { $scope } đã đạt ngân sách ngày { $date }: { $spent } trên { $budget }.
playbook-budget-warning-what = Chi tiêu ước tính của { $scope } đã đạt { $percent } ngân sách hằng ngày vào { $date }: { $spent } trên { $budget }.
playbook-budget-warning-why = Với tốc độ này, ngân sách hằng ngày có thể bị vượt trước khi hết ngày. Hãy xem điều gì làm chi tiêu hôm nay tăng và quyết định giảm gửi hay tăng ngân sách.
playbook-budget-exceeded-what = Chi tiêu ước tính của { $scope } đã đạt ngân sách hằng ngày vào { $date }: { $spent } trên { $budget }.
playbook-budget-exceeded-why = Tin nhắn gửi sau khi đạt ngân sách vẫn phát sinh chi phí. Hãy xem điều gì làm chi tiêu hôm nay tăng và quyết định tạm dừng một phần việc gửi hoặc tăng ngân sách.
playbook-step-review-spend = Mở chi tiêu ước tính và xem phần phân tích để biết điều gì làm chi tiêu hôm nay tăng.
playbook-step-raise-budget = Tăng ngân sách hằng ngày, hoặc giảm tốc độ gửi trong phần còn lại của ngày.
playbook-link-spend = Mở chi tiêu ước tính
playbook-link-budget = Mở cài đặt ngân sách

## Frequency-Cap Failure spike (ticket 33): per-WABA window count, cooldown.
alert-frequency-cap-title = Lỗi do giới hạn tần suất tăng vọt: WABA { $waba }
alert-frequency-cap-summary = { $count } tin nhắn đã thất bại vì giới hạn Marketing theo từng người dùng của Meta đã chặn chúng trên WABA { $waba } trong cửa sổ { $window } phút.
playbook-frequency-cap-what = Nhiều tin nhắn trên WABA { $waba } đã thất bại vì giới hạn Marketing theo từng người dùng của Meta đã chặn chúng (lỗi do giới hạn tần suất).
playbook-frequency-cap-why = Meta giới hạn số tin nhắn Marketing mà mỗi người nhận được trong một khoảng thời gian ngắn. Khi lượt gửi chạm giới hạn đó, Meta không giao tin nhắn cho người đó, nên họ không bao giờ thấy tin. Điều này thường xảy ra sau khi một Template bị phân loại lại thành Marketing hoặc khi một chiến dịch gửi cho nhiều người cùng lúc. Cửa sổ này tính theo thời điểm trạng thái được gửi, nên một trạng thái đến chậm có thể hiển thị cửa sổ cũ hơn.
playbook-step-pause-marketing = Tạm dừng hoặc giảm tốc độ gửi Marketing cho đến khi đợt tăng vọt dừng lại. Lỗi do giới hạn tần suất nghĩa là Meta đã chặn các tin này như tin Marketing.
playbook-step-wait-for-cap-reset = Chờ cửa sổ giới hạn Marketing đặt lại trước khi gửi lại cho cùng những người đó. Giới hạn của Meta tính theo từng người trong một khoảng thời gian ngắn.
