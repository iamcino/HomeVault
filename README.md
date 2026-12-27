# Home Vault

Trình quản lý mật khẩu tự host, viết bằng Rust. Máy chủ chỉ giữ dữ liệu đã mã hóa. Không có máy chủ thì kho nằm ngay trên máy bạn.

Đang ở giai đoạn đầu, chưa có ai ngoài dự án kiểm tra bảo mật. **Chưa dùng để lưu mật khẩu thật.**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/town-dark-vi.webp">
  <img alt="Khu phố của Home Vault: mỗi mật khẩu là một ngôi nhà, mỗi nhóm là một phố" src="docs/screenshots/town-light-vi.webp">
</picture>

**Hướng dẫn sử dụng**

| | Tiếng Việt | English |
| --- | --- | --- |
| Cho owner: giữ kho, chia sẻ và duyệt | [owner.vi.md](docs/owner.vi.md) | [owner.md](docs/owner.md) |
| Cho agent: tìm, dùng và xin duyệt | [agent.vi.md](docs/agent.vi.md) | [agent.md](docs/agent.md) |

| Thư mục | Nội dung |
| --- | --- |
| `crates/core` | Khóa, mã hóa và chia sẻ từng mục, tạo mật khẩu, mã 2FA |
| `crates/server` | Máy chủ: tài khoản, đồng bộ, chia sẻ, gửi mail |
| `crates/api` | Những gì app và máy chủ trao đổi |
| `crates/client` | Nối máy chủ và mở kho, dùng chung cho `hv` và các app |
| `crates/agents` | Phần `hv` và app dùng chung: agent trên máy, duyệt yêu cầu, cổng MCP |
| `crates/cli` | `hv`, dòng lệnh cho người và cho AI agent |
| `crates/app` | App `home-vault` cho Windows và Linux |
| `crates/setup` | Bộ cài cho Windows |
| `crates/logo` | Tìm logo của trang web, đổi thành PNG nhỏ |
| `crates/town` | Vẽ khu phố, nhà và logo theo từng chất liệu |
| `crates/web-town` | Vẽ khu phố cho extension, cũng là WebAssembly |
| `crates/web` | Kho chạy trong extension, biên dịch từ cùng mã sang WebAssembly |
| `extension` | Extension cho Chrome, Edge, Brave, Firefox và các trình duyệt cùng họ |
| `assets/logo` | Logo cho nền sáng và nền tối, vẽ bằng `cargo run -p vault-town --example icons` |

```sh
cargo test
```

## Tải về

