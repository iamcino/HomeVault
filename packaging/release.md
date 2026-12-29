**Bản dùng thử.** Chưa có ai ngoài dự án kiểm tra bảo mật, nên hãy thử với tài khoản không quan trọng trước.
**A preview.** Nobody outside the project has checked its security, so try it with accounts that do not matter first.

### Có gì mới

- Classic: giao diện gọn, mục xếp theo nhóm, có cả trong app, extension và trang web. Chọn trong nút giao diện.
- Có bản mới thì bấm một nút là app tự tải và cài.
- Extension điền được thẻ ngân hàng, và điền nhanh bằng Ctrl+Shift+L.
- Tạo được mật khẩu dễ đọc, dễ gõ.
- Sửa nút bấm đôi khi không ăn và chữ chồng nhau trong extension.

### What is new

- Classic: a plain look with your items in groups, in the app, the extension and the web pages. Choose it behind the button for the look.
- When a new version is out, one press downloads and installs it.
- The extension fills in bank cards, and fills in at once with Ctrl+Shift+L.
- Passwords that are easy to read and type.
- Fixed presses that were sometimes lost and words that overlapped in the extension.

### Tải về / Download

| | |
| --- | --- |
| Windows 10, 11 | `HomeVault-Setup-VERSION-x64.exe` |
| Linux, app + `hv` | `home-vault-VERSION-linux-x64.tar.gz`, `…-linux-arm64.tar.gz` |
| Chrome, Edge, Brave | `home-vault-extension-VERSION-chromium.zip` |
| Firefox | `home-vault-extension-VERSION-firefox.zip` |
| Máy chủ / Server | `ghcr.io/iamcino/home-vault-server:VERSION`, `home-vault-server-VERSION-…` |

Bộ cài chưa có chữ ký số, nên Windows SmartScreen có thể cảnh báo. Để chắc tệp là của dự án, chạy:
The installer is not signed yet, so Windows SmartScreen may warn. To see that a file comes from this project, run:

```sh
gh attestation verify HomeVault-Setup-VERSION-x64.exe --repo iamcino/HomeVault
```

Hướng dẫn / Guides: [Tiếng Việt](https://github.com/iamcino/HomeVault/blob/vVERSION/docs/owner.vi.md) · [English](https://github.com/iamcino/HomeVault/blob/vVERSION/docs/owner.md)
