# My Taskbar – hướng dẫn cho phiên làm việc mới

Taskbar liquid glass kiểu macOS cho Windows, viết bằng Rust, thay thế taskbar Windows. Cách dùng và cách phát hành nằm ở
[README.md](README.md); tệp này ghi những điều không nhìn thấy ngay trong mã: ràng buộc, lý do thiết kế, bẫy đã gặp, cách kiểm tra.

## Yêu cầu của người dùng

- Trả lời bằng **tiếng Việt**. Chữ trên giao diện cũng là tiếng Việt; chú thích trong mã là tiếng Anh.
- **RAM < 100 MB** là giới hạn cứng, nhẹ hơn Lucent. `scripts\measure.ps1` đo RAM riêng (private) của thanh và tiến trình canh giữ.
- Mọi thứ hiện ra phải cùng phong cách kính của thanh; không dùng giao diện gốc của Windows nếu tránh được.
- Kiến trúc rõ ràng, dễ mở rộng; ít mã, ít thư viện (chỉ các crate `windows*`, thêm `winresource` lúc build).
- Không để người dùng rơi vào cảnh không có taskbar nào.

## Trạng thái (01/01/2027, bản 1.6.1)

Đã xong: thanh, khay hệ thống, lịch, trung tâm điều khiển, menu, thông báo kính, kéo thả tệp, dải lấp dưới cửa sổ lớn, bảng Start, cài đặt / gỡ,
cập nhật OTA. Bộ cài: `dist\MyTaskbar-Setup.exe`.

Hai máy của người dùng: laptop ở nhà (2560x1600, 165 Hz, Intel UHD và RTX 3060 Laptop) và PC (2560x1440, 59 Hz, RTX 3060, không pin).
Cả hai chạy bản cài bằng bộ cài, `%LOCALAPPDATA%\Programs\My Taskbar\my-taskbar.exe`; trên laptop đã xác nhận khóa Run `My Taskbar` trỏ tới đó (24/12/2026).

**Chưa làm / chờ người dùng quyết định**
- Kho GitHub `thanhcongnguyenvibecode/my-taskbar` **công khai**; bản phát hành đầu tiên là v1.3.0 (23/12/2026), OTA tải từ đó.
  Phát hành bản mới là việc người dùng quyết định. Không tự làm.
- Bộ cài chưa ký số (SmartScreen cảnh báo). OTA chỉ dựa vào HTTPS và SHA-256 do GitHub công bố.

Mới ở 1.3.1: bảng Start bằng kính, bố cục như Start của Windows 11 (ghim, gần đây, nhóm, người dùng, nguồn).
Nút Start và phím Win (nhấn riêng) đều mở bảng này, ở giữa màn hình. Ctrl+Esc vẫn mở Start gốc.

**Chưa kiểm chứng**
- Dải lấp nhiều màu (1.6.1): đã thấy trên thanh thật (`--still`, 1920x1080, 01/01/2027) với cửa sổ thử ba khung, hai cửa sổ chia đôi, thu nhỏ / mở lại. Ứng dụng thật, lúc cuộn trang và laptop 150 % thì chưa.
- Bảng clipboard (Win+V) và emoji (Win+.) (1.6.0): người dùng đã thử trên PC, báo ổn (31/12/2026), không nói rõ với ứng dụng nào. Chưa thấy tệp emoji vừa dùng được ghi, nên chưa chắc đã chọn emoji nào. `insert.ps1` đã viết nhưng chưa chạy. Laptop 150 % thì chưa.
- Trang Wi-Fi (1.6.0): PC không có Wi-Fi, mới thử bằng mạng giả trong test và ảnh vẽ. Trên laptop chưa thử gì: đọc danh sách, vào mạng đã lưu, mạng mới, sai mật khẩu, ngắt, quyền Vị trí.
- Trang Chiếu và Chế độ nguồn trong trung tâm điều khiển (1.5.1): mới đọc trạng thái trên PC một màn hình, gói nguồn High performance; chưa đổi chế độ chiếu hay chế độ nguồn thật. **Đừng tự bấm Chiếu khi thử: màn hình có thể tắt.**
- Thanh hiện ở mép dưới lúc toàn màn hình (1.5.0): đã thử với cửa sổ giả video (`edge.ps1`), người dùng đã thử YouTube thật, được. Game thật và màn hình phụ thì chưa.
- Kéo tệp từ bảng Start (1.5.0): đã kéo thật vào cửa sổ thử, cả đi qua icon (`give.ps1`). Photoshop, Illustrator, CapCut thật thì chưa; hình đi theo con trỏ cũng chưa xem.
- Bảng Start hai cột khi tìm (1.5.0): đã chạy thật với bản thử (tìm, icon lớn, lệnh của ứng dụng); chưa bấm thật các lệnh bên phải.
- Kéo xếp icon, Win+1 đến 9, chấm đỏ (1.5.0): đã thử phần kéo trong bộ nhớ (`moving_an_app`) và xác nhận thanh giữ được hai hotkey; chưa kéo bằng chuột thật, chưa bấm phím thật, chưa có thông báo thật.
- Trang âm thanh (1.5.0): đọc đúng thiết bị và ứng dụng; mới "chọn lại" đúng thiết bị đang dùng, chưa đổi sang thiết bị khác, chưa kéo âm lượng từng ứng dụng.
- Độ sáng màn hình rời và kéo / lăn âm lượng: người dùng đã thử trên PC, đều được. Laptop với màn hình rời (Second screen only, mở rộng, nhân đôi), HDR và nút loa kèm pin thì chưa.
- RAM từ 1.4.0 trên laptop thật (150 %, hai card).
- Bấm icon của app nhiều cửa sổ thì hiện bảng xem trước (1.3.9): chưa thử tự động trên thanh thật.
- Xem trước cửa sổ: hơn 8 cửa sổ; cửa sổ chạy quyền quản trị. Người dùng thấy lần hiện đầu hơi chậm, nhưng chấp nhận (24/12/2026).
- Thanh trên màn hình phụ: mới thử bằng cách chia đôi một màn hình (`two.ps1`). Chưa thử màn hình thật: cắm / rút, khác tỉ lệ, màn hình bên trái (tọa độ âm), laptop hai card.
- Cửa sổ bay dưới ghi chú: mới thử bằng cửa sổ thử; Illustrator thật và nút thu nhỏ của cửa sổ bị che thì chưa.
- Bảng Start: bấm mở một mục trong "Chương trình khác" (mới thử tìm, 28/12/2026).
- Bảng Start: hộp thoại Gỡ cài đặt của ứng dụng Store; Chạy với quyền quản trị; mở tệp gần đây từ menu. Phần còn lại của menu chuột phải đã thử (24/12/2026).
- Bảng Start: các mục Ngủ, Khóa, Đăng xuất, Khởi động lại, Tắt máy (**đừng tự bấm khi thử**); gõ tiếng Việt bằng bộ gõ thật.
- Ảnh xem trước trong thông báo của Snipping Tool thật (mới thử bằng thông báo giả lập). Thông báo Zalo thật đã đúng (24/12/2026).
- Kéo tệp thật vào Illustrator (mới xác nhận Illustrator 2022 nhận tệp ảnh).
- Bấm các công tắc Wi-Fi, Bluetooth, máy bay, phát Wi-Fi: mới xác nhận đọc đúng trạng thái. **Đừng tự bấm khi thử, sẽ mất mạng.**
- "Mạng dây"; theme sáng với giao diện mới.
- Windows 10, máy khác, màn hình ngoài, đổi độ phân giải, sleep / resume, Explorer khởi động lại, tự chạy sau khi đăng nhập thật.

