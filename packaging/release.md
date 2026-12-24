**Bản dùng thử.** Chưa có ai ngoài dự án kiểm tra bảo mật, nên hãy thử với tài khoản không quan trọng trước.
**A preview.** Nobody outside the project has checked its security, so try it with accounts that do not matter first.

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
