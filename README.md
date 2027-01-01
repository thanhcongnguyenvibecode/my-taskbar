# My Taskbar

Taskbar liquid glass cho Windows 10 (2004+) / 11: một file exe Rust khoảng 630 KB, không WebView, không runtime.

## Cài đặt

Chạy `MyTaskbar-Setup.exe` (không cần quyền quản trị, cài cho người dùng hiện tại). Gỡ trong Settings > Apps > Installed apps.
File chưa có chữ ký số nên Windows SmartScreen có thể cảnh báo ở lần chạy đầu.

## Sử dụng

- **Thoát, trả lại taskbar Windows:** `Ctrl+Alt+Shift+R`, hoặc chuột phải vào chỗ trống trên thanh > Thoát.
- **Nút Start** hoặc phím Win mở bảng Start bằng kính: ghim, gần đây, ứng dụng theo nhóm, nguồn. Gõ để tìm ứng dụng, tệp, thư mục và cả chương trình chỉ giải nén, không cài đặt (không cần dấu, các từ theo thứ tự nào cũng được; ứng dụng tìm được bằng chữ cái đầu, như `vsc` ra Visual Studio Code, và thứ bạn hay mở với cùng chữ gõ sẽ lên đầu; tệp chỉ có ở những nơi Windows lập chỉ mục; ảnh, video, PDF, PSD, AI hiện bằng hình thu nhỏ; `Ctrl+A` chọn hết chữ đã gõ), mũi tên và Enter để chọn, chuột phải vào ứng dụng: các lệnh như trong Start của Windows (tệp gần đây, quyền quản trị, vị trí tệp, ghim, gỡ cài đặt). Chuột phải vào nút: menu Win+X. Phím Win cũng mở bảng này; `Ctrl+Esc` mở Start của Windows.
  Khi tìm, bảng chia hai cột: kết quả bên trái, bên phải là mục đang chọn với các việc làm được với nó. Bấm vào kết quả để mở luôn; mũi tên lên / xuống hoặc nút `›` ở cuối dòng để chọn, mũi tên phải để sang cột bên phải.
  Kéo ảnh, video, tệp hoặc thư mục từ bảng thả thẳng vào ứng dụng khác; ứng dụng đang bị che thì dừng nửa giây trên icon của nó để cửa sổ nổi lên. Tệp gốc không bị di chuyển.
- **Rê chuột vào icon** của ứng dụng đang mở để xem trước các cửa sổ của nó, hình sống. Bấm vào hình để mở cửa sổ đó, bấm dấu X để đóng. Ứng dụng có nhiều cửa sổ thì bấm vào icon là hiện ngay, không phải chờ.
- **Icon ứng dụng:** chuột trái mở / chuyển / thu nhỏ, chuột giữa mở cửa sổ mới, chuột phải: tệp gần đây, ghim, đóng, chọn cửa sổ.
- **Xếp lại icon:** giữ và kéo sang chỗ khác, `Esc` để trả về chỗ cũ. Thứ tự các ứng dụng đã ghim được lưu.
- **Win+1 đến Win+9:** mở ứng dụng theo thứ tự trên thanh, hoặc chuyển tới cửa sổ của nó (nhiều cửa sổ thì lần lượt từng cái). Thêm `Shift` để mở cửa sổ mới.
- **Chấm đỏ** trên icon: ứng dụng có thông báo bạn chưa xem. Mất khi mở ứng dụng, hoặc bấm vào thông báo (kể cả dấu X).
- **Nhiều màn hình:** mỗi màn hình có taskbar Windows thì có một thanh với Start, ứng dụng và đồng hồ. Bật / tắt trong Cài đặt Windows > Cá nhân hóa > Thanh tác vụ > Hiện thanh tác vụ trên mọi màn hình.
- **Kéo tệp vào icon:** thả ngay để mở bằng ứng dụng đó, hoặc dừng nửa giây để cửa sổ của nó nổi lên rồi thả vào trong.
- **Thông báo** của Windows và của Zalo hiện theo kiểu kính; bấm vào vẫn mở đúng nội dung như thông báo gốc. App tự vẽ thông báo khác: thêm vào `SELF_DRAWN` trong `src/system/toasts.rs`.
- **Đồng hồ** mở lịch có ngày âm dưới mỗi ngày; mùng 1 và rằm tô cam, `N` là tháng nhuận (cuộn để đổi tháng, có nút mở Thông báo của Windows).
  Bấm một ngày để xem còn bao lâu và can chi của ngày, tháng, năm; nút bên cạnh mở ngày đó trên xemlicham.com.
- **Loa** (laptop: loa và pin) bấm để mở trung tâm điều khiển; giữ và kéo ngang hoặc lăn chuột để chỉnh âm lượng, bấm chuột giữa để tắt / bật tiếng.
  Trong trung tâm điều khiển, bật / tắt ngay tại chỗ: Wi-Fi, Bluetooth, máy bay, phát Wi-Fi, ánh sáng ban đêm, âm lượng, thiết bị phát và âm lượng từng ứng dụng (nút ở cuối thanh âm thanh), độ sáng của từng màn hình đang sáng (màn hình rời phải hỗ trợ DDC/CI), chiếu ra màn hình thứ hai, chế độ nguồn (nút Tiết kiệm). Mũi tên cạnh Wi-Fi mở danh sách mạng: bấm để kết nối, nhập mật khẩu ngay trong bảng, bấm mạng đang dùng để ngắt (Windows 11 có thể đòi bật quyền Vị trí). Mở bảng hoặc trang của Windows: tiết kiệm pin, VPN, truyền, chia sẻ, phụ đề, trợ năng.