**Giới hạn đã biết**
- Màn hình phụ dựng đứng: kính không có hình nền phía sau. Thông báo, khay và trung tâm điều khiển chỉ có trên màn hình chính.
- Tiết kiệm pin, VPN, truyền... chỉ mở trang hoặc bảng của Windows. Truyền (Win+K): Windows không có API công khai để app thường kết nối màn hình không dây.
- Thông báo: ảnh đại diện thay bằng icon ứng dụng; chưa gõ trả lời được. App tự vẽ thông báo phải thêm vào `SELF_DRAWN`.
- Máy bay và ánh sáng đêm dùng cơ chế Windows không công bố (`system/switches.rs`), có thể hỏng ở bản Windows sau.

## Kiến trúc

Một luồng chính giữ toàn bộ trạng thái trong `Bars` (`bar/all.rs`): một `Bar` cho mỗi màn hình, màn hình chính trước. Việc có thể thuộc màn hình khác (thu nhỏ, mở cửa sổ, ghim) thì `Bar` đẩy vào `out` (`Cross`), `Bars` làm. `wndproc` (`window.rs`) chỉ xếp sự kiện vào hàng đợi; vòng lặp trong `main.rs` lấy ra và
gọi `Bars::handle`, rồi `Bars::frame` nếu có gì cần vẽ. Không có gì chuyển động thì ngủ trong `GetMessage`. Việc chậm nằm ở luồng khác và báo về bằng
`PostMessage` tới cửa sổ `input`:

| Tin nhắn | Từ | Nghĩa |
|---|---|---|
| `WM_BACKDROP` (APP+1) | `render/capture.rs` | Nền phía sau đã đổi |
| `WM_TRAY` (+2) | `system/tray.rs` | Icon khay đổi |
| `WM_CONTROLS` (+3) | `system/controls.rs` | Âm lượng, sóng... đổi (luồng chỉ sống khi bảng mở) |
| `WM_UPDATE` (+4) | `update.rs` | Trạng thái cập nhật đổi |
| `WM_DRAG` (+5) | `system/drop.rs` | Đang kéo gì đó trên thanh |
| `WM_TOASTS` (+6) | `system/toasts.rs` | Danh sách thông báo đổi |
| `WM_PRESSED` (+7) | `bar/flight.rs` | Vừa nhấn chuột vào nút thu nhỏ của một cửa sổ |
| `WM_ENTRIES` (+8) | `system/start.rs` | Danh sách hoặc icon của bảng Start đổi (luồng chỉ sống trong lúc đọc) |
| `WM_SHOT` (+9) | `system/screenshot.rs` | Thanh vừa hiện trong ảnh chụp: hẹn giờ để ẩn lại |
| `WM_ICONS` (+10) | `system/apps.rs` | Đọc xong icon của ứng dụng |
| `WM_SWEEP` (+12) | `system/winkey.rs` | Vừa nhấn Win+D / M / Down, phím đang bị giữ lại |
| `WM_SCREENS` (+13) | `system/taskbar.rs` | Explorer vừa hiện taskbar trên một màn hình phụ |
| `WM_FOUND` (+14) | `system/find.rs` | Có kết quả tìm tệp, hoặc icon của chúng (luồng chỉ sống khi bảng Start mở) |
| `WM_SPEAKER` (+15) | `system/speaker.rs` | Âm lượng hoặc thiết bị âm thanh đổi (luồng sống suốt, chỉ thức khi Windows báo) |
| `WM_GIVEN` (+16) | `system/drop.rs` | Kéo tệp từ bảng Start ra ngoài đã xong (luồng chỉ sống trong lúc kéo) |
| `WM_CLIPS` (+17) | `system/clips.rs` | Đọc xong lịch sử clipboard, hoặc một ảnh trong đó (luồng chỉ sống trong lúc đọc) |
| `WM_VERBS` (+11) | `system/verbs.rs` | Shell đã trả lời chuột phải trên một ứng dụng của bảng Start có những lệnh gì |

Các cửa sổ, đều thuộc lớp `MyTaskbar`: `view` (hình của thanh, chuột đi xuyên qua), `input` (gần như trong suốt, nhận chuột và kéo thả), `panel` (Start / lịch / điều khiển / icon ẩn / menu,
nhận tiêu điểm), `popup` (menu cạnh bảng Start, không lấy tiêu điểm: phím tới `panel` rồi mới chuyển sang nó), `preview` (xem trước cửa sổ, không lấy tiêu điểm), `banner` (thông báo, không lấy tiêu điểm), `strip` (dải lấp đáy màn hình, nằm ngay sau cửa sổ lớn),
`sky` (`bar/flight.rs`: chỉ hiện trong lúc cửa sổ bị hút vào / chui ra khỏi icon, nằm ngay sau `view`, chuột đi xuyên qua; đoạn trong thanh do chính thanh vẽ, trên kính và dưới icon).

