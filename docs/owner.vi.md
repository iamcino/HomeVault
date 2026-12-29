# Hướng dẫn cho owner

[English](owner.md) · [Hướng dẫn cho agent](agent.vi.md) · [README](../README.md)

Owner là bạn: người giữ kho, đặt mật khẩu chính và quyết định agent nào được dùng gì. Mọi việc trong phần 1 đến 6 làm được bằng app, không cần gõ lệnh.

> Home Vault đang ở giai đoạn đầu và chưa có ai ngoài dự án kiểm tra bảo mật. Hãy thử với tài khoản không quan trọng trước.

## 1. Bắt đầu

Trên Windows, tải `HomeVault-Setup` ở [Releases](https://github.com/iamcino/HomeVault/releases) rồi chạy. Không cần quyền quản trị. Bộ cài chưa có chữ ký số nên Windows có thể cảnh báo.

### Chọn nơi để kho

Lần đầu mở, app hỏi "Kho của bạn nằm ở đâu?".

| Bạn muốn | Chọn |
| --- | --- |
| Dùng một máy, không cần cài gì thêm | "Dùng trên máy này" |
| Nhiều máy, không có máy chủ | "Dùng trên máy này", rồi bật đồng bộ qua Google Drive hoặc OneDrive |
| Nhiều thiết bị, và bạn có máy chủ riêng | "Dùng máy chủ của tôi" |
| Có máy chủ, chỉ cần trình duyệt | Extension, không cần app |
| Có máy chủ, không muốn cài gì, hoặc đang ở điện thoại | Mở địa chỉ máy chủ trong trình duyệt |

Cách chạy máy chủ, và rủi ro khi mở kho trên web, nằm ở [README](../README.md#chạy-máy-chủ).

Trên web, tải lại trang là khóa kho. Đóng tab là đăng xuất, nên lần đăng nhập sau hỏi lại bước thứ hai. Trên máy của riêng bạn, bật "Ghi nhớ trình duyệt này" khi đăng nhập: từ đó chỉ hỏi mật khẩu chính. Nút EN/VI và nút chọn chất liệu, sáng tối nằm ở góc trên bên phải trang đăng nhập và trang "Tài khoản".

### Hai thứ phải giữ

- **Mật khẩu chính:** ít nhất 12 ký tự. Hãy chọn một câu dài mà chỉ bạn nghĩ ra. Không ai lấy lại giúp được, kể cả người giữ máy chủ.
- **Mã khôi phục:** chỉ hiện một lần khi tạo kho. Ghi ra giấy và cất ngoài máy tính. Đây là cách duy nhất để vào lại khi quên mật khẩu chính.

Mất cả hai là mất kho.

### Chuyển mật khẩu từ app khác

1. Ở app cũ hoặc trình duyệt cũ, xuất mật khẩu ra tệp CSV. Với Bitwarden, chọn JSON không mã hóa.
2. Trong Home Vault, mở Cài đặt > "Nhập và xuất" > "Chọn tệp".
3. Xem số mục rồi đồng ý. Mục đã có thì được bỏ qua.
4. Xóa tệp vừa xuất, vì ai mở cũng đọc được.

Passkey chưa nhập được. Hãy tạo lại ở từng trang web.

## 2. Dùng hằng ngày

Mỗi mục là một ngôi nhà trong khu phố. Gõ vào ô tìm để tới thẳng mục cần, hoặc bấm vào nhà.

| Phím | Việc |
| --- | --- |
| `Ctrl+F` | Tìm |
| `Ctrl+N` | Thêm mục |
| `Ctrl+U` | Sao chép tên đăng nhập của mục đang mở |
| `Ctrl+T` | Sao chép mã 2FA của mục đang mở |
| `Ctrl+L` | Khóa kho |
| `Esc` | Quay lại |

Bí mật đã sao chép tự xóa khỏi clipboard sau 30 giây. App tự khóa sau 15 phút không dùng, đổi được trong Cài đặt > "Bảo mật".

### Trong một mục có gì

Nhà chỉ hiện những gì mục đó đang có. Bấm "Thêm" để ghi chú, chọn logo, đặt mã 2FA, thêm ô ẩn hoặc cho agent dùng.

- **Mật khẩu, tên đăng nhập, mã 2FA:** mỗi thứ có nút xem, sao chép và sửa riêng.
- **Link:** trang web của mục. Extension chỉ điền ở những trang này, và agent chỉ gửi mật khẩu tới những địa chỉ này. Mỗi dòng một link.
- **Ghi chú:** agent được chia sẻ mục này đọc được ghi chú. Đừng để bí mật ở đây.
- **Ô ẩn:** nơi để mã PIN hay câu trả lời bí mật. Agent không đọc được.
- **Mã khôi phục 2FA:** dán cả khối mà trang web đưa, app tự tách từng mã. "Sao chép và đánh dấu đã dùng" gạch mã đó đi để bạn biết còn bao nhiêu. Agent không đọc được.

- **Mật khẩu cũ:** khi đổi mật khẩu, mục giữ lại tối đa 10 mật khẩu trước đó. Xem lại ở đây khi trang web chưa nhận mật khẩu mới. Agent không đọc được.

"Thêm mục" tạo được đăng nhập, thẻ ngân hàng hoặc ghi chú. Sau khi tạo mật khẩu mạnh, bạn chọn độ dài và bỏ bớt loại ký tự mà trang web không nhận: chữ hoa, chữ số hoặc ký hiệu. Mật khẩu mà extension tạo ngay trên trang web cũng theo lựa chọn này. "Dễ gõ" ghép mật khẩu từ các âm tiết, như `Kemo-tavi-dulo-7`, hợp với Wi-Fi, TV hay máy chơi game.

Thẻ ngân hàng: extension hiện nút Home Vault ở ô số thẻ của trang thanh toán. Bấm vào để chọn thẻ, danh sách nói rõ thẻ sẽ điền vào trang nào. Chỉ trang `https` mới dùng được.

### Thùng rác

Mục đã xóa nằm trong thùng rác 30 ngày, còn agent mất quyền dùng ngay. Muốn lấy lại, mở Cài đặt > "Thùng rác" rồi bấm "Khôi phục". Trong extension, thùng rác nằm ở trang "Tài khoản". Mục lấy lại không còn chia sẻ cho agent nào.

### Chia phố

Phố là nhóm do bạn tự đặt, ví dụ Công việc, Nhà, Ngân hàng. Chọn phố khi sửa một mục, và xem từng phố ở menu bên trái. Khi cửa sổ hẹp, vuốt hoặc bấm mũi tên dưới khu phố để qua từng phố.

### Tủ ngăn kéo

Khi có hơn 120 mục, khu phố trở nên chật, nên app chuyển sang tủ: mỗi mục một ngăn kéo, xếp theo tên. "Xem tủ" và "Xem khu phố" ở đầu menu bên trái đổi qua lại, có bao nhiêu mục cũng được. Ngăn kéo hé mở là mật khẩu yếu hoặc đã lộ. Có đèn lồng là agent được dùng mục đó.

### Classic

Classic là giao diện gọn, không có khu phố. Chọn nó trong nút có các vật liệu, trong app hoặc trên trình duyệt. Các mục là biểu tượng xếp theo nhóm, mục đang chọn mở thành thẻ ở bên cạnh. Nhóm chính là phố: đặt tên bằng "Nhóm mới" ở cuối, chọn nhóm trong thẻ của mục, đổi tên bằng nút bút chì. Phím mũi tên đi từ mục này sang mục khác. Dấu "!" nhỏ trên biểu tượng là mật khẩu yếu, đã lộ hoặc bị trùng. Chọn lại một vật liệu là khu phố trở về.

### Điền trên trình duyệt

Cài extension theo [README](../README.md#dùng-extension), rồi chọn một trong hai:

- **Có máy chủ:** đăng nhập thẳng trong extension.
- **Không có máy chủ:** trong app mở Cài đặt > "Trình duyệt" > "Ghép trình duyệt", rồi dán mã vào extension. App phải đang chạy. Muốn app vẫn chạy khi đóng cửa sổ, bật Cài đặt > "App trên máy này" > "Chạy ngầm khi đóng cửa sổ".

Ở trang đăng nhập, bấm biểu tượng ngôi nhà trong ô nhập, hoặc nhấn `Ctrl+Shift+L`: trang có một tài khoản thì điền luôn, có nhiều thì chọn bằng phím mũi tên. Đổi phím trong trang phím tắt extension của trình duyệt. Khi Home Vault hỏi lưu một đăng nhập bạn không muốn giữ, bấm "Đừng hỏi ở đây", từ đó nó không hỏi trên trang này nữa. Muốn bật lại, bấm biểu tượng Home Vault trên thanh công cụ rồi bấm "Hỏi lại". Khi trang hiện mã QR để bật 2FA, bấm biểu tượng Home Vault trên thanh công cụ rồi chọn quét mã. Khi trang hỏi passkey, Home Vault hiện cửa sổ để bạn chọn.

### Mở kho ngay trong trình duyệt

Nếu dùng máy chủ, bấm biểu tượng Home Vault trên thanh công cụ rồi chọn "Mở kho". Vẫn là khu phố đó, có phố, tủ, mã khôi phục, ô ẩn và mục trùng như trong app. Kéo một ngôi nhà thả vào tên phố ở menu bên trái để chuyển phố.

Những gì app để trong Cài đặt thì ở đây nằm trong trang "Tài khoản": đổi mật khẩu chính, thiết bị đã đăng nhập, luôn mở khóa, tìm mật khẩu đã lộ, nhập và xuất. Trên Chrome và Edge, logo lấy từ những gì trình duyệt đã lưu sẵn, nên không trang web nào bị hỏi. Khi agent hỏi, yêu cầu hiện ngay trên đầu trang này để bạn trả lời, và biểu tượng Home Vault trên thanh công cụ hiện số yêu cầu đang chờ.

## 3. Giữ kho gọn và an toàn

- **Dọn mục trùng:** dòng "Mục trùng" hiện cạnh khu phố khi có. Với mỗi nhóm bạn có thể gộp, chỉ giữ một bản, để riêng, hoặc để sau. Có thể hoàn tác cho tới khi đóng phần này.
- **Tìm mật khẩu đã lộ:** Cài đặt > "Bảo mật". Mặc định tắt. App chỉ gửi 5 ký tự đầu của mã băm tới Have I Been Pwned, không gửi mật khẩu.
- **Logo của trang web:** Cài đặt > "Bảo mật" > "Lấy logo của trang web". Mặc định tắt. App hỏi thẳng trang chủ của từng trang, không qua dịch vụ nào khác, nên các trang đó thấy địa chỉ IP của bạn. Muốn tự chọn, vào nhà, bấm "Thêm", chọn "Logo khác" (trong extension: "Thêm" ở dòng Logo) và dán link PNG hoặc SVG, ví dụ từ [selfh.st/icons](https://selfh.st/icons/). Logo tự chọn được lưu trong kho và đi theo khi đồng bộ, agent không thấy nó.
- **Cửa hé mở** nghĩa là mật khẩu của nhà đó yếu hoặc đã lộ. Vào nhà, đổi mật khẩu ở trang web rồi lưu bản mới.
- **Passkey:** thêm trên web hoặc trong extension, trang Tài khoản. Đa số passkey mở được kho mà không cần mật khẩu chính.
- **Xác thực hai bước:** dành cho tài khoản trên máy chủ. Thiết bị mới phải có thêm mã 6 số, passkey hoặc mã qua email. Đừng chỉ lưu mã này trong chính Home Vault, vì bạn cần nó để vào kho.

### Máy của bạn và các thiết bị khác

- **Luôn mở trên máy này:** Cài đặt > "Bảo mật". Chỉ có trên Windows, mặc định tắt. Bạn mở kho một lần bằng mật khẩu chính, sau đó app không hỏi lại, kể cả sau khi khởi động lại máy. Ai dùng được tài khoản Windows của bạn cũng mở được kho, nên chỉ bật trên máy riêng. Bấm "Khóa" thì kho vẫn khóa, và lần sau hỏi mật khẩu một lần.
- **Mở cùng máy tính:** Cài đặt > "App trên máy này", sau khi bật "Chạy ngầm khi đóng cửa sổ". App chờ sẵn cạnh đồng hồ.
- **Khóa cùng Windows:** Cài đặt > "Bảo mật". Ban đầu tắt. Bạn khóa máy (Win+L) thì kho cũng khóa.
- **Ẩn khỏi ảnh chụp màn hình:** Cài đặt > "Bảo mật". Chỉ có trên Windows. Cửa sổ không hiện trong ảnh chụp, video quay và khi chia sẻ màn hình.
- **Đổi mật khẩu chính:** Cài đặt > "Tài khoản" > "Đổi mật khẩu". Mã khôi phục không đổi. Các bản sao lưu cũ vẫn mở bằng mật khẩu cũ. Nếu dùng máy chủ, các thiết bị khác sẽ bị đăng xuất.
- **Mất một thiết bị:** nếu dùng máy chủ, vào Cài đặt > "Thiết bị đã đăng nhập" > "Đăng xuất". Những gì thiết bị đó đã đọc thì không lấy lại được, nên hãy đổi cả các mật khẩu quan trọng.

### Sao lưu

Nếu kho nằm trên máy này, hỏng máy là mất kho. Vào Cài đặt > "Sao lưu" > "Lưu vào tệp" và cất tệp ở nơi khác. Tệp chỉ mở được bằng mật khẩu chính.

Nếu dùng máy chủ, người giữ máy chủ chạy `vault-server backup TỆP`. Lệnh này chép cả cơ sở dữ liệu ra một tệp mới, kể cả khi máy chủ đang chạy.

### Khi máy chủ không trả lời

App giữ một bản sao đã niêm phong của kho, chỉ mở được bằng mật khẩu chính. Khi không nối được máy chủ, app hiện bản sao đó và cho biết nó cũ bao lâu. Bạn xem, sao chép và điền được, nhưng chưa sửa được gì cho tới khi máy chủ chạy lại. App tự hỏi lại máy chủ. Khi bạn đăng xuất một thiết bị, bản sao trên thiết bị đó bị xóa vào lần kế tiếp nó gặp máy chủ.

Khi hai thiết bị sửa cùng một mục gần như cùng lúc, cả hai thay đổi đều được giữ. Nếu cùng sửa một ô thì lần lưu sau được tính, và mật khẩu trước đó nằm ở "Mật khẩu cũ".

### Bản mới

Trên Windows, app đã cài sẽ tự tải bản mới từ GitHub và kiểm tra tệp còn nguyên vẹn, và hiện nút "Cập nhật" kèm số phiên bản ở hàng trên cùng, ở màn hình khóa và trong menu của biểu tượng ở khay. Bấm một lần là đủ: nếu chưa tải xong, nút chạy phần trăm rồi tự cài. App đóng lại một lát, bộ cài xây thêm một tầng cho ngôi nhà, rồi app tự mở lại. Nếu bạn đang nhập dở, app đợi bạn xong. Kho và cài đặt giữ nguyên. Nếu có lỗi, app nói lý do, nút đổi thành "Thử cập nhật lại", và Cài đặt có thêm "Tải thủ công". Mọi việc được ghi trong `%APPDATA%\home-vault\update.log`, không gửi cho ai. Ở nơi khác, nút đó mở trang tải. Không muốn nhận tin bản mới thì tắt trong Cài đặt > "Giới thiệu". Sau khi cập nhật, mở lại các AI đang dùng Home Vault.

### Đồng bộ không cần máy chủ

Cài đặt > "Đồng bộ giữa các máy" > "Kết nối". Trên máy mới, chọn "Lấy kho từ Google Drive" hoặc "Lấy kho từ OneDrive" ở màn hình đầu. Google và Microsoft không đọc được nội dung kho. Agent không đồng bộ, mỗi máy có agent riêng.

## 4. Kết nối AI

1. Mở trang Agent. App tự tìm Claude Code, Claude Desktop, Google Antigravity, Codex và OpenCode trên máy.
2. Bấm "Kết nối" ở AI bạn muốn và nhập mật khẩu chính.
3. Mở lại AI đó.
4. Mở một mục trong kho và chọn AI được dùng mục đó thế nào.

Mỗi AI có tên, tài khoản và khóa riêng. Nó chỉ thấy những mục bạn chia sẻ. Với agent khác trên máy này, bấm "Thêm agent", rồi đặt giá trị app đưa ra vào biến `HV_AGENT` của riêng agent đó. AI chạy trên cloud hoặc trên máy khác thì chọn "Nơi khác, cloud". Phần 7 có chi tiết.

### Chọn mức cho từng mục

| Mức | Ý nghĩa | Hợp với |
| --- | --- | --- |
| "Không" | Agent không biết mục này có tồn tại | Ngân hàng, email chính |
| "Hỏi trước" | Mỗi lần dùng, bạn phải đồng ý | Tài khoản công việc, nơi thay đổi được dữ liệu |
| "Tự động" | Dùng ngay, không hỏi | Khóa API chỉ đọc, tài khoản thử nghiệm |
| "Đăng nhập web trên máy của agent" | Mật khẩu được gửi tới máy của agent | Chỉ khi thật cần, không dùng cho ngân hàng hay email chính |

Nên bắt đầu bằng "Hỏi trước". Agent càng ít mục thì càng ít rủi ro, và nó cũng dễ chọn đúng tài khoản hơn.

## 5. Trả lời khi agent hỏi

App hiện tên agent, mục nó cần, việc sẽ làm và lý do nó đưa ra. Bạn chọn thời gian: một lần, 30 phút, 8 giờ, 7 ngày, tự nhập, hoặc tới khi thu hồi. Sau đó nhập mật khẩu chính để cho phép.

Mật khẩu chính luôn được hỏi, kể cả khi kho đang mở, để phần mềm khác trên máy không bấm thay bạn.

Nếu dùng máy chủ, bạn trả lời được ở bất kỳ đâu có kho của mình: app, trang "Mở kho" của extension, hoặc `hv approve`. Agent chạy trên máy nào cũng được. Máy chủ chỉ chuyển câu hỏi đã mã hóa và không đọc được.

### Trả lời từ điện thoại

Cần máy chủ có tên miền và HTTPS, và điện thoại mở được địa chỉ đó.

1. Trong app, mở Cài đặt > "Trả lời agent từ điện thoại" > "Hiện mã QR". Trong extension, phần đó nằm ở trang "Tài khoản" > "Điện thoại". Trên máy không có màn hình, dùng `hv phone add`.
2. Quét mã bằng camera của điện thoại, đặt tên rồi bấm "Ghép điện thoại này". Trên iPhone, thêm trang vào màn hình chính trước, vì iPhone chỉ cho trang ở đó gửi thông báo.
3. Bấm "Bật thông báo". Từ đó điện thoại báo khi agent cần bạn.

Điện thoại chỉ nói đồng ý hay từ chối. Nó không giữ mật khẩu nào và không mở được kho. Nó cũng không hỏi mật khẩu chính, nên hãy khóa màn hình điện thoại. Mất điện thoại thì gỡ nó ở đúng chỗ đã ghép: những gì điện thoại đó đã cho phép dừng theo. Passkey mới do agent tạo chỉ cho phép được trên máy tính.

Thông báo đi qua dịch vụ của hãng làm trình duyệt (Google, Apple, Mozilla). Họ biết điện thoại vừa được gọi lúc nào, không biết về việc gì. Không bật thông báo thì không có gì đi qua họ, và bạn tự mở trang ra xem.

Trang trên điện thoại do máy chủ của bạn gửi tới. Kẻ chiếm được máy chủ có thể sửa trang đó để trả lời thay bạn, nhưng chỉ với những mục bạn đã chia sẻ cho agent, và không đọc được kho. Nếu máy chủ do người khác giữ thì chỉ trả lời trên máy tính.

Hãy từ chối khi:

- bạn không giao việc nào cần tới mục đó,
- lý do mơ hồ, hoặc không khớp với việc sẽ làm,
- yêu cầu làm thay đổi dữ liệu mà bạn chỉ nhờ xem.

Yêu cầu làm thay đổi dữ liệu vẫn được hỏi riêng. Nếu bạn cho loại này lâu hơn một lần, mọi thay đổi với mục đó đều được phép trong thời gian ấy.

## 6. Thu hồi

- **Một mục của một agent:** mở trang của agent, bấm "Thu hồi" ở mục đó.
- **Quyền đang có hạn:** xem trong "Đang được phép trên máy này" trên trang Agent.
- **Cả agent:** "Ngắt kết nối" với AI do app kết nối, hoặc xóa agent.

Thu hồi có hiệu lực trong 15 giây. Nó không lấy lại được thứ agent đã đọc. Nếu nghi ngờ, hãy đổi mật khẩu ở chính trang web đó.

## 7. Agent ở nơi khác

### Không có máy chủ: qua Google Drive của bạn

Cách này chạy cả khi máy bạn tắt. App đặt cho mỗi agent một tệp trong thư mục của bạn và tự cập nhật. Chỉ agent đó mở được tệp của nó. Google thấy tên, kích thước và lúc tệp thay đổi.

1. Cài [Google Drive cho máy tính](https://www.google.com/drive/download/) và đăng nhập. Bạn không cần đăng ký mã hay dự án nào với Google.
2. Ở trang Agent, bấm "Thêm agent", gõ tên, chọn "Nơi khác, cloud" rồi "Google Drive". Chọn "Drive của tôi", hoặc một thư mục trong đó.
3. Mở từng mục agent được dùng và để "Tự động". Mục để "Hỏi trước" không có trong tệp, vì khi máy bạn tắt thì không ai trả lời được.
4. Trong cài đặt của agent, nối nó với Google Drive của bạn. Rồi gửi cho nó lời nhắn app đã viết sẵn. Mã trong đó dùng được trong 24 giờ.

Agent cần có máy riêng để chạy `hv`, như Muse. Agent chỉ có khung chat thì không mở được tệp. Nó chỉ xem và đăng nhập: yêu cầu làm thay đổi dữ liệu cần bạn duyệt, nên phải đi cách khác.

Nút "Dừng" ở phần "Agent ở nơi khác" xóa các tệp đó. Agent ngừng dùng thứ nó đang có sau nhiều nhất một ngày, nhưng cũng như bất kỳ ai đã thấy mật khẩu, nó có thể đã giữ lại. Nếu lo, hãy đổi mật khẩu ở chính trang web. Thư mục nào cả hai bên cùng tới được cũng dùng được.

### Không có máy chủ: qua Tailscale

Kho và khóa ở lại trên máy này. Agent chỉ vào được khi app đang chạy, qua mạng [Tailscale](https://tailscale.com) của riêng bạn. Không có gì mở ra internet.

1. Ở trang Agent, bấm "Thêm agent", gõ tên, chọn "Nơi khác, cloud" rồi "Tailscale".
2. App tự tìm Tailscale. Nếu chưa có, bấm "Tải Tailscale", cài rồi đăng nhập. Nếu Tailscale chưa bật HTTPS, bấm "Bật HTTPS", chỉ một lần. App tự nối tiếp.
3. Trong cài đặt của agent, nối nó với Tailscale của bạn, và dán token vào chỗ giữ bí mật với tên `HOME_VAULT_TOKEN`. Rồi gửi cho nó lời nhắn app đã viết sẵn.
4. Mở một mục và chọn agent được dùng thế nào.

Phần "Agent ở nơi khác" trên trang Agent cho biết cổng có đang mở không, và tắt được ở đó. Bấm "Chạy ngầm" để agent vẫn làm việc khi bạn đóng cửa sổ. Khi máy tắt hoặc ngủ, agent phải chờ.

### Có máy chủ: agent có máy riêng, như Muse

Cần máy chủ mà agent tới được qua HTTPS. Máy tính của bạn tắt cũng được.

1. Trong trình duyệt, mở kho > "Agent", gõ tên rồi bấm "Thêm agent". Trong app, chọn thêm "Nơi khác, cloud".
2. Bấm "Chép lời nhắn" và gửi cho agent. Lời nhắn nói Home Vault là gì, [hướng dẫn](agent.vi.md#trên-máy-của-chính-bạn) ở đâu và kết nối thế nào. Bạn sửa lời tùy ý. Mã bên trong chỉ dùng một lần, trong một giờ.
3. Mở một mục, bấm "Thêm" và cho agent dùng. Nếu agent phải tự đăng nhập trang web, bật thêm phần đăng nhập trên máy của agent. Mục đó cần có link của trang web.
4. Agent hỏi, bạn trả lời trong trình duyệt hoặc trên điện thoại. Chọn thời gian dài hơn để ít bị hỏi hơn.

Khi đó khóa của agent nằm trên máy của nó. Vì vậy "Hỏi trước" là quy tắc agent làm theo, không phải bức tường: chỉ chia sẻ thứ agent này được phép biết. Thu hồi mục hoặc xóa agent thì nó không nhận thêm gì nữa.

### Máy khác của bạn, chung máy chủ

Lấy mã cài trong trang kho của extension ("Thêm agent"), hoặc bằng `hv agent add TÊN --elsewhere`. Rồi trên máy kia:

```sh
hv agent join --server https://vault.example.com
```

### Giống cách của app, bằng dòng lệnh

Cách này khóa ở lại với bạn, agent chỉ có một token. Máy chạy cổng phải luôn bật. Phần này dùng `hv`, vì máy đó thường không có màn hình.

```sh
hv agent add muse           # in ra token của riêng agent này
hv share GitHub muse        # mục cần có sẵn link API, như https://api.github.com
hv gateway                  # để chạy trên máy luôn bật
tailscale serve --bg 8771   # địa chỉ HTTPS chỉ mạng Tailscale của bạn thấy
hv approve --watch          # trả lời yêu cầu
```

1. Ở nền tảng của agent, thêm máy chủ MCP `https://<tên máy>.<tailnet>.ts.net/mcp`. Nhập token ở trang bảo mật của nền tảng, đừng dán vào khung chat.
2. Đưa cho agent nội dung của `hv guide --gateway`, bằng lời của bạn. Ví dụ: "Mình có cài Home Vault để chia sẻ vài tài khoản với bạn. Bạn đọc hướng dẫn này, thấy chỗ nào không ổn thì nói mình nhé." Một số agent từ chối nếu chỉ nhận được một loạt mệnh lệnh.
3. Để khỏi duyệt nhiều lần, nhờ agent gửi một kế hoạch cho cả công việc. Bạn duyệt một lần, từ một lần dùng cho tới khi thu hồi.

`hv plans` cho biết những gì đang được phép. `hv plans --stop muse` dừng lại. `hv log` cho biết agent đã dùng gì trên máy này. `hv agent stop` ngắt mọi agent cùng lúc.

Kết quả API và mã 2FA đi vào cuộc trò chuyện của agent, nên nhà cung cấp agent có thể lưu lại.

## 8. Giới hạn cần biết

- Home Vault giữ mật khẩu khỏi khung chat và nhật ký. Nó không cản được một agent cố tình lấy bí mật của mục đã được chia sẻ. Chỉ chia sẻ những gì bạn chấp nhận cho agent đó biết.
- Agent chạy cùng tài khoản hệ điều hành với bạn có thể đọc khóa của chính nó và bỏ qua bước hỏi, kể cả với mục để "Hỏi trước".
- Máy đã nhiễm mã độc thì không trình quản lý mật khẩu nào bảo vệ được kho khi nó đang mở.

## 9. Khi có chuyện

| Chuyện gì | Làm gì |
| --- | --- |
| Quên mật khẩu chính, kho trên máy | Dùng mã khôi phục ở màn hình mở khóa |
| Quên mật khẩu chính, có máy chủ | "Quên mật khẩu": cần mã gửi qua email và mã khôi phục. Máy chủ không gửi mail thì người giữ máy chủ chạy `vault-server reset TÊN` |
| Mất điện thoại có app xác thực | Dùng một trong 10 mã dự phòng. Hết mã thì người giữ máy chủ chạy `vault-server no-second-step TÊN` |
| Muốn gỡ app | Ngắt kết nối các AI ở trang Agent trước, rồi gỡ trong Cài đặt của Windows. Kho vẫn ở lại trên máy |
| Mất máy tính, có máy chủ | Trên thiết bị khác, đặt lại mật khẩu chính bằng "Quên mật khẩu". Việc này đăng xuất mọi thiết bị cũ. Máy đó có passkey của kho thì xóa passkey ở trang Tài khoản. Nếu lúc mất kho đang mở, đổi cả mật khẩu các tài khoản quan trọng |
| Mất máy tính, kho trên máy | Mở kho từ tệp sao lưu hoặc từ Drive trên máy mới. Nếu lúc mất kho đang mở, đổi mật khẩu các tài khoản quan trọng |
| Agent làm việc lạ | Thu hồi, xem `hv log`, rồi đổi mật khẩu các mục nó được dùng |
| Extension không điền | Xem link của mục có đúng trang đó không, và app có đang mở không nếu extension ghép với app |
| Agent báo không thấy mục | Chia sẻ mục đó, hoặc xem bạn có chia sẻ nhầm cho agent khác không |
