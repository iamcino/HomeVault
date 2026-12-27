**Bản dùng thử.** Chưa có ai ngoài dự án kiểm tra bảo mật, nên hãy thử với tài khoản không quan trọng trước.
**A preview.** Nobody outside the project has checked its security, so try it with accounts that do not matter first.

### Có gì mới

- Máy chủ không trả lời thì app vẫn mở được kho để xem, sao chép và điền.
- Hai thiết bị cùng sửa một mục thì cả hai thay đổi đều được giữ.
- Khóa kho cùng lúc với Windows, tùy chọn trong phần Bảo mật.
- Extension có nút "Đừng hỏi ở đây", và tạo mật khẩu theo độ dài, loại ký tự bạn đã chọn.
- Giao diện gọn và rõ hơn: màn hình trong nhà, trang Agent, Cài đặt, khu phố ở cửa sổ hẹp.

### What is new

- The app opens your vault when the server does not answer, to look, copy and fill in.
- When two devices change the same item, both changes stay.
- The vault can lock together with Windows, an option under Security.
- The extension has "Never here", and makes passwords with the length and characters you chose.
- Clearer screens: inside a house, agents, settings, and the town in a narrow window.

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