Tiến trình thứ hai, `my-taskbar.exe --guard <pid>`, chờ thanh kết thúc theo bất kỳ cách nào rồi hiện lại taskbar Windows và thông báo gốc.
Nó cũng hỏi thanh mỗi 3 giây (`system/hang.rs`): 3 lần liền không trả lời thì ghi các luồng vào `%APPDATA%\my-taskbar\hang.dmp`, tắt thanh, trả lại taskbar (10–12 giây sau khi treo) rồi hỏi có mở lại không.
Đọc tệp đó bằng `python -I scripts\test\dump.py`. Chỉ thấy khi luồng chính ngừng nhận tin nhắn; thanh vẽ sai mà vẫn trả lời thì không.

Tiến trình thứ ba, `--icons <cỡ>`, đọc icon cho thanh và bảng Start (`system/icons.rs`) và chỉ sống trong lúc đọc.
Tiến trình thứ tư, `--verbs <ứng dụng>`, hỏi shell có những lệnh gì cho một ứng dụng (`system/verbs.rs`), khoảng một phần mười giây.

Muốn thêm: bảng mới → một `View` trong `src/panel/`; việc mới cho menu → một `Action`; nút trong trung tâm điều khiển → `ROUNDS` trong `panel/control.rs`,
và nếu bật tắt được thì thêm `Command` + `State` trong `system/controls.rs`.

## Bẫy đã gặp, đừng làm lại

**Đồ họa**
- Luồng chụp nền phải có **thiết bị D3D riêng**, dù nó tốn 13 MB trên NVIDIA và khoảng 20 MB trên Intel. Dùng chung thì `AcquireNextFrame` và `Map` khóa luồng vẽ tới 435 ms. Bản 1.4.2 dùng chung mà không chờ gì bên trong
  D3D: mọi phép đo vài phút đều đẹp, nhưng sau vài phút dùng thật thanh **treo hẳn** (28/12/2026, hai lần trong một giờ). Đừng phát hành thay đổi kiểu này khi chưa chạy thật nhiều giờ.
- Hai thiết bị đó phải tạo với `PREVENT_INTERNAL_THREADING_OPTIMIZATIONS`; thiếu cờ này driver Intel ngốn thêm khoảng 20 MB mỗi thiết bị, vượt 100 MB.
- Đừng để `Map` chờ GPU: driver NVIDIA chờ bằng cách quay vòng, 6,5 ms cả một nhân cho mỗi khung (15 % CPU khi cuộn trang). `Capture::settle` ngủ tới khi GPU xong rồi mới đọc.
- Bề mặt của bảng tạo lúc mở, bỏ lúc đóng, rồi gọi `trim` / `release_unused`; nếu không bộ nhớ không được trả.
- Mỗi lần thanh vẽ, vùng đó lại bị báo "đã đổi". `capture.rs` so ảnh thu nhỏ để không tự vẽ lại mãi. Khung đầu tiên của duplication có thể rỗng (`LastPresentTime == 0`).
- Các cửa sổ của thanh bị loại khỏi ảnh chụp (`WDA_EXCLUDEFROMCAPTURE`). `system/screenshot.rs` cho chúng hiện lại khoảng 2,5 giây khi bấm phím chụp
  (hoặc khi công cụ trong `TOOLS` ở trước), trong lúc đó kính giữ hình cũ. Quay và chia sẻ màn hình vẫn không thấy thanh; script chụp bằng GDI cần `--still`.
- Icon ứng dụng đọc ở luồng khác (`apps::load_icons`): một icon có thể mất 80 ms. Vài khung 30-70 ms ở lần chạy đầu của một exe mới là driver biên dịch shader.
- Đã thử, không đáng: giảm lấy mẫu ở viền kính (bớt ~10 % GPU khi rê chuột), đổi bộ lọc vẽ icon (không đổi).
- Cửa sổ rộng hết màn hình bay cùng dải lấp bên dưới (`ground` trong `flight.rs`); hình chỉ được bỏ khi dải thật đã hiện được 60 ms (`SETTLE`), nếu không hình nền lộ ra một khung.
- Dải lấp là **màu phẳng**, tối đa 4 phần cạnh nhau (`render/tone.rs`: cửa sổ chia đôi, khung bên của một cửa sổ), không phản chiếu: bản phản chiếu chạy sau nội dung đang cuộn nên trông như lag. Màu là màu gặp nhiều nhất ở hàng điểm ảnh
  ngay trên mép (`most` trong `tone.rs`), chỉ đổi khi đã đứng yên 250 ms, hoặc ngay khi cửa sổ khác lên thay (`strip.rs`). Kính của thanh thấy cùng màu đó
  (`Gpu::extend`), nên cuộn trang không làm thanh vẽ lại; lúc đó chỉ hàng điểm ảnh kia được đọc, 10 lần mỗi giây (`Gpu::slow`, `Bar::attend`).
  Ảnh nền vì vậy cũ đi: tới khi có ảnh mới, kính thấy màu của dải (`Gpu::stale`), không thấy ảnh cũ.
- Dải nhớ màu của từng cửa sổ (`Strip::known`): chờ chụp được màu mới thì mỗi lần thu nhỏ / mở lại dải nháy màu cũ khoảng 0,2 giây. Trong lúc cửa sổ bay,
  màu nghe được bị bỏ qua (`Bar::hear_tone`), vì hình đang bay cũng nằm trong ảnh chụp. Cửa sổ gặp lần đầu vẫn phải chờ.
- Ảnh nền chia sẻ chỉ bằng nửa cỡ mỗi chiều (`capture.rs`, và `- 1` ở mip trong `glass.hlsl`): đã so ảnh, kính không khác.
- `Surface::kept` giữ lớp kính đã vẽ: nền và `Glass` không đổi thì khung sau chỉ chép lại. Thêm gì vào shader phụ thuộc thời gian thì phải đưa vào `Glass`.
- Đổi vùng chụp **không** tạo lại duplication (mất ~40 ms): khung nào cũng chứa cả màn hình. Chỉ tạo lại khi 500 ms không có khung mới.
- `backdrop_changed` chỉ vẽ lại cửa sổ nằm gần chỗ nền vừa đổi (`Shared::changed`). Cửa sổ kính mới phải được thêm vào đó.
- Chữ được dàn một lần rồi giữ trong `Fonts::done`. Đừng đo thời gian một khung bằng cách chờ GPU xong: nó gồm cả chờ màn hình (5 ms ở 165 Hz); hãy đếm khung.
- Xem trước cửa sổ (`panel/preview.rs`) dùng DWM thumbnail: hình sống, không tốn RAM của thanh. Thumbnail nằm **dưới** những gì DirectComposition vẽ, nên bảng khoét một
  lỗ bo góc (`Ui::hole`) đúng bằng hình; lỗ lớn hơn hình thì nhìn xuyên xuống nền. Bảng khác muốn có hình sống: trả về `View::thumbs`.