- **Win+V** mở lịch sử clipboard: bấm một mục để dán vào ứng dụng đang dùng, gõ để tìm, thùng rác để xóa. Cần bật lịch sử clipboard của Windows.
- **Win+.** mở emoji, ký hiệu và mặt chữ: tìm bằng tiếng Việt (không cần dấu) hoặc tiếng Anh, giữ Shift để chọn nhiều. Cả hai bảng hiện cạnh chỗ bạn đang gõ và có nút mở bảng gốc của Windows.
- **Đang xem toàn màn hình** (YouTube, phim): giữ con trỏ ở sát mép dưới, khoảng giữa màn hình, thì thanh trượt lên; rời ra thì ẩn. Không hiện khi chơi game.
- **Dưới cửa sổ lớn**, dải trống ở đáy màn hình mang màu nền của cửa sổ ở mép dưới (một màu phẳng, không phản chiếu), không lộ hình nền.
- **Chuột phải vào chỗ trống:** về màn hình chính (chọn lần nữa để các cửa sổ trở lại), Cài đặt Windows, Task Manager, ẩn / hiện taskbar Windows, tự chạy cùng Windows, cập nhật.
- **Chụp màn hình:** thanh có trong ảnh khi dùng PrtSc, Win+PrtSc, Win+Shift+S hoặc Snipping Tool. Quay và chia sẻ màn hình thì không thấy thanh.
- **Khay hệ thống** nằm ngay trên thanh, thu gọn còn đúng một icon: bộ gõ tiếng Việt (UniKey, EVKey, OpenKey, GoTiengViet), nếu không có thì icon đầu tiên trong các icon bật ở Settings > Personalization > Taskbar > Other system tray icons. Nút `^` mở bảng kính có các icon còn lại; bấm trái, phải, bấm đúp đều tới thẳng ứng dụng.
- Danh sách ghim lấy từ taskbar Windows; khi bạn ghim / bỏ ghim, nó được lưu ở `%APPDATA%\my-taskbar\pins.txt`.

| Tham số | Tác dụng |
|---|---|
| `--still` | Nền kính tĩnh, chụp một lần (chỉ dải đáy vẫn theo màu cửa sổ): nhẹ nhất, và thanh hiện trong ảnh chụp màn hình |
| `--keep-taskbar` | Không ẩn taskbar Windows, thanh nằm phía trên nó |
| `--install`, `--uninstall [--quiet]` | Cài / gỡ không qua hộp thoại |

## Phát hành bản cập nhật (OTA)

Thanh hỏi GitHub Releases của `repository` trong `Cargo.toml` mỗi ngày một lần; có bản mới thì đồng hồ hiện chấm xanh, và chỉ cài khi người dùng bấm.

1. Tăng `version` trong `Cargo.toml`.
2. Chạy `scripts\release.ps1` (test, build, tạo `dist\MyTaskbar-Setup.exe`).
3. Tạo release công khai với tag `v<version>`, đính kèm đúng file đó. GitHub tự tính SHA-256; thanh từ chối file không khớp.

SHA-256 chống tải hỏng, không chống việc tài khoản GitHub bị chiếm: hãy bật xác thực hai lớp.

## Mã nguồn

| Nơi | Việc |
|---|---|
| `src/main.rs`, `window.rs` | Khởi động, vòng lặp chính, hàng đợi sự kiện |
| `src/bar/` | Thanh: trạng thái (`mod`), kích thước và phóng to (`layout`), vẽ (`paint`), dải dưới cửa sổ lớn (`strip`), các hành động (`action`) |
| `src/panel/` | Bảng kính: cửa sổ chung (`mod`), `calendar`, `control`, `menu`, `toasts`, `tray` (icon ẩn). Bảng mới = thêm một `View` |
| `src/render/` | Direct3D (`gpu`), chụp nền (`capture`), chữ và nút (`ui`), kính (`glass.hlsl`) |
| `src/system/` | Windows, không vẽ gì: ứng dụng, khay, âm lượng / sóng (`controls`), công tắc nhanh (`switches`), kéo thả (`drop`), thông báo (`toasts`), ẩn taskbar, tự khởi động |
| `src/setup.rs`, `update.rs` | Cài đặt, cập nhật |

Thiết kế, bẫy đã gặp và cách kiểm tra: xem [CLAUDE.md](CLAUDE.md). `cargo test` chạy các kiểm tra; `scripts\measure.ps1` đo RAM và CPU của thanh đang chạy, báo lỗi nếu RAM riêng vượt 100 MB.

Ý tưởng khúc xạ kính, tiến trình canh giữ taskbar và cách nhận icon khay lấy từ [Lucent](https://github.com/Ayoub-Yone/Lucent) (MIT); mã được viết lại từ đầu.
