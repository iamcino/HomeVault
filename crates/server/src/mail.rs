//! Mail to members: codes they asked for, and notices about their account.
//!
//! Optional. Letters are plain text and hold no links, so people can learn that
//! a mail from Home Vault never asks them to click.

use std::{net::IpAddr, time::Duration};

use lettre::{
    message::{header::ContentType, Mailbox},
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use tokio::sync::mpsc;

const TRIES: u32 = 4;
/// Letters waiting to go out. More than this are dropped, so a dead mail
/// server cannot fill the memory.
const WAITING: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Letter {
    Invite { code: String },
    Reset { code: String },
    ConfirmEmail { code: String },
    LoginCode { code: String },
    SecondChanged,
    NewLogin { device: String, from: IpAddr },
    PasswordChanged,
    RecoveryChanged,
    EmailChanged,
    NewAgent { agent: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Vi,
    En,
}

impl Letter {
    /// Subject and text.
    pub fn write(&self, lang: Lang) -> (&'static str, String) {
        let vi = lang == Lang::Vi;
        let (subject, body) = match (self, vi) {
            (Letter::Invite { code }, true) => (
                "Lời mời dùng Home Vault",
                format!("Bạn được mời tạo tài khoản Home Vault. Mở app, chọn \"Tạo tài khoản\" và nhập mã này trong 7 ngày:\n\n{code}\n\nNếu bạn không biết ai mời mình, hãy bỏ qua mail này."),
            ),
            (Letter::Invite { code }, false) => (
                "Your invitation to Home Vault",
                format!("You are invited to create a Home Vault account. Open the app, choose \"Create account\" and enter this code within 7 days:\n\n{code}\n\nIf you do not know who invited you, ignore this mail."),
            ),
            (Letter::Reset { code }, true) => (
                "Mã đặt lại mật khẩu Home Vault",
                format!("Nhập mã này trong app trong vòng 30 phút, cùng với mã khôi phục của bạn:\n\n{code}\n\nNếu bạn không yêu cầu, hãy bỏ qua mail này. Không ai đặt lại được mật khẩu khi chỉ có mã này. Đừng gửi mã khôi phục cho bất kỳ ai."),
            ),
            (Letter::Reset { code }, false) => (
                "Your Home Vault reset code",
                format!("Enter this code in the app within 30 minutes, along with your recovery code:\n\n{code}\n\nIf you did not ask for this, ignore this mail. Nobody can reset the password with this code alone. Never send your recovery code to anyone."),
            ),
            (Letter::ConfirmEmail { code }, true) => (
                "Xác nhận địa chỉ email cho Home Vault",
                format!("Nhập mã này trong app trong vòng 30 phút để dùng địa chỉ này với Home Vault:\n\n{code}\n\nNếu bạn không yêu cầu, hãy bỏ qua mail này."),
            ),
            (Letter::ConfirmEmail { code }, false) => (
                "Confirm your email address for Home Vault",
                format!("Enter this code in the app within 30 minutes to use this address with Home Vault:\n\n{code}\n\nIf you did not ask for this, ignore this mail."),
            ),
            (Letter::LoginCode { code }, true) => (
                "Mã đăng nhập Home Vault",
                format!("Nhập mã này để đăng nhập, trong vòng 10 phút:\n\n{code}\n\nNếu không phải bạn, ai đó đã biết mật khẩu chính của bạn. Hãy đổi mật khẩu ngay, và đừng đưa mã này cho bất kỳ ai."),
            ),
            (Letter::LoginCode { code }, false) => (
                "Your Home Vault login code",
                format!("Enter this code to log in, within 10 minutes:\n\n{code}\n\nIf this was not you, someone knows your master password. Change it now, and give this code to nobody."),
            ),
            (Letter::SecondChanged, true) => (
                "Xác thực hai bước của Home Vault đã đổi",
                "Cách xác nhận khi đăng nhập thiết bị mới vừa được thay đổi.\n\nNếu không phải bạn, hãy đổi mật khẩu chính ngay và báo cho người giữ máy chủ.".into(),
            ),
            (Letter::SecondChanged, false) => (
                "Two-step login of Home Vault was changed",
                "How new devices confirm a login was just changed.\n\nIf this was not you, change your master password now and tell whoever runs the server.".into(),
            ),
            (Letter::NewLogin { device, from }, true) => (
                "Có thiết bị mới đăng nhập Home Vault",
                format!("Thiết bị: {device}\nĐịa chỉ IP: {from}\n\nNếu không phải bạn, hãy mở app, gỡ thiết bị này và đổi mật khẩu chính ngay."),
            ),
            (Letter::NewLogin { device, from }, false) => (
                "A new device logged in to Home Vault",
                format!("Device: {device}\nIP address: {from}\n\nIf this was not you, open the app, remove the device and change your master password now."),
            ),
            (Letter::PasswordChanged, true) => (
                "Mật khẩu chính của Home Vault đã đổi",
                "Các thiết bị khác đã bị đăng xuất.\n\nNếu không phải bạn đổi, hãy đặt lại mật khẩu bằng mã khôi phục và báo cho người quản lý máy chủ.".into(),
            ),
            (Letter::PasswordChanged, false) => (
                "Your Home Vault master password was changed",
                "Your other devices were logged out.\n\nIf you did not do this, reset the password with your recovery code and tell whoever runs the server.".into(),
            ),
            (Letter::RecoveryChanged, true) => (
                "Mã khôi phục của Home Vault đã đổi",
                "Mã khôi phục cũ không còn dùng được.\n\nNếu không phải bạn đổi, hãy đổi mật khẩu chính và tạo lại mã khôi phục ngay.".into(),
            ),
            (Letter::RecoveryChanged, false) => (
                "Your Home Vault recovery code was changed",
                "The old recovery code no longer works.\n\nIf you did not do this, change your master password and make a new recovery code now.".into(),
            ),
            (Letter::EmailChanged, true) => (
                "Địa chỉ email của Home Vault đã đổi",
                "Từ giờ Home Vault gửi mail tới địa chỉ mới.\n\nNếu không phải bạn đổi, hãy đổi mật khẩu chính và đặt lại địa chỉ email ngay.".into(),
            ),
            (Letter::EmailChanged, false) => (
                "Your Home Vault email address was changed",
                "Home Vault now sends mail to the new address.\n\nIf you did not do this, change your master password and set your email address again now.".into(),
            ),
            (Letter::NewAgent { agent }, true) => (
                "Có agent mới trong Home Vault",
                format!("Agent: {agent}\n\nAgent chỉ mở được những mục bạn chia sẻ. Nếu không phải bạn tạo, hãy mở app, dừng mọi agent và đổi mật khẩu chính."),
            ),
            (Letter::NewAgent { agent }, false) => (
                "A new agent was added to Home Vault",
                format!("Agent: {agent}\n\nIt can only open what you share with it. If you did not add it, open the app, stop all agents and change your master password."),
            ),
        };
        (subject, body)
    }
}

/// Where letters are dropped off. Sending happens in the background, so a slow
/// mail server neither holds up a request nor shows which accounts exist.
#[derive(Clone)]
pub struct Outbox(Option<mpsc::Sender<(String, Letter)>>);

impl Outbox {
    pub fn off() -> Self {
        Self(None)
    }

    pub fn new() -> (Self, mpsc::Receiver<(String, Letter)>) {
        let (sender, receiver) = mpsc::channel(WAITING);
        (Self(Some(sender)), receiver)
    }

    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    pub fn send(&self, to: String, letter: Letter) {
        if let Some(sender) = &self.0 {
            if sender.try_send((to, letter)).is_err() {
                eprintln!("error: too many letters are waiting, one was dropped");
            }
        }
    }
}

/// Must be called inside a Tokio runtime.
pub fn start_smtp(url: &str, from: &str, lang: &str) -> Result<Outbox, String> {
    let lang = match lang {
        "vi" => Lang::Vi,
        "en" => Lang::En,
        _ => return Err("HOME_VAULT_MAIL_LANG must be vi or en".into()),
    };
    let from: Mailbox = from
        .parse()
        .map_err(|_| "HOME_VAULT_MAIL_FROM is not a valid address")?;
    if !is_encrypted_or_local(url) {
        return Err(
            "HOME_VAULT_SMTP must start with smtps:// or end with ?tls=required, \
             because the mails carry codes"
                .into(),
        );
    }
    let smtp = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
        .map_err(|_| "HOME_VAULT_SMTP is not a valid address")?
        .timeout(Some(Duration::from_secs(30)))
        .build();

    let (outbox, mut letters) = Outbox::new();
    tokio::spawn(async move {
        while let Some((to, letter)) = letters.recv().await {
            let (subject, body) = letter.write(lang);
            let message = to.parse().ok().and_then(|to| {
                Message::builder()
                    .from(from.clone())
                    .to(Mailbox::new(None, to))
                    .subject(subject)
                    .header(ContentType::TEXT_PLAIN)
                    .body(body)
                    .ok()
            });
            let Some(message) = message else {
                eprintln!("error: a letter could not be written");
                continue;
            };
            // Its own task, so one letter that has to wait does not hold up
            // the codes behind it.
            tokio::spawn(deliver(smtp.clone(), message));
        }
    });
    Ok(outbox)
}

async fn deliver(smtp: AsyncSmtpTransport<Tokio1Executor>, message: Message) {
    for attempt in 1..=TRIES {
        match smtp.send(message.clone()).await {
            Ok(_) => return,
            Err(error) if error.is_permanent() || attempt == TRIES => {
                eprintln!("error: a letter was not sent: {error}");
                return;
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(5 * 4u64.pow(attempt - 1))).await,
        }
    }
}

fn is_encrypted_or_local(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("smtp://") else {
        return url.starts_with("smtps://");
    };
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let host = address.rsplit('@').next().unwrap_or_default();
    let host = host.split(['/', ':']).next().unwrap_or_default();
    query.split('&').any(|part| part == "tls=required") || matches!(host, "localhost" | "127.0.0.1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_over_the_network_must_be_encrypted() {
        for ok in [
            "smtps://u:p@mail.example.com",
            "smtp://u:p@mail.example.com:587?tls=required",
            "smtp://localhost:25",
            "smtp://u:p@127.0.0.1:1025",
        ] {
            assert!(is_encrypted_or_local(ok), "{ok}");
        }
        for bad in [
            "smtp://u:p@mail.example.com:587",
            "smtp://mail.example.com?tls=opportunistic",
            "smtp://localhost@mail.example.com",
            "http://localhost",
        ] {
            assert!(!is_encrypted_or_local(bad), "{bad}");
        }
    }

    /// A mail server that answers just enough to take one letter.
    #[tokio::test]
    async fn a_letter_reaches_the_mail_server() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let from = "Home Vault <vault@example.com>";
        let outbox = start_smtp(&format!("smtp://127.0.0.1:{port}"), from, "vi").unwrap();
        let code = "a-code".to_owned();
        outbox.send("cino@example.com".into(), Letter::Reset { code });

        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        write.write_all(b"220 test\r\n").await.unwrap();
        let (mut seen, mut in_data) = (String::new(), false);
        while let Some(line) = lines.next_line().await.unwrap() {
            let done = in_data && line == ".";
            seen += &line;
            seen += "\n";
            if in_data && !done {
                continue;
            }
            in_data = line == "DATA";
            let answer: &[u8] = if in_data {
                b"354 go\r\n"
            } else {
                b"250 ok\r\n"
            };
            write.write_all(answer).await.unwrap();
            if done {
                break;
            }
        }
        assert!(seen.contains("RCPT TO:<cino@example.com>"), "{seen}");
        assert!(
            seen.contains("From: \"Home Vault\" <vault@example.com>"),
            "{seen}"
        );
        let body = seen.split_once("\n\n").unwrap().1.replace("\n.\n", "");
        let body = match seen.contains("Content-Transfer-Encoding: base64") {
            true => String::from_utf8(
                data_encoding::BASE64_MIME
                    .decode(body.trim().replace('\n', "\r\n").as_bytes())
                    .unwrap(),
            )
            .unwrap(),
            false => body,
        };
        assert!(body.contains("a-code"), "{body}");
    }
}