- Khay thu gọn chỉ giữ một icon (`tray::kept`), theo ý người dùng: có app xoay icon liên tục (DisplayCAL: 8 hình), mỗi hình làm thanh vẽ lại.
- Icon ẩn nằm trong bảng `panel/tray.rs` (29/12/2026): trước đó thanh tự dài ra và mọi icon bị xê dịch. Bấm trái không đóng bảng, vì đóng thì lần bấm thứ hai
  của bấm đúp không tới được app; bảng tự đóng khi app lấy tiêu điểm.
  Trừ khi app mở menu chuột phải: bảng ở lại tới khi menu đóng (`Panel::menu`, `window::menu_above`: nhiều app tự vẽ menu, nên nhìn cửa sổ không khung nằm trên bảng).
- Icon từ shell là alpha thường, phải đổi sang premultiplied, nếu không viền bị răng cưa.
- Shader được biên dịch trong `build.rs`; lúc chạy không nạp `d3dcompiler`.

**Windows**
- Hoạt ảnh thu nhỏ của Windows đã chạy **trước** khi `HSHELL_GETMINRECT` tới, và mọi lệnh DWM gọi lúc đó bị giữ hơn 0,1 giây. Phải tắt nó từ trước: `flight.rs` làm việc này
  khi thanh tự thu nhỏ, hoặc khi chuột nhấn xuống ở vùng nút thu nhỏ (`EVENT_SYSTEM_CAPTURESTART`).
- Win+D, Win+M, Win+Down: `winkey.rs` giữ phím lại, báo `WM_SWEEP`, thanh chụp hình rồi mới gửi phím đi (`pass_on`). Lúc giữ phải gửi thêm phím ảo 0xFF, nếu không Windows tưởng
  phím Win nhấn riêng và mở Start gốc. Win+D lần hai: các cửa sổ bay lên trước, gần tới nơi mới gửi phím, để chính Windows mở lại. Windows mở từng cửa sổ một và lộ màn hình nền thêm một lần ở giữa: hình phải đứng yên tới khi xong (`SETTLED`), nếu không sẽ nháy. Cửa sổ bị cửa sổ khác che kín
  không bay, chỉ tắt hoạt ảnh gốc (`quiet`). Win+Down chỉ bay khi cửa sổ sẽ thu nhỏ (`apps::drops`).
- Hút vào icon vẽ bằng một ảnh chụp và shader `genie`. Đừng ghép từ nhiều DWM thumbnail: 120 dải chỉ được 36 hình/giây. Ảnh và vùng vẽ nhỏ hơn thật 2-3 lần (`coarse`):
  để nguyên cỡ thì RAM lên 144 MB. Chỉ giữ ảnh của 5 cửa sổ thu nhỏ gần nhất (`KEEP`); cửa sổ cũ hơn mở lại bằng hoạt ảnh gốc.
- Ảnh bay mờ hơn cửa sổ thật, nên cắt thẳng sang cửa sổ trông như giật. Khi mở lại, cửa sổ thật được gọi lên **trước** khi ảnh tới nơi (`ASK`), có 40 ms để tự vẽ
  (`PAINT`), rồi ảnh tan dần (`FADE`). Cửa sổ phải nằm sau `sky` cả lúc được đưa lên (`raise_behind`), nếu không nó nháy nét một khung. Chỉ ảnh của cửa sổ
  thu nhỏ gần nhất giữ nguyên cỡ chụp.
- Có cửa sổ khác nằm trên (ví dụ một ghi chú luôn nổi trên cùng) thì chụp màn hình sẽ dính nó. Khi đó `flight.rs` xin hình từ chính cửa sổ (`system/print.rs`, `PrintWindow`,
  15-50 ms, Illustrator 80-115 ms) ở luồng khác, chờ tối đa 150 ms (`ANSWER`), quá thì dùng hoạt ảnh gốc. `sky` phải là topmost **trước** khi được đặt sau ghi chú: đặt sau cửa sổ topmost
  cuối cùng thì nó thành cửa sổ thường, và cửa sổ mở lại nhảy lên trên nó.
- Windows có lúc để cửa sổ thường nằm trên `view` dù nó vẫn mang cờ topmost (gặp 25/12/2026, chưa rõ cái gì gây ra): icon phóng to bị cắt ngang ở mép vùng làm việc,
  dải lấp có thể che cả thanh. `window::keep_on_top` nhìn thứ tự thật, không nhìn cờ, và đưa nó lên lại khi rê chuột vào hoặc khi cửa sổ đổi.
  Phải `HWND_NOTOPMOST` rồi mới `HWND_TOPMOST`: chỉ gọi `HWND_TOPMOST` thì Windows trả về thành công mà không làm gì. Lỗi này chỉ lộ ra khi thanh được **Explorer** khởi động,
  chạy từ shell của phiên thì không thấy. `MB_TOPMOST` của hộp thoại cũng bị bỏ qua như vậy (`setup::ask`).
- Màn hình phụ có thanh khi và chỉ khi Windows có taskbar ở đó (`Shell_SecondaryTrayWnd`), nên công tắc trong Cài đặt của Windows vẫn có tác dụng. Taskbar gốc chỉ bị ẩn
  sau khi thanh ở đó đã chạy được. Mỗi thanh có `Gpu` riêng (màn hình ngoài của laptop có thể nối vào card khác), nhưng các màn hình cùng card chung một `Device`: không chung thì hai thanh là 100–106 MB. Một tiến trình chỉ được nhân bản mỗi màn hình một lần.
- Tiến trình canh giữ phải là con của Explorer (`spawn_under_explorer`), nếu không đóng terminal sẽ giết cả hai và mất taskbar.
- Khi thoát gọi `TerminateProcess`: giải phóng đối tượng GPU từng mất vài giây.
- Cửa sổ thông báo của Windows luôn "visible", chỉ bị cloak: phải nghe `EVENT_OBJECT_UNCLOAKED`. `EnumWindows` không liệt kê nó, dùng `FindWindowExW`.
- Tên các ô chữ trong thông báo Windows khác nhau theo máy: `Title` hoặc `Title2`, `MessageText` hoặc `MessageText2`. `toasts.rs` bỏ số ở cuối.
- Ảnh lớn trong thông báo (ảnh vừa chụp) lấy bằng `PrintWindow` từ bản gốc đang trong suốt. Ô ảnh luôn có trong cây UI Automation và chỉ có kích thước
  sau chữ một chút: thông báo chờ tới 250 ms để biết có ảnh không, rồi tới 800 ms cho ảnh tải xong; hiện sớm hơn thì nó nháy hai lần.
