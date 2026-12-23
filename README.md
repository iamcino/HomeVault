# Home Vault

Trình quản lý mật khẩu tự host, viết bằng Rust. Máy chủ chỉ giữ dữ liệu đã mã hóa.

Đang ở giai đoạn đầu: mới có phần lõi và máy chủ, chưa có app. **Chưa dùng để lưu mật khẩu thật.**

| Thư mục | Nội dung |
| --- | --- |
| `crates/core` | Khóa, mã hóa và chia sẻ từng mục, tạo mật khẩu, mã 2FA |
| `crates/server` | Máy chủ: tài khoản, đồng bộ, chia sẻ, gửi mail |
| `crates/api` | Những gì app và máy chủ trao đổi |
| `assets/logo` | Logo cho nền tối và nền sáng |

```sh
cargo test
```

## Chạy máy chủ

```sh
cargo run --release -p vault-server
```

Lần đầu chạy, máy chủ in ra mã mời để tạo tài khoản đầu tiên. Dữ liệu nằm trong thư mục `data`. `vault-server help` liệt kê các lệnh và cài đặt, gồm cả gửi mail qua SMTP.

Máy chủ chỉ nhận kết nối từ chính máy đó. Để dùng từ máy khác, đặt một reverse proxy có HTTPS phía trước, ví dụ Caddy:

```
vault.example.com {
    reverse_proxy 127.0.0.1:8770
}
```

rồi chạy máy chủ với `HOME_VAULT_BEHIND_PROXY=1`. Khi đó đừng mở cổng 8770 ra ngoài, vì máy chủ tin địa chỉ mà proxy báo.

## Giấy phép

[PolyForm Noncommercial 1.0.0](LICENSE): miễn phí cho mục đích phi thương mại.
