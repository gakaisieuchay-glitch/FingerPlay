# FingerPlay

**Điều khiển điện thoại Android bằng bàn phím và chuột trên Windows** — chơi game, xem YouTube, nhắn tin và dùng ứng dụng Android ngay trên máy tính.

> **Dự án của gakai, được phát triển với sự hỗ trợ của AI (Claude).** FingerPlay là mã nguồn mở theo giấy phép Apache-2.0. Dự án đang ở giai đoạn thử nghiệm; vui lòng đọc mục [Tình trạng kiểm thử](#tình-trạng-kiểm-thử) trước khi sử dụng.

![FingerPlay ở chế độ GAME với lớp phủ phím điều khiển](docs/images/moba-game.png)

*Ảnh chụp từ bản thử nghiệm chạy với điện thoại giả lập: nền xanh và ô vuông trắng là màn hình mô phỏng. Lớp phủ phím, vòng tròn chạm và cần analog là giao diện thật của FingerPlay; đây không phải ảnh gameplay trên điện thoại thật.*

## FingerPlay có gì?

- **Chế độ CẢM ỨNG:** dùng chuột như ngón tay trên điện thoại. Phù hợp với YouTube, trình duyệt, ứng dụng chat và các ứng dụng thông thường.
- **Chế độ GAME:** ánh xạ bàn phím và chuột thành thao tác chạm. Hỗ trợ tối đa 10 điểm chạm đồng thời, cần analog WASD, xoay camera và ngắm kỹ năng.
- **Chỉnh HUD trực tiếp:** nhấn `F3` để kéo thả, thêm, đổi phím, xóa và thay đổi kích thước nút ngay trên màn hình.
- **Chế độ CHAT:** nhập nội dung trong game bằng bàn phím máy tính.
- **Độ trễ điều khiển:** gộp các lệnh di chuyển liên tiếp của cùng một ngón và ưu tiên khung hình mới nhất thay vì xếp hàng dài.
- **Âm thanh:** chuyển âm thanh điện thoại sang máy tính trên Android 11 trở lên.

FingerPlay sử dụng **scrcpy server 3.3.4** được nhúng trong chương trình; client máy tính được viết mới bằng Rust. Vì giao thức phụ thuộc phiên bản, không thay server đi kèm bằng server scrcpy phiên bản khác.

## Tải và cài đặt

### Cách 1 — tải bản Windows có sẵn (dành cho người dùng)

Bạn **không cần tải mã nguồn, cài Rust hay tự build**. Chỉ cần tải gói ZIP đã được GitHub build sẵn.

1. Đăng nhập tài khoản GitHub. Vì GitHub yêu cầu người dùng đã đăng nhập và có quyền đọc repository mới tải được Actions artifact.
2. Mở [danh sách Windows Build của FingerPlay](https://github.com/gakaisieuchay-glitch/FingerPlay/actions/workflows/windows.yml).
3. Chọn lần chạy mới nhất có dấu kiểm xanh **Success** và tên workflow **windows-build**. Bạn cũng có thể mở [lần build thành công đầu tiên](https://github.com/gakaisieuchay-glitch/FingerPlay/actions/runs/51990951353).
4. Trong trang kết quả, kéo xuống phần **Artifacts**.
5. Nhấn **fingerplay-windows** để tải file ZIP về máy tính.
6. Nhấp chuột phải vào ZIP → **Extract All… / Giải nén tất cả**.
7. Mở thư mục vừa giải nén. Kiểm tra có `fingerplay.exe` và các tệp `chay-*.bat`.
8. Chép **toàn bộ nội dung đã giải nén** vào thư mục đang có `adb.exe` (ví dụ thư mục scrcpy). Không chỉ chép riêng `fingerplay.exe`, vì các file chạy nhanh và giấy phép cũng nằm trong gói.

**Chọn đúng bản:** chỉ tải artifact của lần chạy có dấu kiểm xanh **Success**. Không tải bản của lần chạy **Failed** hoặc **Cancelled**. Nếu không thấy mục Artifacts, hãy kiểm tra lần chạy đó đã hoàn tất và thành công chưa.

> **Lưu ý về thời hạn:** file trong mục Actions là *artifact tạm thời*, không phải bản phát hành vĩnh viễn. GitHub tự xóa artifact khi hết thời hạn lưu trữ (mặc định 90 ngày). Khi có bản phát hành ổn định, hãy kiểm tra mục [Releases](https://github.com/gakaisieuchay-glitch/FingerPlay/releases) để tải bản được đóng gói lâu dài. Xem [tài liệu GitHub về tải workflow artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts).

### Cách 2 — tự build trên Windows

1. Cài Rust bằng [rustup.rs](https://rustup.rs). Nếu được yêu cầu, cài **Visual Studio Build Tools** với workload **Desktop development with C++**.
2. Giải nén mã nguồn và mở thư mục `fingerplay`.
3. Bấm đúp `build-windows.bat` hoặc mở Terminal tại thư mục đó và chạy:

   ```bat
   build-windows.bat
   ```

4. Sau khi build thành công, thư mục `dist` sẽ có `fingerplay.exe`, các tệp `chay-*.bat`, `LICENSE` và `NOTICE`.
5. Chép toàn bộ nội dung trong `dist` vào thư mục có `adb.exe`.

Build lần đầu có thể cần tải các crate Rust nên cần kết nối Internet.

## Chuẩn bị điện thoại

1. Trên Android, mở **Cài đặt → Giới thiệu điện thoại** và chạm nhiều lần vào **Số bản dựng** để bật **Tùy chọn nhà phát triển** (tên mục có thể khác tùy hãng).
2. Mở **Tùy chọn nhà phát triển** và bật **Gỡ lỗi USB**.
3. Kết nối điện thoại với máy tính bằng cáp USB.
4. Mở khóa điện thoại và chấp nhận hộp thoại **Cho phép gỡ lỗi USB**. Chỉ cho phép máy tính mà bạn tin cậy.
5. Với một số máy Xiaomi/Redmi/POCO, tính năng điều khiển chạm có thể yêu cầu bật thêm **Gỡ lỗi USB (Cài đặt bảo mật)**.

FingerPlay cần `adb.exe`. Chương trình tự tìm ADB theo thứ tự: tham số `--adb`, biến môi trường `FINGERPLAY_ADB`, cùng thư mục với `fingerplay.exe`, thư mục hiện tại, `PATH`, rồi Android SDK (`ANDROID_HOME` / `ANDROID_SDK_ROOT`). Cách đơn giản nhất là đặt FingerPlay cùng thư mục với `adb.exe`.

## Khởi chạy

Mở một trong các tệp sau:

| Tệp | Chế độ / mục đích |
|---|---|
| `chay-youtube.bat` | CẢM ỨNG — YouTube, trình duyệt, ứng dụng chat và ứng dụng thường |
| `chay-lien-quan.bat` | GAME — Liên Quân / Mobile Legends (MOBA) |
| `chay-minecraft.bat` | GAME — Minecraft Bedrock trên Android |
| `chay-ban-sung.bat` | GAME — Free Fire / PUBG Mobile / Call of Duty Mobile |

Hoặc mở Terminal trong thư mục chứa `fingerplay.exe` và chạy:

```bat
fingerplay.exe --preset moba
```

Một số lệnh hữu ích:

```bat
fingerplay.exe --help
fingerplay.exe --devices
fingerplay.exe --list-presets
fingerplay.exe --list-keys
fingerplay.exe --init moba
```

Kết nối qua ADB Wi-Fi (điện thoại đã bật Wireless debugging và bạn đã có địa chỉ IP:cổng):

```bat
fingerplay.exe --connect 192.168.1.20:5555 --preset moba
```

## Phím tắt trong cửa sổ

| Phím | Tác dụng |
|---|---|
| `F1` | Chuyển giữa GAME và CẢM ỨNG |
| `F2` | Vào chế độ CHAT |
| `F3` | Bật / tắt chỉnh vị trí và kích thước nút |
| `F4` | Hiện / ẩn vòng tròn đánh dấu nút |
| `F5` | Nạp lại tệp keymap |
| `F6` / `F7` / `F8` | Back / Home / Ứng dụng gần đây |
| `F9` | Kéo thanh thông báo Android |
| `F10` / `F11` | Giảm / tăng âm lượng điện thoại |
| `F12` | Tắt / bật màn hình điện thoại |
| `Esc` | Back; trong chế độ chỉnh nút cũng dùng để lưu và thoát |
| `Alt` + `Enter` | Bật / tắt toàn màn hình |

Nút `X` đóng cửa sổ. Có thể đổi hotkey trong tệp keymap, bao gồm phím `quit` nếu muốn gán phím thoát.

## Dùng FingerPlay để xem YouTube và ứng dụng thường

![Chế độ CẢM ỨNG](docs/images/touch-mode.png)

1. Chạy `chay-youtube.bat`.
2. Di chuyển chuột vào cửa sổ điện thoại và click như đang chạm trên điện thoại.
3. Kéo thanh tua video bằng cách giữ chuột trái và rê.
4. Bấm đúp gần mép trái hoặc mép phải video để tua lùi / tiến 10 giây (tùy ứng dụng).
5. Dùng con lăn để cuộn danh sách. Nếu ứng dụng không phản hồi với wheel, chỉnh `wheel = "swipe"` trong phần `[touch]` của keymap.

Âm thanh điện thoại có thể phát ra loa máy tính trên **Android 11 trở lên**. Dùng `--no-audio` để tắt truyền âm thanh. Video DRM (ví dụ một số dịch vụ xem phim) hoặc ứng dụng bảo mật/ngân hàng có thể hiển thị màn hình đen do Android chặn quay/chia sẻ màn hình; đây không nhất thiết là lỗi FingerPlay.

## Chat bằng bàn phím máy tính

![Chế độ CHAT](docs/images/moba-chat.png)

- **Trong ứng dụng thông thường:** click vào ô nhập liệu rồi gõ. Chữ có dấu và emoji được chuyển qua clipboard; có thể dùng Unikey/EVKey như bình thường. `Ctrl+V` dán nội dung từ máy tính vào điện thoại; `Ctrl+C` / `Ctrl+X` hỗ trợ sao chép / cắt theo khả năng của ứng dụng Android.
- **Trong game:** nhấn `Enter` (hoặc `T` trong preset Minecraft) để chạm nút chat và vào chế độ CHAT. Nhấn `Enter` để gửi và quay lại chơi; nhấn `Esc` để hủy. Khi đang nhập, WASD không bị xử lý như phím điều khiển game.

## Chỉnh vị trí nút cho game của bạn

![Màn hình chỉnh nút bằng F3](docs/images/moba-edit.png)

Vị trí nút trong các preset chỉ là **tọa độ khởi đầu ước lượng**. HUD của mỗi người có thể khác nhau, vì vậy nên căn chỉnh trước khi chơi:

1. Mở game và chạy preset tương ứng, ví dụ `chay-lien-quan.bat`.
2. Nhấn `F3` để vào chế độ chỉnh nút.
3. Kéo vòng tròn đến đúng vị trí nút trên màn hình điện thoại.
4. Cuộn chuột trên nút để tăng / giảm kích thước vùng nút.
5. Rê chuột lên nút rồi nhấn phím mới để đổi phím. Rê vào vùng trống rồi nhấn phím để thêm nút.
6. Rê chuột lên nút và nhấn `Delete` để xóa nút.
7. Nhấn `F3` hoặc `Esc` để lưu và thoát.

Keymap sau khi chỉnh sẽ được lưu cạnh `fingerplay.exe`, ví dụ `keymap-moba.toml`. Muốn trở lại tọa độ preset mặc định, đóng chương trình và xóa tệp keymap tương ứng. Lưu ý: trình chỉnh sửa có thể loại bỏ comment trong tệp TOML khi lưu. Để tạo tệp mẫu có chú thích, chạy `fingerplay.exe --init moba` rồi chỉnh bằng Notepad trước khi khởi chạy.

### Các loại binding trong keymap

| `type` | Chức năng |
|---|---|
| `button` | Phím / nút chuột chạm vào một điểm; có các tùy chọn giữ, bật/tắt và nhấn lặp |
| `joystick` | Kết hợp bốn phím thành cần analog (thường là WASD) |
| `look` | Dùng chuyển động chuột để xoay camera; có thể giữ ngón khi click |
| `aim` | Giữ phím để ngắm kỹ năng, chuột xác định hướng và nhả phím để tung |
| `swipe` | Một phím kích hoạt thao tác vuốt từ điểm đầu đến điểm cuối |
| `chat` | Chạm nút chat rồi chuyển sang chế độ nhập văn bản |
| `android_key` | Gửi phím hệ thống Android như BACK, HOME hoặc VOLUME_UP |

Tọa độ được lưu theo tỷ lệ màn hình; `[0.5, 0.5]` là chính giữa, nên keymap không phụ thuộc một độ phân giải cụ thể.

## Dùng với game khác

Chạy `fingerplay.exe --init fps` hoặc `fingerplay.exe --init moba` để tạo keymap mẫu, sau đó đổi tên / tọa độ cho game và HUD của bạn. Nhấn `F3` để điều chỉnh trực tiếp. Với game cần khóa chuột để xoay camera, tùy chỉnh `[game] capture_mouse = true`; với game cần con trỏ tự do (ví dụ MOBA/RPG), dùng `capture_mouse = false`.

![Preset Minecraft](docs/images/minecraft-game.png)

![Preset game bắn súng](docs/images/fps-game.png)

## Khắc phục sự cố

| Hiện tượng | Cách kiểm tra |
|---|---|
| Báo không tìm thấy ADB | Đặt `adb.exe` cạnh `fingerplay.exe`, thêm Android `platform-tools` vào `PATH`, hoặc chạy với `--adb "C:\\duong-dan\\adb.exe"`. |
| Điện thoại hiện `unauthorized` | Mở khóa điện thoại, rút/cắm lại cáp và chấp nhận hộp thoại gỡ lỗi USB. |
| Không tìm thấy thiết bị | Kiểm tra cáp có hỗ trợ dữ liệu, bật USB debugging và thử `fingerplay.exe --devices`. |
| Nút bấm lệch vị trí | Nhấn `F3` và căn lại từng nút theo HUD hiện tại. |
| Không có âm thanh | Âm thanh cần Android 11 trở lên; kiểm tra âm lượng và thử bỏ tùy chọn `--no-audio`. |
| Màn hình đen ở ứng dụng nhất định | Ứng dụng có thể dùng DRM hoặc cơ chế bảo mật chặn capture. |
| Game không nhận điều khiển | Kiểm tra preset và keymap. Một số game có thể chặn môi trường USB debugging hoặc thiết bị giả lập. FingerPlay không cung cấp cách vượt qua chống gian lận. |

## Tình trạng kiểm thử

- Mã nguồn hiện có **58 test case Rust**. Tài liệu dự án ghi nhận các bài kiểm thử trước đó chạy trên Linux với điện thoại giả lập sử dụng giao thức scrcpy 3.3.4.
- **Đã xác nhận kiểm thử và build Windows thành công trên GitHub Actions.** Lần chạy [windows-build #1](https://github.com/gakaisieuchay-glitch/FingerPlay/actions/runs/51990951353) đã chạy test, biên dịch `fingerplay.exe`, đóng gói và tải artifact `fingerplay-windows` thành công.
- Việc build thành công không thay thế kiểm thử thiết bị: **chưa xác nhận hoạt động trên điện thoại Android thật và game thật**. Gõ tiếng Việt qua IME, tự xoay cửa sổ, toàn màn hình và âm thanh thực tế vẫn cần kiểm tra thêm.
- Một số trò chơi có thể phát hiện USB debugging / môi trường giả lập và từ chối chạy. Hãy tuân thủ điều khoản của trò chơi và tự cân nhắc trước khi sử dụng.

Đây là bản thử nghiệm, không cam kết tương thích với mọi điện thoại hoặc game. Vui lòng tạo Issue trên GitHub kèm log, phiên bản Android, model điện thoại và cách tái hiện lỗi; không đính kèm mật khẩu, token hoặc dữ liệu cá nhân.

## Đưa dự án lên GitHub

Xem hướng dẫn tạo repository công khai và kích hoạt build tại [`docs/PUBLISHING.md`](docs/PUBLISHING.md). Sau lần push đầu tiên lên nhánh `main`, workflow Windows sẽ tự chạy và đính kèm ZIP build vào phần Artifacts của lần chạy đó.

## Giấy phép và ghi công

- FingerPlay: Apache License 2.0 — xem [`LICENSE`](LICENSE).
- scrcpy server 3.3.4 đi kèm: giấy phép Apache-2.0 của scrcpy — xem [`assets/LICENSE-scrcpy`](assets/LICENSE-scrcpy).
- Thông tin ghi công các thành phần liên quan: xem [`NOTICE`](NOTICE).

FingerPlay là dự án độc lập và không phải sản phẩm chính thức của Genymobile / scrcpy.