- Nút đóng trong thông báo Zalo (`closebtn`) là chữ "b" của một font icon: UI Automation đọc nó như nội dung. `popup.html` dựng giống trang thật của Zalo.
- Zalo trên PC **không** dùng thông báo Windows mà tự vẽ cửa sổ 354x82 (Electron), nội dung chỉ đọc được khi đang hiện.
- Thông báo gốc chỉ được làm trong suốt, vẫn là bản chính: bấm trên bản kính sẽ được chuyển sang nó. Không đọc được chữ
  trong 1,2 giây (`toasts.rs`) thì trả lại bản gốc: app vừa khởi động có thể trả lời chậm hơn mốc đó ở lần đầu.
- Kéo tệp ra ngoài (`drop::give`) chạy ở luồng riêng: `DoDragDrop` là một vòng lặp, ở luồng chính thì thanh đứng yên và không đưa được cửa sổ lên để thả vào. Luồng đó phải `AttachThreadInput` với luồng chính, nếu không nó không biết nút chuột đang giữ;
  và phải tự xem nút còn giữ không trước khi bắt đầu, nếu không tệp bị thả ngay tại chỗ.
- Thả tệp luôn trả về COPY hoặc LINK, không bao giờ MOVE: MOVE khiến nguồn xóa tệp gốc.
- Mục `shell:AppsFolder` không nhận thả tệp; `drop.rs` có đường dự phòng qua exe và `ActivateForFile`.
- Ghim của Start gốc lấy bằng `Export-StartLayout` (PowerShell, ~1 giây) một lần mỗi lần chạy, tới khi người dùng đổi ghim trong bảng: khi đó
  `%APPDATA%\my-taskbar\start-pins.txt` là bản chính. Nhóm ứng dụng của Windows không đọc được: `group` trong `system/start.rs` đoán theo từ khóa.
- Bảng Start được đọc trước 3 giây sau khi thanh chạy (`TIMER_AHEAD`): đọc lúc mở thì lần đầu phải chờ `Export-StartLayout` rồi mới tới icon.
- Khi tìm, chỉ mũi tên hoặc nút `›` mới đổi mục đang chọn (`Start::chosen`), rê chuột thì không: chuột phải đi ngang các dòng khác để sang cột phải, đổi theo thì dễ bấm nhầm Gỡ cài đặt của ứng dụng khác.
  Lệnh tới chậm chỉ được nhận nếu còn đúng mục đang chọn (`offer`).
- Thứ đã mở sau khi gõ gì được nhớ ở `%APPDATA%\my-taskbar\choices.txt` (`system/choices.rs`, tối đa 300 dòng, chỉ trên máy) và lên đầu lần sau. Chỉ ứng dụng và chương trình, không có tệp: kết quả tệp tới sau, đưa lên đầu thì các dòng khác chạy khỏi con trỏ.
- Đã xem `qivarnq3g/gonavo` (31/12/2026, GPL-3.0: chỉ học ý tưởng): đọc thẳng MFT, khoảng 3 ms nhưng dịch vụ quyền hệ thống giữ khoảng 107 MB. Không theo: chỉ mục của Windows trả lời trong 20–95 ms, không tốn RAM của thanh.
- Hỏi lệnh phải ở tiến trình riêng: làm trong thanh thì shell nạp phần mở rộng của mọi chương trình và giữ luôn (+4,6 MB). Icon lớn cũng vậy, tiến trình đọc nó nghỉ ngay sau khi đọc; `ALONE` không cho hai tiến trình này chạy cùng lúc.
- Lệnh chuột phải trong bảng Start hỏi từ `IContextMenu` của chính Windows (`verbs.rs`, ~100 ms, luồng riêng) và cũng do nó thực hiện. Tệp gần đây lấy từ
  `IApplicationDocumentLists`. Lệnh riêng trong jump list của từng app (như "Cửa sổ ẩn danh") nằm trong tệp không công bố: không có. Với tệp thì không hỏi shell: nó nạp mọi phần mở rộng vào thanh.
- Chương trình không có trong Start Menu (chỉ giải nén, như LK Magic) lấy từ chỉ mục Windows Search qua OLE DB (`system/index.rs`, ~50 ms, luồng nền), đọc cả danh sách
  một lần mỗi lần mở bảng rồi lọc trong bộ nhớ: đừng hỏi chỉ mục theo từng phím. Ổ đĩa hoặc thư mục không được Windows lập chỉ mục thì không có. Trong thư mục có tệp exe
  trùng tên thư mục thì chỉ tệp đó hiện, các exe khác là phần phụ (`choose`).
- Người dùng chỉ cần tìm tệp trong Downloads (28/12/2026), đã có sẵn trong chỉ mục. Đừng thêm ổ D (578.000 tệp, phần lớn là đệm của Zalo) hay ổ G (Google Drive) vào chỉ mục Windows.
- Tìm tệp (`system/find.rs`): `CONTAINS` theo đầu từ trước (7–40 ms, tự bỏ dấu, `d` = `đ`), rồi `LIKE` cho chữ nằm giữa từ khi mỗi từ có từ 3 chữ (chữ ngắn hơn thì `LIKE` mất tới 450 ms).
  Câu hỏi cũ bị bỏ ngay khi có phím mới. Kết quả luôn nối vào **dưới** những gì đã hiện, để không có gì chạy khỏi con trỏ. Loại thư mục rác bằng `NOT SCOPE` ngay trong câu hỏi.
- Icon cho thanh và bảng Start đọc ở tiến trình riêng: shell giữ mọi icon đã đọc tới khi tiến trình kết thúc, cỡ trên 48 px thì giữ bản 256x256 (tỉ lệ 150 %: 44 MB cho 200 ứng dụng).
  `IImageList2::DiscardImages` không trả lại bộ nhớ (đã thử). Ý tưởng từ `fursonek/smooth` (GPL-3.0: chỉ học ý tưởng, không chép mã).
