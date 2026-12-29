# Guide for the owner

[Tiếng Việt](owner.vi.md) · [Guide for agents](agent.md) · [README](../README.md)

The owner is you: you keep the vault, set the master password and decide which agent may use what. Everything in parts 1 to 6 works in the app, without a command line.

> Home Vault is at an early stage and nobody outside the project has checked its security. Try it with accounts that do not matter first.

## 1. Start

On Windows, get `HomeVault-Setup` from the [releases](https://github.com/iamcino/HomeVault/releases) and run it. It needs no administrator. It is not signed yet, so Windows may warn.

### Choose where the vault is

The first time, the app asks "Where is your vault?".

| You want | Choose |
| --- | --- |
| One computer and nothing else to install | "Use this computer" |
| Several computers and no server | "Use this computer", then turn on sync through Google Drive or OneDrive |
| Several devices, and you have a server of your own | "Use my own server" |
| A server, and only the browser | The extension, without the app |
| A server, and nothing to install, or a phone | Open the address of the server in a browser |

The [README](../README.md#chạy-máy-chủ) (in Vietnamese) says how to run the server. In short: `vault-server` prints an invite code the first time, listens on 127.0.0.1:8770 only, and needs a reverse proxy with HTTPS in front, with `HOME_VAULT_BEHIND_PROXY=1`.

In the browser the vault is opened on your device too, and it locks when you reload the page. Closing the tab logs you out, so the next login asks for the second step again. On a computer of your own, turn on "Remember this browser" when you log in: then only the master password is asked. EN and VI, and the button with the materials and light or dark, are at the top right of the login page and of the page "Account". But the page comes from the server: whoever takes over the server could change it and learn your master password as you type it. The extension and the app do not have this risk. `HOME_VAULT_WEB=0` turns the page off.

### Two things to keep

- **Master password:** at least 12 characters. Choose a long sentence that only you would think of. Nobody can get it back for you, not even whoever runs the server.
- **Recovery code:** shown once, when you make the vault. Write it down and keep it away from the computer. It is the only way back in when you forget the master password.

If you lose both, the vault is lost.

### Move in from another app

1. Export your passwords from the old app or browser to a CSV file. For Bitwarden, choose JSON without encryption.
2. In Home Vault, open Settings > "Import and export" > "Choose a file".
3. Look at the number of items and accept. What you already have is left out.
4. Delete the exported file, because anyone who opens it can read it.

Passkeys cannot be imported yet. Make them again on each website.

## 2. Every day

Each item is a house in your town. Type in the search line to go straight to an item, or click its house.

| Keys | What they do |
| --- | --- |
| `Ctrl+F` | Search |
| `Ctrl+N` | Add an item |
| `Ctrl+U` | Copy the user name of the open item |
| `Ctrl+T` | Copy the 2FA code of the open item |
| `Ctrl+L` | Lock the vault |
| `Esc` | Go back |

A copied secret leaves the clipboard after 30 seconds. The app locks after 15 minutes without use. Change that in Settings > "Security".

### What is in an item

A house shows only what the item has. Press "Add" for a note, a logo, a 2FA code, a hidden field, or to let an agent use it.

- **Password, user name, 2FA code:** each has its own buttons to show, copy and edit.
- **Links:** the websites of the item. The extension fills in only there, and agents send the password only to these addresses. One link a line.
- **Note:** agents that may use the item can read it. Keep no secrets here.
- **Hidden fields:** for a PIN or a secret answer. Agents cannot read them.
- **2FA recovery codes:** paste the whole block that the website gave you, and the app finds each code. "Copy and mark as used" crosses the code out, so you see how many are left. Agents cannot read them.

- **Old passwords:** when a password changes, the item keeps the old one, up to 10. Look there when a website did not take the new one. Agents cannot read them.

"Add an item" makes a login, a bank card or a note. After you create a strong password, choose its length and leave out what a website does not take: capitals, digits or symbols. The passwords that the extension makes on a website follow the same choice. "Easy to type" builds the password from syllables, such as `Kemo-tavi-dulo-7`, for Wi-Fi, a TV or a game console.

Bank cards: the extension shows the Home Vault button in the card number field of a payment page. Press it to choose a card. The list says which site the card goes to. It only works on `https` pages.

### The trash

A deleted item stays in the trash for 30 days, and agents lose it right away. To have it back, open Settings > "Trash" and press "Put back". In the extension the trash is on the page "Account". An item that is back is not shared with any agent.

### Streets

A street is a group that you name, such as Work, Home or Banks. Choose the street when you edit an item, and open one street from the menu on the left. In a narrow window, swipe or use the arrows below the town to go from street to street.

### The cabinet

With more than 120 items the town gets crowded, so the app shows a cabinet: one drawer for each item, in the order of their names. "Show the cabinet" and "Show the town" at the top of the menu on the left switch between the two, with any number of items. A drawer that is a little open has a weak or a stolen password. A lantern means that an agent may use the item.

### Classic

Classic is a plain look without the town. Choose it behind the button with the materials, in the app or in the browser. The items stand as icons in groups, and the item that you picked opens as a card beside them. A group is the same as a street: name one with "New group" at the bottom, choose it in the card of an item, or change its name with the pencil. The arrow keys go from item to item. A small "!" on an icon means a weak, stolen or reused password. Choose any material to have the town back.

### Fill in on websites

Install the extension as the [README](../README.md#dùng-extension) says, then choose:

- **With a server:** log in right in the extension.
- **Without one:** in the app, open Settings > "Browsers" > "Pair a browser" and paste the code into the extension. The app has to be running. To let it run after you close its window, turn on Settings > "The app on this computer" > "Stay when the window is closed".

On a login page, press the house in the field, or press `Ctrl+Shift+L`: with one account for the page it is filled in at once, with several you choose one with the arrow keys. You can set other keys on your browser's page for extension shortcuts. When Home Vault asks to save a login that you do not want to keep, press "Never here", and it does not ask on that website again. To turn that back on, press the Home Vault button in the toolbar, then "Ask again". When a site shows a QR code to turn on 2FA, press the Home Vault button in the toolbar and choose to scan it. When a site asks for a passkey, Home Vault opens a window to choose one.

### The vault in the browser

With a server, press the Home Vault button in the toolbar and choose "Open vault". It is the same town with the same streets, cabinet, recovery codes, hidden fields and duplicates as in the app. Drop a house on a street in the left menu to move it there.

What the app has in Settings is on the page "Account" here: change the master password, logged in devices, stay unlocked, find stolen passwords, import and export. In Chrome and Edge the logos come from what the browser has kept itself, so no website is asked. When an agent asks, the request appears at the top of this page, and the Home Vault button in the toolbar shows how many are waiting.

## 3. Keep the vault tidy and safe

- **Duplicates:** the line "Duplicates" appears next to the town when there are any. For each group you can merge, keep only one, keep them apart, or decide later. You can undo until you close this part.
- **Stolen passwords:** Settings > "Security". Off at first. The app sends only the first 5 characters of a hash to Have I Been Pwned, never a password.
- **Logos of websites:** Settings > "Security" > "Get the logos of websites". Off at first. The app asks the front page of each website itself and no other service, so those websites see your IP address. To choose one yourself, go into the house, press "Add", choose "Another logo" (in the extension: "Add" beside Logo) and paste a link to a PNG or SVG, for example from [selfh.st/icons](https://selfh.st/icons/). A logo that you chose is kept in the vault and syncs with it, and agents do not see it.
- **A door that is ajar** means that the password of that house is weak or was stolen. Go in, change it on the website and save the new one.
- **Passkey:** add it in the browser or the extension, on the Account page. Most of them open the vault without the master password.
- **Two-step login:** for accounts on a server. A new device also needs a 6-digit code, a passkey or a code by mail. Do not keep that code only in Home Vault, because you need it to get in.

### Your own computer and other devices

- **Stay open on this computer:** Settings > "Security". Windows only, off at first. You unlock once with the master password, and it does not ask again, also after a restart. Whoever can use your Windows account can then open the vault, so turn it on only on a computer of your own. "Lock" still locks, and the next time it asks for the password once.
- **Start with the computer:** Settings > "The app on this computer", after "Stay when the window is closed". The app then waits beside the clock.
- **Lock together with Windows:** Settings > "Security". Off at first. When you lock the computer (Win+L), the vault locks too.
- **Hide from screenshots:** Settings > "Security". Windows only. The window stays out of pictures, recordings and shared screens.
- **Change the master password:** Settings > "Account" > "Change it". The recovery code stays the same. Backups that you made before still open with the old password. With a server, your other devices are logged out.
- **A lost device:** with a server, Settings > "Logged in devices" > "Log out". What that device had already read cannot be taken back, so also change the passwords that matter.

### Backup

When the vault is on this computer, a broken computer means a lost vault. Use Settings > "Backup" > "Save to a file" and keep the file somewhere else. It opens only with the master password.

With a server, whoever runs it uses `vault-server backup FILE`. That copies the whole database to a new file, also while the server runs.

### When the server does not answer

The app keeps a sealed copy of your vault, which opens only with the master password. When the server is out of reach, the app shows that copy and says how old it is. You can look, copy and fill in, but not change anything until the server is back. The app asks again by itself. When you log a device out, its copy is deleted the next time that device reaches the server.

When two devices change the same item at about the same time, both changes stay. If both changed the same field, the last one counts, and an older password goes to "Old passwords".

### New versions

On Windows the installed app fetches a new version from GitHub and checks that the file is whole. An "Update" button with the version shows in the top row, on the locked screen and in the menu of the tray icon. One press is enough: if the file is not here yet, the button counts the percent and then installs by itself. The app closes for a moment, the installer adds a storey to your house, and the app opens again. If you are typing something, it waits until you are done. Your vault and settings stay. If something goes wrong, the app says why, the button turns into "Try the update again", and Settings also has "Get it by hand". What happened is in `%APPDATA%\home-vault\update.log`, which is sent to nobody. Elsewhere the button opens the page to download it. To hear nothing of new versions, turn that off in Settings > "About". After an update, start the AIs that use Home Vault again.

### Sync without a server

Settings > "Sync between computers" > "Connect". On the new computer, choose Google Drive or OneDrive on the first screen. Google and Microsoft cannot read the vault. Agents are not synced: each computer has its own.

## 4. Connect an AI

1. Open the Agents page. The app finds Claude Code, Claude Desktop, Google Antigravity, Codex and OpenCode on this computer.
2. Press "Connect" at the AI that you want, and type the master password.
3. Start that AI again.
4. Open an item in the vault and choose how the AI may use it.

Each AI has a name, an account and keys of its own, and sees only what you share. For another agent on this computer, press "Add agent" and put the value that the app gives you into the variable `HV_AGENT` of that agent only. For an AI in the cloud or on another machine, choose "Elsewhere". Part 7 has the details.

### Choose a level for each item

| Level | Meaning | Good for |
| --- | --- | --- |
| "No" | The agent does not know that the item exists | Banks, your main email |
| "Ask" | You approve each use | Work accounts, anything that can change data |
| "Auto" | It is used at once, without asking | Read-only API keys, test accounts |
| "Log in to websites on the agent's machine" | The password is sent to the agent's machine | Only when really needed, never banks or your main email |

Start with "Ask". Fewer items mean less risk, and make it easier for the agent to choose the right account.

## 5. When an agent asks

The app shows the agent, the item, what will be done and the reason that the agent gives. Choose how long: once, 30 minutes, 8 hours, 7 days, another time, or until taken back. Then type the master password to allow it.

The master password is always needed, also when the vault is open, so that other software on the computer cannot press the button for you.

With a server you can answer wherever your vault is: in the app, on the "Open vault" page of the extension, or with `hv approve`. It does not matter on which machine the agent runs. The server only passes on the sealed question and cannot read it.

### Answer from a phone

This needs a server with a domain and HTTPS, at an address that the phone can open.

1. In the app, open Settings > "Answer agents from your phone" > "Show QR code". In the extension it is on the page "Account" > "Phones". On a machine without a screen, use `hv phone add`.
2. Scan the code with the phone's camera, give the phone a name and press "Pair this phone". On an iPhone, add the page to the home screen first, because only pages there may send notifications.
3. Press "Turn on notifications". From then on the phone tells you when an agent needs you.

The phone only says yes or no. It holds no password and cannot open the vault. It does not ask for the master password either, so keep a screen lock on it. If you lose it, remove it where you paired it: what that phone allowed ends as well. A new passkey made by an agent can only be allowed on a computer.

Notifications go through the service of the browser's maker (Google, Apple, Mozilla). They learn when your phone was called, but not what for. Without notifications nothing goes through them, and you open the page yourself.

Your server sends the page that the phone shows. Whoever takes over the server could change that page to answer in your place, but only for items that you shared with an agent, and they cannot read the vault. If someone else runs your server, answer on a computer only.

Refuse when:

- you gave no task that needs this item,
- the reason is vague, or does not fit what will be done,
- it changes something and you only asked to look.

A request that changes something is asked for separately. If you allow it for longer than once, every change with that item is allowed for that time.

## 6. Take it back

- **One item of one agent:** open the page of the agent and press "Take back" at the item.
- **What is allowed for a time:** see "Allowed on this computer" on the Agents page.
- **The whole agent:** "Disconnect" for an AI that the app connected, or delete the agent.

This works within 15 seconds. It cannot undo what the agent has already read. When in doubt, change the password on the website itself.

## 7. Agents elsewhere

### Without a server: through your Google Drive

This works while your computer is off. The app puts one file for each agent into a folder of yours, and keeps it up to date. Only that agent can open its file. Google sees its name, its size and when it changed.

1. Install [Google Drive for computers](https://www.google.com/drive/download/) and log in. You need no key or project from Google.
2. On the Agents page press "Add agent", type a name, choose "Elsewhere" and then "Google Drive". Choose "My Drive", or a folder in it.
3. Open each item that the agent may use, and set it to "Auto". Items set to "Ask" are not in the file, because nobody could answer while your computer is off.
4. In the settings of the agent, connect it to your Google Drive. Then send it the message that the app wrote. The code in it works for 24 hours.

The agent needs a machine of its own to run `hv`, as Muse has. One that can only chat cannot open the file. It only looks and logs in: requests that change something need your yes, and so another way.

"Stop" under "Agents elsewhere" deletes the files. An agent stops using what it has after one day at most, but like anyone who saw a password it could have kept it. If you worry, change the password at the website. Any other folder that both of you can reach works too.

### Without a server: through Tailscale

Your vault stays on this computer, and so do the keys. The agent gets in only while the app runs, through your own [Tailscale](https://tailscale.com) network. Nothing is opened to the internet.

1. On the Agents page press "Add agent", type a name, choose "Elsewhere" and then "Tailscale".
2. The app looks for Tailscale. If it is not there, press "Get Tailscale", install it and log in. If Tailscale has no HTTPS yet, press "Allow HTTPS", once. The app goes on by itself.
3. In the settings of the agent, connect it to your Tailscale, and paste the token into its store for secrets as `HOME_VAULT_TOKEN`. Then send it the message that the app wrote.
4. Open an item and choose how the agent may use it.

"Agents elsewhere" on the Agents page shows whether the way in is open, and turns it off. Press "Keep running" there, so that the agent can work while the window is closed. When the computer is off or asleep, the agent has to wait.

### With a server: an agent with a machine of its own, such as Muse

This needs a server that the agent can reach over HTTPS. Your computer can be off.

1. In the browser, open your vault > "Agents", type a name and press "Add agent". In the app, also choose "Elsewhere".
2. Press "Copy the message" and send it to the agent. It says what Home Vault is, where the [guide](agent.md#on-your-own-machine) is and how to connect. Change the words as you like. The code in it works once, within one hour.
3. Open an item, press "Add" and let the agent use it. If it has to log in to a website by itself, also turn on logging in on the agent's machine. The item needs the link of that website.
4. The agent asks, and you answer in the browser or on your phone. Choose a longer time to be asked less often.

The keys of the agent are on its machine then. So "Ask" is a rule that it follows, not a wall: share only what this agent may know. Take an item back, or delete the agent, and it gets nothing new.

### Another machine of yours, same server

Get a setup code on the vault page of the extension ("Add agent"), or with `hv agent add NAME --elsewhere`. Then, on the other machine:

```sh
hv agent join --server https://vault.example.com
```

### The same as in the app, from the command line

Here the keys stay with you, and the agent only gets a token. The machine that runs the gateway has to be on. This uses `hv`, because that machine often has no screen.

```sh
hv agent add muse           # prints the token of this one agent
hv share GitHub muse        # the item needs its API link, such as https://api.github.com
hv gateway                  # keep it running, on a machine that is always on
tailscale serve --bg 8771   # an HTTPS address that only your Tailscale network sees
hv approve --watch          # answer requests
```

1. On the agent's platform, add the MCP server `https://<machine>.<tailnet>.ts.net/mcp`. Type the token on the platform's page for secrets, not into the chat.
2. Give the agent the text of `hv guide --gateway`, in your own words. For example: "I set up Home Vault to share a few accounts with you. Please read this guide and tell me if something in it worries you." Some agents refuse when all they get is a list of commands.
3. To approve less often, ask the agent to send one plan for the whole piece of work. You answer once, for as long as you like.

`hv plans` shows what is allowed now, and `hv plans --stop muse` ends it. `hv log` shows what agents used on this machine. `hv agent stop` logs all agents out at once.

API results and 2FA codes go into the agent's conversation, so its provider may keep them.

## 8. Limits to know

- Home Vault keeps passwords out of chats and logs. It cannot stop an agent that sets out to take the secret of an item it may use. Share only what you accept that this agent knows.
- An agent that runs under the same system account as you can read its own keys and skip the question, also for items set to "Ask".
- No password manager can protect an open vault on a computer with malware.

## 9. When something goes wrong

| What | What to do |
| --- | --- |
| Forgot the master password, vault on this computer | Use the recovery code on the unlock screen |
| Forgot the master password, with a server | "Forgot the password": you need the code sent by mail and the recovery code. If the server sends no mail, whoever runs it uses `vault-server reset NAME` |
| Lost the phone with the authenticator | Use one of the 10 backup codes. If none is left, whoever runs the server uses `vault-server no-second-step NAME` |
| You want to remove the app | Disconnect the AIs on the Agents page first, then remove it in the settings of Windows. The vault stays on the computer |
| Lost a computer, with a server | On another device, set a new master password with "Forgot the password". That logs out every old device. If a passkey for the vault was on it, delete that passkey on the Account page. If the vault was open, also change the passwords of important accounts |
| Lost a computer, vault on it | Open the vault from a backup file or from Drive on the new computer. If the vault was open, change the passwords of important accounts |
| An agent does something odd | Take its items back, look at `hv log`, then change the passwords it could use |
| The extension does not fill in | Check that the item has the link of this site, and that the app is running if the extension is paired with it |
| An agent cannot find an item | Share it, or check that it is not shared with another agent instead |
