# Đưa FingerPlay lên GitHub và lấy bản build Windows

Tài liệu này dành cho chủ dự án khi đăng mã nguồn lần đầu. Tệp ZIP phát hành không chứa thư mục `.git` cũ để tránh mang theo lịch sử và cấu hình Git cá nhân.

## 1. Tạo repository công khai

1. Đăng nhập GitHub bằng tài khoản của bạn.
2. Chọn **New repository**.
3. Đặt tên, ví dụ `FingerPlay`.
4. Chọn **Public**.
5. Không chọn tạo README, `.gitignore` hoặc License mới vì dự án đã có các tệp này.
6. Tạo repository.

## 2. Đẩy mã nguồn lên repository

Giải nén `FingerPlay-source.zip`. Mở PowerShell hoặc Terminal trong thư mục `fingerplay` vừa giải nén. Cài Git for Windows nếu máy chưa có Git, sau đó chạy lần lượt:

```powershell
git init -b main
git add .
git commit -m "Initial public release: FingerPlay"
git remote add origin https://github.com/YOUR-USERNAME/FingerPlay.git
git push -u origin main
```

Thay `YOUR-USERNAME` bằng tên tài khoản GitHub của bạn. Khi Git yêu cầu xác thực, hoàn tất đăng nhập qua cơ chế xác thực của Git; không dán token hoặc mật khẩu vào tệp dự án hay Issue công khai.

## 3. Chờ Windows build và tải artifact

Workflow `.github/workflows/windows.yml` sẽ tự chạy khi có push lên `main` hoặc khi chạy thủ công.

1. Mở tab **Actions** trong repository.
2. Chọn workflow **windows-build** và mở lần chạy mới nhất.
3. Chỉ tải file trong **Artifacts** khi trạng thái của toàn bộ job là **Success**.
4. Tải artifact `fingerplay-windows`, giải nén, rồi chép `fingerplay.exe` và các tệp `chay-*.bat` vào thư mục có `adb.exe`.

Workflow chạy `cargo test --release` trước `cargo build --release`. Nếu test hoặc build thất bại, job sẽ dừng và không có artifact hợp lệ để tải.

## 4. Tạo GitHub Release sau khi đã kiểm thử

Không nên gắn nhãn bản phát hành ổn định chỉ vì CI build thành công. Trước tiên hãy kiểm tra chương trình trên điện thoại Android thật và thử các chức năng chính.

Khi đã sẵn sàng, từ thư mục repository chạy:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

Workflow sẽ build lại Windows và tạo GitHub Release cho tag `v0.1.0`, đính kèm `fingerplay-windows.zip`. Hãy tăng số phiên bản cho các lần phát hành tiếp theo.

## 5. Trước khi chia sẻ link

- Kiểm tra repository đang ở chế độ **Public**.
- Kiểm tra tab Actions có run thành công; không nói rằng Windows build đã thành công nếu job chưa xanh.
- Không đưa `keymap*.toml` cá nhân, mật khẩu, token, log chứa dữ liệu riêng tư hoặc tệp cấu hình cá nhân lên repository.
- Giữ lại `LICENSE`, `NOTICE` và `assets/LICENSE-scrcpy` để giữ thông tin giấy phép và ghi công.