- Hình thu nhỏ trong kết quả tìm (`find::show`): kho hình của chính Windows, 0,6 ms khi đã có, 12–150 ms khi chưa. Luồng và tiến trình đọc riêng, để một video nặng không giữ kết quả của phím sau.
  Tiến trình đọc nằm trong một job tự đóng cùng thanh: kẹt ở tệp hỏng thì nó không biết thanh đã tắt, và bản cập nhật sẽ không thay được exe.
- Cửa sổ của vài ứng dụng Store (Photos) không khai AUMID, và exe của chúng không có icon: hỏi tiến trình (`package_aumid` trong `apps.rs`).
- Âm lịch tự tính theo UTC+7 (`panel/lunar.rs`). Đừng thay bằng lịch của Windows: đó là lịch Trung Quốc (UTC+8), có năm lệch Tết (2007, 2030). Test đi từng ngày từ 1900 đến 2200:
  điểm sóc thật có thể lệch gần một ngày so với chu kỳ đều, về cả hai phía.
- Đầu bảng lịch nói về ngày đang chọn (`Calendar::chosen`); việc theo ngày sau này gắn vào đó. Chi tiết ngày âm (giờ hoàng đạo, ngày kỵ...) không tự làm: mở
  `xemlicham.com/am-lich/nam/N/thang/N/ngay/N` theo ý người dùng (29/12/2026). Người dùng muốn phần đầu ít chữ.
- Mở tệp phải kèm thư mục của nó (`open_with`): chương trình giải nén có thể tìm tệp của mình ở thư mục hiện hành.
- Icon cho bảng Start xin đúng cỡ, không `BIGGERSIZEOK`: gần 200 icon cỡ 256 px sẽ vượt giới hạn RAM.
- Phím Win: `system/winkey.rs` nuốt lần nhả phím, gửi Win + phím ảo 0xE8 (đã đăng ký hotkey) rồi mới nhả. Nhờ vậy Start gốc không mở và thanh được quyền
  lấy tiêu điểm; chỉ `PostMessage` thì `SetForegroundWindow` bị từ chối. Khi cửa sổ chạy quyền quản trị ở trước, hook không nhận phím và Start gốc mở.
- Win+số: hook nuốt phím, xếp số vào `NUMBERS` rồi gửi phím ảo 0x97 đã đăng ký hotkey, cùng lý do như phím Win (quyền lấy tiêu điểm). Win+Ctrl / Alt+số vẫn của Windows. Cửa sổ quyền quản trị ở trước thì Windows nhận, theo thứ tự của taskbar gốc.
- Win+V, Win+. và Win+; cũng vậy, với phím ảo 0x98 và 0x99 (`panel_for`). Bảng lấy tiêu điểm, nên chọn xong phải trả về `Bar::foreground`, chờ tới khi đúng cửa sổ đó ở trước rồi mới gõ (`system/insert.rs`); không về được thì không gõ gì, để không dán nhầm chỗ.
  Nút "Bảng của Windows" gửi phím qua `pass_on`: `press` thì hook của chính thanh giữ lại.
- API clipboard của WinRT chỉ chạy ở luồng STA, và nó không cho biết mục nào được ghim. Nội dung chỉ giữ khi bảng mở; đóng thì xóa cả `Fonts::done`. Bài thử chỉ được in số lượng và độ dài, không in nội dung.
- Đừng để Direct2D vẽ emoji màu trong thanh: vẽ hết danh sách tốn 110 MB và không trả lại (31/12/2026, đo được 145 MB trên thanh thật). `render/signs.rs`: tiến trình phụ `--signs <px>` vẽ một lần (2 giây, từng đợt 24 hình), cất ở `%APPDATA%\my-taskbar\emoji-<px>-*.bin`; đổi danh sách hoặc font thì vẽ lại.
  Đừng đưa ảnh đó vào kho mã: hình là của font Segoe UI Emoji. Chữ trong clipboard vì vậy cũng vẽ emoji không màu (`Ui::lines`).
- Chỗ đang gõ (`system/caret.rs`): con trỏ của Windows, rồi `OBJID_CARET` (trình duyệt, Electron, Office), rồi UI Automation, cuối cùng là chuột; chờ tối đa 150 ms. Không hỏi UI Automation với cửa sổ `Chrome_*`: trình duyệt sẽ dựng cây trợ năng cho mọi trang từ đó về sau.
- Emoji nằm trong `src/panel/emoji.txt`, tên tiếng Việt đứng trước, từ khóa sau, tiếng Anh sau `|`; `LIKE` trong `emoji.rs` nối các từ cùng nghĩa. Mặt chữ dùng `|` trước tên vì có dấu cách bên trong. Emoji hay dùng lưu ở `%APPDATA%\my-taskbar\emoji.txt`. GIF, màu da và cờ thì không có.
- Bấm giữ trên thanh dùng `SetCapture`, nên lúc thả phải tự xem con trỏ còn ở trên thanh không (`let_go`) mới coi là bấm. Esc khi đang kéo đi qua hook (`watch_escape`), vì thanh không bao giờ có tiêu điểm.
- Chấm đỏ chỉ biết những thông báo thanh nhìn thấy: Không làm phiền và lúc toàn màn hình thì không có. Thông báo Windows chỉ cho tên ứng dụng; `owner` trong `toasts.rs` tìm ra exe qua Start.
- Lúc có gì toàn màn hình (`Bar::full`), thanh chỉ hiện khi được gọi (`called`): chuột ở đúng hàng điểm ảnh cuối 0,18 giây, vì nút của trình phát nằm ngay phía trên. Xem chuột bằng hẹn giờ 90 ms chỉ chạy lúc đó, không đặt cửa sổ nào lên trên video.
  Dải lấp không bao giờ hiện cùng (`cover` xét `full`), theo ý người dùng. Game nhận ra bằng con trỏ bị ẩn hoặc bị khóa (`system::playing`). Bảng của thanh có tiêu điểm thì `refresh` phải nhìn cửa sổ trước nhất của màn hình, nếu không nó tưởng video đã hết.
- Bài thử gửi tin nhắn giả vào thanh thì bảng mở ra không có tiêu điểm và không tự đóng khi bấm ra ngoài: muốn thử việc đóng thì phải bấm chuột thật.
- Trong lúc kéo, Windows có thể không cho đổi tiêu điểm; `raise` khi đó đưa cửa sổ lên trên bằng topmost rồi bỏ topmost.