Bản dùng thử nằm ở [Releases](https://github.com/iamcino/HomeVault/releases).

- **Windows 10, 11:** chạy `HomeVault-Setup`. Không cần quyền quản trị, và gỡ được trong Cài đặt của Windows. Gỡ app không xóa kho của bạn. Bộ cài chưa có chữ ký số nên SmartScreen có thể cảnh báo.
- **Linux:** giải nén `home-vault-…-linux`, trong đó có app `home-vault` và lệnh `hv`.
- **Máy chủ:** dùng Docker, hoặc tệp `home-vault-server`.
- **Trình duyệt:** giải nén tệp `home-vault-extension`, rồi làm như ở [phần extension](#dùng-extension).

Mỗi tệp có chứng thực cho biết nó được build từ commit nào: `gh attestation verify TỆP --repo iamcino/HomeVault`.

## Chạy máy chủ

Với Docker, lấy [compose.yaml](packaging/docker/compose.yaml) rồi chạy:

```sh
docker compose up -d
docker compose logs     # có mã mời cho tài khoản đầu tiên
docker compose exec home-vault vault-server help
```

Máy chủ chạy bằng user 65532, không dùng root. Nếu bạn mount một thư mục của máy vào `/data` thay cho volume có sẵn, hãy giao thư mục đó cho user này trước:

```sh
sudo chown -R 65532:65532 /srv/home-vault
```

Trên NAS, giữ nguyên chủ thư mục thì tiện hơn. Xem số bằng `stat -c %u:%g THƯ_MỤC`, rồi thêm vào compose, ví dụ `user: "1026:100"`.

Từ mã nguồn:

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

### Mở kho trên web

Mở địa chỉ máy chủ bằng trình duyệt, trên máy tính hay điện thoại, để tạo tài khoản, xem và sửa kho. Không cần cài gì. Việc tự điền vào trang web vẫn cần extension.

- Kho được giải mã ngay trong trình duyệt, máy chủ không nhận mật khẩu chính. Khóa chỉ nằm trong bộ nhớ của trang, nên tải lại hoặc đóng trang là kho khóa.
- Trang web do chính máy chủ gửi xuống. Ai chiếm được máy chủ có thể sửa trang để lấy mật khẩu chính khi bạn gõ vào. Extension và app không có rủi ro này.
- Muốn tắt, chạy máy chủ với `HOME_VAULT_WEB=0`.

Bản tự biên dịch chỉ có trang này khi được chỉ thư mục mà `extension/pack.py` tạo ra:

```sh
python3 extension/pack.py
HOME_VAULT_WEB_FILES=extension/dist/web cargo build --release -p vault-server
```

## Dùng app

```sh
cargo run --release -p vault-app
```

Trên Linux, cần cài `libfontconfig1-dev` trước khi biên dịch.

Lần đầu mở, app hỏi kho nằm ở đâu: trên máy này, hay trên máy chủ của bạn.

Trong app, bạn thêm và tìm mật khẩu, lấy mã 2FA, chọn agent nào được dùng mục nào, và trả lời yêu cầu của agent trên máy đó. Bí mật đã sao chép tự xóa khỏi clipboard sau 30 giây. App tự khóa sau 15 phút không dùng, đổi được trong Cài đặt.

Muốn cho phép một agent, bạn luôn phải nhập mật khẩu chính, kể cả khi kho đang mở, để phần mềm khác trên máy không bấm thay bạn được.

Quên mật khẩu chính của tài khoản trên máy chủ thì chọn "Quên mật khẩu" trong app, extension hoặc trên web. Cần hai mã: mã đặt lại gửi tới email của tài khoản, và mã khôi phục đã ghi lại khi tạo tài khoản. Nhập email trước trong Cài đặt của app, hoặc trong trang kho của extension. Máy chủ không gửi mail thì người giữ máy chủ tạo mã đặt lại bằng `vault-server reset TÊN`. Không có màn hình thì dùng `hv recover --server ĐỊA_CHỈ`.

### Đăng nhập bằng passkey

Trên web và trong extension, passkey mở được kho mà không cần tên tài khoản hay mật khẩu chính. Thêm ở trang Tài khoản, mục "Xác thực hai bước". Passkey tự hỏi mã PIN hoặc vân tay, nên không hỏi thêm bước thứ hai.

- Passkey phải hỗ trợ PRF, tức là tự tạo được một bí mật riêng để mở kho. Trang Tài khoản ghi rõ passkey nào mở được kho. Passkey không hỗ trợ, và passkey thêm từ app hoặc trước bản 0.2.0, chỉ dùng cho bước thứ hai.
- Máy chủ chỉ giữ khóa kho đã mã hóa bằng bí mật đó, nên không mở được kho.
- Đổi hay đặt lại mật khẩu chính không xóa passkey. Mất thiết bị giữ passkey thì xóa passkey đó ở trang Tài khoản.
- App và `hv` vẫn cần mật khẩu chính. Đừng quên nó, và giữ kỹ mã khôi phục.

### Xác thực hai bước

Với tài khoản trên máy chủ, thiết bị mới có thể phải qua thêm một bước sau mật khẩu chính. Mở khóa trên thiết bị đã đăng nhập vẫn như cũ. Bật trong Cài đặt của app, hoặc trang Tài khoản của extension, một hay nhiều cách:

- **App xác thực:** mã 6 số đổi mỗi 30 giây.
- **Passkey:** khóa bảo mật, điện thoại hoặc Windows Hello. Máy chủ cần có tên miền và HTTPS, địa chỉ IP không dùng được. Extension cần Chrome 122 hoặc Firefox 150 trở lên.
- **Mã qua email:** máy chủ cần gửi được mail và tài khoản đã có email. Tiện, nhưng yếu hơn hai cách trên.

Khi bật cách đầu tiên, bạn nhận 10 mã dự phòng, mỗi mã dùng một lần. Chúng thay cho bước thứ hai, không thay cho mật khẩu chính hay mã khôi phục. Mất hết thì người giữ máy chủ chạy `vault-server no-second-step TÊN`.

`hv login` hỏi mã của app xác thực, mã qua email hoặc mã dự phòng, và chưa dùng được passkey.

Bước thứ hai chặn người biết mật khẩu chính đăng nhập từ máy khác. Nó không mã hóa kho, và ai chiếm được máy chủ thì bỏ qua được nó, nên mật khẩu chính vẫn phải mạnh.

### Chuyển từ app khác sang

Cài đặt > "Nhập và xuất" > "Chọn tệp". Home Vault đọc được:

- **CSV** của Chrome, Edge, Brave, Firefox, Safari, 1Password, LastPass, KeePass, KeePassXC, Dashlane, Proton Pass và app khác có cột tên, địa chỉ, mật khẩu.
- **JSON** của Bitwarden, xuất ở dạng không mã hóa.

Mục đã có trong kho thì bỏ qua. Thư mục cũ thành phố. Cột lạ được giữ lại thành trường ẩn. Passkey chưa nhập được, hãy tạo lại ở trang web đó. Nhập xong, app hỏi có xóa tệp không, vì ai cũng đọc được tệp này.

"Xuất ra tệp" ghi cả kho ra JSON hoặc CSV để chuyển đi app khác, và hỏi lại mật khẩu chính trước. Trang kho trong extension và `hv import`, `hv export` cũng làm được như vậy.

### Dọn mục trùng

Khi có mục trùng, dòng "Mục trùng" hiện cạnh khu phố. Trùng là cùng trang web và cùng tên đăng nhập, cùng số thẻ, hoặc cùng ghi chú. App hiện từng nhóm và để bạn chọn:

- **Gộp:** bản bạn chọn là bản chính và nhận thêm mọi thứ của bản kia. Mật khẩu khác nhau thì cái cũ thành trường ẩn. Agent đang dùng một bản thì dùng được mục đã gộp.
- **Chỉ giữ bản này:** xóa các bản kia.
- **Để riêng:** không phải trùng, app không nhắc lại trên máy này.
- **Để sau:** xem nhóm kế tiếp.

Những nhóm khớp nhau hoàn toàn thì gộp một lần được. Bước vừa làm hoàn tác được cho tới khi đóng phần này.

### Tìm mật khẩu đã lộ

Cài đặt > Bảo mật > "Tìm mật khẩu đã lộ" đối chiếu mật khẩu trong kho với [Have I Been Pwned](https://haveibeenpwned.com/Passwords). Mặc định tắt. Khi bật, app hỏi lại mỗi tuần một lần, và cánh cửa của nhà có mật khẩu đã lộ sẽ hé mở.

App chỉ gửi 5 ký tự đầu của mã băm SHA-1, rồi tự so phần còn lại trên máy. Dịch vụ đó không nhận mật khẩu, tên đăng nhập hay tên trang. Họ vẫn thấy địa chỉ IP của bạn và những nhóm 5 ký tự được hỏi. Kết quả nằm trong một tệp đã mã hóa trên máy và bị xóa khi tắt.

### Logo của trang web

Cài đặt > Bảo mật > "Lấy logo của trang web" mặc định tắt. Khi bật, app tự hỏi trang chủ của từng trang, không qua dịch vụ trung gian. Trang ngoài internet không thể dẫn app vào thiết bị trong mạng nhà. Mỗi mục còn nhận link PNG hoặc SVG do bạn dán.

### Tủ, chạy ngầm và luôn mở

- Có hơn 120 mục thì app hiện tủ ngăn kéo thay cho khu phố. Đổi qua lại bằng "Xem tủ" và "Xem khu phố".
- Cài đặt > "App trên máy này": chạy ngầm cạnh đồng hồ khi đóng cửa sổ, và mở cùng máy tính. Mặc định tắt.
- Cài đặt > Bảo mật > "Luôn mở trên máy này" (chỉ Windows, mặc định tắt): khóa mở kho được DPAPI của Windows mã hóa theo tài khoản Windows của bạn. Phần mềm chạy dưới tài khoản đó cũng giải mã được, nên chỉ bật trên máy riêng. Bấm Khóa thì khóa này bị xóa.
- Cài đặt > Bảo mật > "Ẩn khỏi ảnh chụp màn hình" (chỉ Windows, mặc định tắt).

### Chất liệu

Cài đặt > "Giao diện" có bốn chất liệu: sứ, kính, giấy và mực, mỗi loại có bản sáng và tối.

App và `hv` dùng chung tài khoản và agent trên một máy, nên dùng cái nào cũng được.

### Không cần máy chủ

Chọn "Dùng trên máy này" rồi đặt mật khẩu chính. Không cần địa chỉ, mã mời hay tên tài khoản. Agent và extension (ghép với app) dùng được như khi có máy chủ.

- Kho là tệp `vault.db` trong thư mục cấu hình của Home Vault, mã hóa giống như trên máy chủ. App đọc thẳng tệp này, không mở cổng mạng nào.
- Hỏng máy là mất kho, nên hãy sao lưu: Cài đặt > "Lưu vào tệp". Cất tệp ở nơi khác. Tệp chỉ mở được bằng mật khẩu chính, nhưng ai có tệp vẫn thấy được tên agent và số mục.
- Để lấy lại kho, chọn "Mở từ tệp sao lưu" ở màn hình đầu. Nếu máy đang có kho khác, kho đó được giữ lại trong một tệp riêng. Sang máy mới thì kết nối lại các AI.
- Quên mật khẩu chính thì dùng mã khôi phục đã ghi lại khi tạo kho.
- Muốn dùng trên nhiều máy thì đồng bộ qua Google Drive hoặc OneDrive.

Không có màn hình thì dùng `hv register --here`, `hv login --here`, `hv backup TỆP`, `hv restore TỆP` và `hv recover`.

### Đồng bộ qua Google Drive hoặc OneDrive

Dành cho kho không có máy chủ. Trên máy đang có kho, vào Cài đặt > "Đồng bộ giữa các máy" > "Kết nối" và đăng nhập trong trình duyệt. Trên máy mới, chọn "Lấy kho từ Google Drive" hoặc "Lấy kho từ OneDrive" ở màn hình đầu rồi nhập mật khẩu chính.

- App đồng bộ khi mở kho, vài giây sau mỗi thay đổi, và 5 phút một lần khi kho đang mở. Muốn có ngay thì bấm "Đồng bộ ngay".
- Hai máy cùng sửa một mục thì cả hai bản được giữ, bản cũ hơn có thêm "(2)" ở tên. Một máy xóa còn máy kia sửa thì mục được giữ.
- Đổi mật khẩu chính trên một máy thì các máy khác cũng đổi theo.
- Agent và quyền đã chia sẻ không đồng bộ. Mỗi máy có agent riêng.
- Home Vault chỉ xin quyền vào thư mục riêng của nó, không đọc được tệp khác của bạn. Thư mục này ẩn trên Google Drive, còn trên OneDrive là Apps/Home Vault.
- Google và Microsoft không đọc được nội dung kho. Họ thấy số máy, cỡ tệp và lúc thay đổi. Ai lấy được tệp có thể thử đoán mật khẩu chính, nên hãy đặt mật khẩu dài.
- "Ngắt" dừng đồng bộ trên máy đó, kho ở máy và tệp trên Drive vẫn còn.

Bản tự build cần mã ứng dụng của riêng bạn trong `HOME_VAULT_GOOGLE_ID`, `HOME_VAULT_GOOGLE_SECRET` và `HOME_VAULT_MICROSOFT_ID` lúc build. Thiếu mã thì app ẩn dịch vụ đó.

### Kết nối AI trên máy

Mở trang Agent. App tự tìm Claude Code, Claude Desktop, Google Antigravity (agy), Codex và OpenCode đã có trên máy. Bấm "Kết nối" ở AI bạn muốn, mở lại AI đó, rồi mở một mục trong kho để chọn nó được dùng. Không cần gõ lệnh.

- Mỗi AI có tài khoản và khóa riêng, ghi trong cấu hình của chính nó. Vì vậy Claude Code luôn là `claude-code`, còn agy luôn là `agy`. Agent không phải tự chọn tài khoản.
- Agent chỉ thấy mục bạn chia sẻ, kèm tên đăng nhập. Nếu hai mục cùng hợp, nó được dặn phải hỏi bạn.
- Agent tìm mục, lấy mã 2FA và gọi API qua Home Vault, không nhận mật khẩu. Để chạy lệnh có bí mật trong terminal, dùng `hv run` như ở phần dưới.
- App chỉ thêm mục `home-vault` vào tệp cấu hình của AI. "Ngắt kết nối" gỡ mục đó và xóa tài khoản của agent.

### Gói cài cho Windows 11

Trên Windows 11 (từ bản 24H2 đã cập nhật), Home Vault có thể giữ passkey cho cả hệ thống: trình duyệt và app nào hỏi passkey, Windows cũng cho bạn chọn Home Vault. Windows chỉ cho phép việc này khi app được cài bằng gói MSIX. Hiện gói chưa ký và chưa được thử trên máy thật.

```powershell
cargo build --release --bin hv --bin home-vault
packaging/windows/pack.ps1
Add-AppxPackage -AllowUnsigned target/package/home-vault.msix   # PowerShell chạy bằng quyền quản trị
```

Sau đó mở Cài đặt trong app và bật "Passkey của Windows".

## Dùng extension

Extension điền mật khẩu, mã 2FA, lưu đăng nhập mới, tạo và dùng passkey. Có server thì chỉ cần extension: nó đăng nhập thẳng vào server và mở kho ngay trong trình duyệt, không cần cài app.

Để tự đóng gói:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
python3 extension/pack.py
```

- **Chrome, Edge, Brave:** mở `chrome://extensions`, bật chế độ nhà phát triển, chọn "Tải tiện ích đã giải nén" rồi chọn thư mục `extension/dist/chromium`.
- **Firefox 140 trở lên:** mở `about:debugging#/runtime/this-firefox`, chọn "Tải tiện ích tạm thời" rồi chọn `extension/dist/home-vault-gecko.zip`. Firefox bỏ tiện ích tạm thời khi thoát, cho tới khi có bản được Mozilla ký.

Sau khi cài, trang thiết lập tự mở để bạn đăng nhập hoặc tạo tài khoản bằng mã mời. Ở trang đăng nhập, bấm biểu tượng ngôi nhà trong ô nhập. Khi trang hỏi passkey, Home Vault hiện cửa sổ riêng để bạn chọn, và "Dùng cách khác" trả lại cho trình duyệt.

Bấm biểu tượng Home Vault trên thanh công cụ rồi chọn "Mở kho". Kho hiện thành khu phố như trong app, có phố riêng, tủ ngăn kéo, mã khôi phục 2FA, ô ẩn, dọn mục trùng, thêm agent và chọn mục nào agent được dùng. Trang "Tài khoản" có đổi mật khẩu chính, thiết bị đã đăng nhập và tìm mật khẩu đã lộ. Mã cài agent dán vào `hv agent join` trên máy chạy agent. Yêu cầu của agent vẫn được duyệt trên máy chạy `hv`, chưa duyệt được từ trang này.

- Mục chỉ được đưa ra ở đúng trang đã lưu, gồm các trang con cùng tên miền. Trang nhúng từ nơi khác không nhận được gì.
- Mỗi địa chỉ của một mục có thể khớp cả trang web (mặc định), đúng một host, mọi trang dưới một đường dẫn, đúng một địa chỉ, hoặc không bao giờ. Một mục có thể có nhiều địa chỉ.
- Khi trang hiện mã QR để bật 2FA, bấm biểu tượng Home Vault rồi chọn quét mã. Ảnh chỉ được đọc trong trình duyệt của bạn.
- Kho tự khóa sau 15 phút không dùng và khi thoát trình duyệt. "Luôn mở khóa trên máy này" giữ kho mở cho tới khi bạn tắt đi. Khi đó ai dùng được trình duyệt này đều mở được kho.
- Muốn trình duyệt không giữ kho, ghép extension với app `home-vault` trên cùng máy: chọn "Không có server" khi thiết lập, rồi dán mã trong Cài đặt của app. Extension khi đó chỉ hỏi app.

## Dùng `hv`

`hv` chạy trên Windows và Linux.

```sh
cargo install --path crates/cli
hv register --server https://vault.example.com --name TÊN --invite MÃ
hv add GitHub --username cino --totp
hv list
```

`hv` hỏi mật khẩu chính mỗi lần mở kho. `hv help` liệt kê mọi lệnh.

### Cho AI agent

Trên máy không có màn hình, `hv agent connect claude-code` làm như nút "Kết nối" trong app. `hv agent connect --help` liệt kê các AI được hỗ trợ.

Mỗi agent có tài khoản và khóa riêng, và chỉ thấy những mục bạn chia sẻ. Với agent khác, bạn cài một lần cho mỗi agent:

```sh
hv agent add claude            # in ra biến HV_AGENT, đặt cho riêng agent này
hv share GitHub claude         # mỗi lần dùng phải hỏi bạn
hv share GitHub claude --auto  # tự dùng, không cần hỏi
hv guide --install             # để agent tự biết cách dùng
hv approve --watch             # trả lời các yêu cầu đang chờ, kể cả của agent trên máy khác
hv phone add                   # ghép điện thoại để trả lời từ đó
hv log                         # agent nào đã dùng gì trên máy này
```

Agent dùng ba lệnh:

```sh
hv find github                                          # tìm, không hiện bí mật
hv run --env GH_TOKEN=hv://GitHub/password -- gh pr list  # đưa bí mật thẳng cho lệnh cần nó
hv totp GitHub                                          # mã 2FA
```

- `hv run` thay mọi biến có giá trị `hv://MỤC/TRƯỜNG`, và che bí mật nếu lệnh in chúng ra.
- Một mã 2FA không bao giờ được đưa cho hai agent. Agent đến sau chờ mã kế tiếp.
- Thu hồi có hiệu lực trong 15 giây. Mất kết nối tới máy chủ quá 15 phút thì `hv` ngừng đưa bí mật.

`hv guide --install` cài [hướng dẫn cho agent](skills/home-vault/SKILL.md) thành skill cho Claude Code, OpenCode và Codex. Agent khác có thể đọc bằng `hv guide`.

**Giới hạn cần biết.** Việc che bí mật chỉ ngăn lộ do vô ý. Agent nào được dùng một mục thì cũng có thể cố tình lấy bí mật của mục đó. Nếu agent chạy cùng tài khoản hệ điều hành với bạn, nó còn có thể tự đọc khóa của chính nó và bỏ qua bước hỏi, kể cả với mục chưa đặt `--auto`. Vì vậy chỉ chia sẻ những mục mà bạn chấp nhận cho agent đó biết.

### Cho agent chạy trên cloud

Agent không chạy trên máy bạn, như Muse, dùng Home Vault qua một cổng MCP. Khóa và bí mật ở lại máy bạn. Cổng tự điền bí mật vào yêu cầu rồi gửi đi. Mật khẩu chỉ rời máy bạn khi bạn bật `--browser` cho một mục.

```sh
hv agent add muse                 # in ra HV_AGENT, đây là token của riêng agent này
hv share GitHub muse              # mục cần có sẵn địa chỉ API, như https://api.github.com
hv gateway                        # chỉ nghe trên máy này, cổng 8771
tailscale serve --bg 8771         # địa chỉ HTTPS chỉ thiết bị trong Tailscale của bạn thấy
hv guide --gateway                # hướng dẫn để đưa cho agent
```

Ở phía agent, thêm máy chủ MCP `https://<tên máy>.<tailnet>.ts.net/mcp` với token là giá trị `HV_AGENT`. Muse xin bạn duyệt khi nó gọi một địa chỉ Tailscale lần đầu, nên lần gọi đó có thể bị quá giờ. Nhập token ở trang cấu hình bảo mật của nền tảng, đừng dán vào khung chat.

- Bí mật chỉ được gửi tới địa chỉ đã lưu trong mục. Địa chỉ `http://` không mã hóa trên đường truyền, nên chỉ lưu loại này cho mạng bạn tin cậy.
- Bạn trả lời được từ app, extension, một máy khác, hoặc [từ điện thoại](docs/owner.vi.md#trả-lời-từ-điện-thoại).
- Để khỏi duyệt từng lần, agent gửi được một kế hoạch: cần mục nào, trong bao lâu, để làm gì. Bạn duyệt một lần bằng `hv approve`.
- Khi duyệt, bạn chọn thời gian: `0` hay `once` cho một lần, `30m`, `8h` hay `7d` cho một khoảng thời gian, `always` cho tới khi bạn thu hồi. `hv plans` xem những gì đang được phép, `hv plans --stop muse` thu hồi, thêm `--item GitHub` để chỉ thu hồi một mục.
- Mục chưa đặt `--auto` phải chờ bạn trả lời bằng `hv approve`. Yêu cầu làm thay đổi dữ liệu (POST, PUT, PATCH, DELETE) luôn phải chờ, kể cả với mục `--auto` hay có kế hoạch, trừ khi trước đó bạn đã trả lời một yêu cầu thay đổi của mục đó bằng một khoảng thời gian hoặc `always`. Agent nhận "pending" rồi tự hỏi lại, và một yêu cầu hỏi lại nhiều lần vẫn chỉ được gửi một lần.
- Kết quả API và mã 2FA đi vào cuộc trò chuyện của agent, nên nhà cung cấp agent có thể lưu lại.
- Cổng phải đang chạy thì agent mới dùng được, nên hãy đặt nó trên máy luôn bật nếu bạn cần agent làm việc lúc PC tắt.

**Agent có shell riêng.** Agent như Muse dùng được [hv.py](skills/home-vault-gateway/hv.py), một file Python làm được mọi việc của cổng bằng lệnh, nên không phải gọi connector. Nó tự chờ khi cần bạn duyệt.

**Để agent đăng nhập trang web.** `hv.py login` chạy trên máy của agent, lấy mật khẩu và mã 2FA từ cổng rồi tự điền vào trình duyệt ở đó. Agent chỉ thấy kết quả, không thấy mật khẩu. Trình duyệt này giữ cookie, nên khi còn đăng nhập thì không cần dùng tới mật khẩu. Bạn bật cho từng mục:

```sh
hv share GitHub muse --browser          # mỗi lần đăng nhập phải hỏi bạn
hv share GitHub muse --browser --auto   # tự đăng nhập, không cần hỏi
```

Cách này tránh để mật khẩu lọt vào cuộc trò chuyện, nhưng mật khẩu vẫn tới máy của agent. Agent cố tình thì đọc được, và nhà cung cấp máy đó cũng có thể, chẳng hạn khi proxy của họ giải mã HTTPS. Đừng bật cho email chính hay ngân hàng.

**Passkey.** Khi bạn yêu cầu, agent tạo được passkey riêng cho một tài khoản và bạn duyệt trước khi nó được lưu vào mục. Khóa không rời máy chạy cổng: cổng ký hộ, còn trình duyệt của agent chỉ nhận chữ ký. Ai được chia sẻ mục đó cũng dùng được passkey trong mục.

## Riêng tư

- Không thu thập số liệu và không tự gửi báo cáo lỗi.
- App, extension và `hv` chỉ kết nối tới máy chủ của bạn, và app tới Google Drive hoặc OneDrive nếu bạn bật đồng bộ, tới Have I Been Pwned nếu bạn bật tìm mật khẩu đã lộ (extension cũng vậy), và tới trang chủ của các trang web trong kho nếu bạn bật lấy logo. Mỗi ngày một lần app còn hỏi GitHub có bản mới không, không kèm thông tin nào về bạn hay phiên bản đang dùng. Trên Windows, app đã cài tải sẵn bản mới từ GitHub và chỉ cài khi bạn bấm "Cập nhật". Tắt trong Cài đặt > "Giới thiệu". Riêng cổng cho agent ở nơi khác (`hv gateway`, hoặc trong app khi bạn thêm agent như vậy) còn gọi các địa chỉ đã lưu trong mục, khi agent yêu cầu. Máy chủ chỉ kết nối ra ngoài khi bạn bật gửi mail.
- Máy chủ không đọc được tên mục, mật khẩu hay ghi chú. Nó biết tên tài khoản, email nếu bạn nhập, tên thiết bị, agent nào được chia sẻ mục nào (dưới dạng mã số), và thời điểm thay đổi.

## Giấy phép

[PolyForm Shield 1.0.0](LICENSE). Cá nhân và công ty được dùng miễn phí, kể cả trong công việc. Bạn được thu tiền công cài đặt và hỗ trợ, nhưng không được bán lại Home Vault hay làm sản phẩm cạnh tranh từ mã này. Chi tiết ở [COMMERCIAL.md](COMMERCIAL.md).