- Độ sáng (`system/brightness.rs`): chỉ những màn hình đang sáng theo `QueryDisplayConfig`. Driver `\\.\LCD` có thể vẫn trả lời khi màn laptop đang tắt, nên không được hỏi nó trước.
  Màn hình rời trả lời qua cáp mất khoảng 60 ms, có cái lâu hơn: chỉ hỏi ở luồng riêng. Chiều cao bảng lấy từ lần đọc trước (`known`), đọc lại khi màn hình đổi.
- Loa và trung tâm điều khiển là **một nút**, theo ý người dùng (30/12/2026): bấm thì mở, kéo ngang quá 6 dip hoặc lăn thì chỉnh âm lượng. Icon loa vẽ bằng `Ui::speaker`, không lấy từ font.
- Chiếu (`system/project.rs`): `SetDisplayConfig` với `SDC_VALIDATE` cho biết chế độ nào dùng được mà không đổi gì; chế độ không dùng được thì mờ và không bấm được. Chế độ nguồn (`switches::power_mode`) chỉ có khi gói nguồn là Balanced.
- Wi-Fi (`system/wifi.rs`): từ Windows 11 24H2 danh sách mạng cần quyền Vị trí (kể cả "cho ứng dụng trên máy tính"), và Windows có thể hỏi ở lần đầu; vì vậy chỉ gọi khi trang Wi-Fi mở, đừng gọi lúc khởi động.
  Hồ sơ mạng với mật khẩu mới được ghi trước khi kết nối; không vào được thì xóa hoặc trả lại hồ sơ cũ, kể cả khi bảng đã đóng (`finish`). Mạng đã hiện thì giữ nguyên chỗ (`arrange`), để không bấm nhầm.
  Mạng cần tài khoản hoặc chứng chỉ thì mở danh sách của Windows. Mật khẩu mặc định bị che, một phần vì `Fonts::done` giữ lại mọi chữ đã vẽ.
- Chọn thiết bị phát (`switches::set_output`) dùng `IPolicyConfig`, giao diện Windows không công bố. Âm thanh vòm không có API: để ở trang của Windows.
- Lệnh ẩn / hiện taskbar gốc phải là `ShowWindowAsync`: `ShowWindow` chờ Explorer, Explorer treo thì thanh treo theo.

**Khi làm việc trong phiên trợ lý**
- Ghi vào HKCU hoặc AppData từ shell của phiên có thể chỉ vào **bản sao riêng của ứng dụng Claude**. Cần registry thật thì dùng tab Terminal của người dùng.
- Bật thanh cho người dùng bằng `explorer.exe "<đường dẫn đầy đủ của bản cài>"`, đừng chạy từ shell. `target\release` có thể là bản cũ hơn.
- Nếu thanh đang chạy từ `target\release\my-taskbar.exe` thì tệp đó bị khóa: tắt nó trước khi build bản release, và **bật lại bản cài khi xong**.
- Màn hình **tắt** thì Windows không dựng khung hình: không có nền, không có dải lấp, bảng nào cũng chờ hết 250 ms. Đừng đo hiệu năng lúc đó
  (`Get-PnpDevice -Class Monitor -PresentOnly` trống là đang tắt).
- Chỉ có một bản chạy cùng lúc (mutex); bản thứ hai tự thoát.

## Xây dựng và kiểm tra

```powershell
cargo test                  # kiểm tra phần tính toán
scripts\release.ps1         # test + build + dist\MyTaskbar-Setup.exe (tắt thanh trước)
scripts\measure.ps1         # RAM / CPU của thanh đang chạy
scripts\test\build-dev.ps1  # bản thử target\dev, cần cho các script dưới
```

Script PowerShell có thể bị chặn; khi đó chạy bằng `powershell -NoProfile -ExecutionPolicy Bypass -File <tệp>`.

| `scripts\test\` | Kiểm tra gì |
|---|---|
| `cargo test pictures -- --ignored` | Vẽ trung tâm điều khiển, trang âm thanh, trang Wi-Fi (mạng giả) và icon loa ra `target\test\*.png` (nền phẳng, không có kính), không đụng màn hình: chạy được cả khi người dùng đang dùng máy |
| `cargo test picture_of_a_search -- --ignored` | Vẽ bảng Start đang tìm ra `target\test\search*.png`, không đụng màn hình |
| `cargo test moving_an_app -- --ignored` | Kéo icon, trả về bằng Esc, chấm đỏ: dựng thanh trong bộ nhớ, ảnh ở `target\test\bar-*.png`, không đụng màn hình và danh sách ghim |
| `cargo test picture_of_ -- --ignored` | Như trên, thêm bảng clipboard (mục giả) và emoji ra `target\test\clips*.png`, `emoji*.png` |
| `insert.ps1` | Win+. và Win+V mở bảng, thứ được chọn tới đúng cửa sổ thử, RAM. **Bấm phím thật** khoảng 20 giây; tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `look.ps1` | Chụp thanh, nhãn, dải lấp, lịch, trung tâm điều khiển, menu, bản PC không pin |
| `start.ps1` | Chụp bảng Start: ghim, cuộn, tìm, menu chuột phải, menu nguồn. Chỉ chạy khi máy rảnh: mất tiêu điểm là bảng đóng |
| `find.ps1` | Chụp bảng Start khi tìm tệp, thư mục, chương trình ngoài Start Menu, và RAM. `-Scale 1.5` như laptop, `-Exe` để so với bản khác. Tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `calendar.ps1` | Chụp lịch tháng này, bấm hai ngày (một ngày của tháng sau), tháng có Tết và tháng nhuận. Tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `tray.ps1` | Bảng icon ẩn: ảnh icon thật, rồi 9 icon thử: bấm trái, phải, đúp, phím, icon biến mất lúc bảng mở. Chỉ bấm icon thử. Tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `smooth.ps1` | Thời gian giữa các khung hình, số hình nền nhận được, RAM, CPU khi có sọc màu chạy sau kính. Tự chờ máy rảnh 45 giây. `start False`: ứng dụng ở trước giữ tiêu điểm, chạy lại |
| `where.ps1` | RAM của thanh đang chạy nằm ở đâu: vùng nhớ, luồng, thư viện. Chỉ đọc |
| `hang.ps1` | Làm bản thử treo thật hai lần: taskbar Windows tự trở lại, có tệp ghi chỗ kẹt, mở lại được; trước đó một phút không báo nhầm. Tự chờ máy rảnh 45 giây |
| `winkey.ps1` | Phím Win mở / đóng bảng Start, Win+R vẫn nguyên. **Bấm phím thật** vài giây: chỉ chạy khi máy rảnh |
| `screenshot.ps1` | Thanh có trong ảnh Win+PrtSc và Win+Shift+S. **Bấm phím thật**: chỉ chạy khi máy rảnh; tự xóa ảnh nó tạo |
| `sizes.ps1` | Chụp thanh và các bảng ở 100, 125, 200, 300 % và màn hình thấp |
| `minimize.ps1` | Đường bay của cửa sổ khi thu nhỏ / mở lại. Mượn chuột 0,2 giây |
| `covered.ps1` | Cửa sổ bay dưới một ghi chú luôn nổi trên cùng, ghi chú vẫn nguyên. Che màn hình vài giây, không đụng chuột |
| `covered.ps1 -Keys` | Như trên, thêm Win+Down và Win+D hai lần. **Bấm phím thật**, thu nhỏ mọi cửa sổ trong chốc lát: chỉ chạy khi máy rảnh |
| `ontop.ps1` | Đẩy thanh xuống dưới mọi cửa sổ rồi xem nó có tự lên lại không. Khởi động lại thanh vài lần; `-Exe` chọn bản nào |
| `two.ps1` | Hai thanh, mỗi thanh nửa màn hình; RAM |
| `desktop.ps1` | Nút "Về màn hình chính". Thu nhỏ mọi cửa sổ trong chốc lát |
| `notify.ps1` | Thông báo Windows, thông báo app tự vẽ, trả lại bản gốc khi thanh bị giết |
| `drag.ps1` | Kéo thả thật. **Chiếm chuột** khoảng 15 giây: chỉ chạy khi người dùng không dùng máy (`idle.ps1` cho biết số ms từ lần chạm chuột / phím cuối) |
| `edge.ps1` | Thanh hiện ở mép dưới trên một cửa sổ giả video, 17 mục ok / FAIL. **Chiếm chuột, che màn hình** khoảng 20 giây; tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `give.ps1` | Kéo ảnh từ bảng Start vào một cửa sổ thử, thẳng và qua icon. **Chiếm chuột** khoảng 10 giây; tự chờ máy rảnh 45 giây, tự bật lại thanh đang chạy |
| `memory.ps1` | RAM khi mở / đóng bảng 60 lần, rồi bảng Start 20 lần (thanh phải đang chạy) |
| `lifecycle.ps1` | Cài, từ chối bản cập nhật bị sửa, cập nhật, đo, gỡ, trả lại khóa Run. Cần `build-dev.ps1 -Ota`, `release.ps1`, Python và chạy trong Terminal thật |

Kết quả nằm ở `target\test\`. Ảnh chụp cả màn hình dính cửa sổ riêng của người dùng: chỉ chụp vùng của thanh, hoặc kiểm tra bằng API. Các script viết cho màn hình 2560x1600 ở 150 % và một icon khay hiện sẵn; vị trí bấm tính từ mép phải của thanh.
`drag.ps1 -Slot n` chọn icon của ứng dụng thử nếu ảnh `drag.png` cho thấy nó ngắm lệch.
Chúng tắt thanh đang chạy: nhớ bật lại.

Số đo gần nhất (22/12/2026, Intel UHD, 165 Hz): RAM riêng 54–84 MB (bảng Start mở: 88 MB, đo 23/12/2026), tính cả DLL dùng chung tới khoảng 124 MB; CPU 0,2–1,2 % một nhân khi nền đứng yên, tới khoảng 15 % khi có
nội dung chuyển động ngay sau thanh (kính phải vẽ lại);
chuyển tháng khoảng 165 khung/giây.
Trên PC (RTX 3060, 59 Hz, 24/12/2026, sau `settle`): đứng yên hay cuộn trang đều dưới 1 % một nhân, RAM riêng 66–67 MB, bảng Start hiện sau 30–80 ms.
Tìm với bảng hai cột (`find.ps1`, PC, 30/12/2026, gồm mọi tiến trình): 94 MB sau 4 lần tìm, 86 MB khi đã đóng.
Trung tâm điều khiển mở (PC, 30/12/2026): 78 MB, trang âm thanh cũng vậy; lúc nghỉ 65 MB, đều gồm cả tiến trình canh giữ.
Sau khi người dùng thử hai bảng clipboard và emoji (PC, 31/12/2026, gồm tiến trình canh giữ): lúc nghỉ 72 MB, cao nhất từ lúc chạy 93 MB (không rõ lúc đó đang mở bảng nào).
Vừa khởi động, chưa mở gì (PC, 31/12/2026, chưa kể canh giữ): 62,5 MB trước hai bảng này, 63,0 MB ở 1.6.0. Mở các bảng rồi đóng thì còn giữ thêm khoảng 7 MB; so RAM giữa hai bản phải so cùng lúc vừa khởi động.
Hai thanh thử trên một màn hình (`two.ps1`, `--still`, 24/12/2026): 86 MB so với 79 MB của một thanh; mở Start 92 MB, sau vài menu 98 MB. Màn hình thứ hai thật còn thêm ảnh nền của nó: đo lại khi có.
Tìm tệp (`find.ps1`, PC, 28/12/2026, thanh / mở Start / sau 4 lần tìm, chưa kể 2 MB của tiến trình canh giữ): 74 / 80 / 87 MB, bản 1.3.11 là 81 / 88 / 91 MB. Giả lập 150 % trên PC: 83 / 95 / 103 MB, bản 1.3.11
là 133 / 141 / 145 MB. Laptop thật (Intel, 150 %) chưa đo. Riêng phần tìm tệp giữ chưa tới 8 MB; phần còn lại chủ yếu là đồ họa.
Với hình thu nhỏ (1.4.1, PC, 100 %): sau 4 lần tìm 92 MB, cộng 5 MB của tiến trình đọc (nghỉ sau 2 giây) và 2 MB canh giữ. Trên máy này driver NVIDIA và thiết bị vẽ chiếm khoảng 37 MB, thiết bị chụp nền 13 MB (`where.ps1`). Gộp icon vào một ảnh lớn chỉ lợi nhiều nhất 5 MB: chưa làm.
Khi đo: màn hình bật, con trỏ không nằm trên thanh (nhãn hiện ra thì kính phải vẽ theo nền), không ai chạm máy.
