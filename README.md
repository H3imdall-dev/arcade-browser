# Arcade Browser

**One browser for the everyday web and for the chains.** Dogecoin, Pepecoin, Litecoin, DigiByte, Bitcoin, Bellscoin,
ARCADE and more, read through the Arcade mesh, with your wallet built in.

![The Arcade Browser with its wallet open](docs/images/09-wallet-named.png)

- **Web2:** an ordinary, private browser: tabs, private tabs, favourites, history, downloads and a password manager.
- **Web3:** blocks, addresses, inscriptions, tokens, names, name sites (`doge/heimdall.doge`) and the App Store on
  every Arcade chain. You don't download a chain. The browser asks arcades on the mesh and checks what they send.
- **A wallet** on every chain from one set of 12 words, the same words and addresses as Arcade V1.
- **Your @name** on ARCADE: your identity on the mesh, your profile, followers and private messages.
- **Inscribe** files, names, tokens, dunes, websites and collections straight from the wallet: up to 10,000 files in
  one job, sent as blocks take them, with every file's id in one download (Jobs › Download ids) when it's done.
- **Games on chain:** they can ask your wallet to pay, sign, mint, trade and save. Each request is shown to you in full
  first, and nothing happens until you press the button.

> **Beta software.** Arcade Browser is new. Keep small amounts in it, write your 12 words down, and read every request
> before you approve it.

---

## Contents

1. [Download](#1-download)
2. [How it works: a mesh, not a server](#2-how-it-works-a-mesh-not-a-server)
3. [Getting started](#3-getting-started)
4. [Browsing: Web2 and Web3](#4-browsing-web2-and-web3)
5. [The wallet](#5-the-wallet)
6. [When a page asks your wallet for something](#6-when-a-page-asks-your-wallet-for-something)
7. [Local storage and the Web3 cache](#7-local-storage-and-the-web3-cache)
8. [The relay](#8-the-relay)
9. [Settings, one by one](#9-settings-one-by-one)
10. [Your data: where it's kept and who sees what](#10-your-data-where-its-kept-and-who-sees-what)
11. [For developers: the wallet calls](#11-for-developers-the-wallet-calls)
12. [Updates and signed releases](#12-updates-and-signed-releases)
13. [Building from source](#13-building-from-source)

---

## 1. Download

Every release is in [`releases/`](releases/), with `releases/latest.json` naming the newest one. Each release record is
signed twice by the release key (section 12). Check the file's SHA-256 against the record before installing.

The current release is **0.1.61**, for Windows, Linux (x64 and arm64) and Android.

| System | File | Notes |
|---|---|---|
| **Windows 10 / 11** (64-bit) | `releases/<version>/…windows-x64-setup.exe` | Installs for your user; no admin rights needed. Signed updates, installed when you say so |
| **Linux** (Debian, Ubuntu; x64) | `releases/<version>/…amd64.deb` | `sudo apt install ./arcade-browser_<version>_amd64.deb` |
| **Linux** (Debian, Ubuntu; arm64) | `releases/<version>/…arm64.deb` | `sudo apt install ./arcade-browser_<version>_arm64.deb` |
| **Android** 8 or newer | `releases/<version>/…android.apk` | Allow installs from this source once. Later versions install over it |
| macOS, iPhone, iPad | not yet | Coming once those builds are made and tested |

On Linux the browser tells you when a newer signed release is out and saves the `.deb` to Downloads for you to
install. On Windows it updates by itself (it can be turned off in Settings).

**Linux needs 3D drawing (OpenGL, GLX)** for video: on a display without it (a plain Xvfb, some remote desktops)
WebKitGTK 2.52 ends the whole browser when a page such as a YouTube video turns on its accelerated drawing. It's
WebKitGTK's fault, not the browser's. Software drawing is enough: with Xvfb, start it with `+extension GLX` and
install `libgl1-mesa-dri libglx-mesa0`.

A phone update keeps your wallet. **Don't uninstall first:** uninstalling an Android app deletes its data, including
the wallet on the phone. You'd need your 12 words to get it back.

---

## 2. How it works: a mesh, not a server

Most crypto wallets and explorers ask **one company's server** what's on the chain, and you take its word for it. Arcade
Browser has no server of its own.

- **Arcades** are computers running Arcade V1 (`@strawberry/arcade-v1` on Arcade Git), the full program. Each one keeps the chains it chooses,
  works out who holds which inscriptions, tokens and names, and shares that on the **Arcade mesh**. Anyone can run one,
  and they're paid in ARCADE for the data they hold and prove (sealed copies, checked by the ARCADE chain's audits).
- **The browser is a light client.** It keeps no chain itself. It links to arcades on the mesh and asks them, so it
  stays small enough for a phone.
- **Only arcades with a registered @name are used.** Their operator has an identity on ARCADE that anyone can look
  up. Unnamed arcades are never asked. An arcade the browser was only told of by other arcades is used once two other
  arcades confirm its @name is the one it signed with; new ones go to the back of the list, and only two are kept
  from any one network range.
- **Many arcades, not one source of truth.** The browser links to several arcades. When the main one can't answer,
  another one does. For anything that spends your coins, it asks more than one: the coins a payment, split or buy
  may use must be **agreed free by every arcade asked** (no inscription, token or dune on them). If only one arcade can
  answer, your small coins, where inscriptions sit, are left out. The sheet tells you how many arcades checked.
- **Checked, not trusted.** When an inscription has to be pieced together, the browser fetches the raw transactions
  and checks each against its txid, then reads the inscription from them itself. Before a payment, the coins it
  spends are compared across up to three arcades and their amounts checked against the transactions that made them,
  and the network fee is capped and shown, with the total, before anything is sent. Signatures are checked on this
  device. Updates are only installed when both release signatures check out (section 12).
- **Your keys never leave this device.** Transactions are built and signed here. Only the signed transaction goes out
  to the mesh, which passes it to the chain's network.

The dot beside the wallet button shows the link. **Green:** the Arcade on this computer. **Gold:** an arcade elsewhere.
**Grey, pulsing:** connecting. **Red:** none reachable; the browser keeps trying.

---

## 3. Getting started

### Step 1: your wallet is made for you

At first start the browser makes a new wallet and opens it in the sidebar. Its 12 words are hidden until you click.

![First start: the wallet made for you, words hidden](docs/images/01-first-start.png)

### Step 2: write the 12 words down

Click to show them, then write them **on paper, in order**. They are your wallet: anyone with them has your coins, and
without them a lost computer or phone means lost coins. Never type them into a website. Only this sidebar asks for
them. (The words below are BIP39's public test words. Never use them for a real wallet.)

![The 12 words shown](docs/images/02-twelve-words.png)

### Step 3: type four of them back, and pick a password

To be sure you wrote them down, the browser asks for four of them, then a password for this device. The words are
kept **encrypted** with that password (Argon2id, then XChaCha20-Poly1305). On Windows they're also sealed to your
Windows account, so a copied file is useless anywhere else. On Linux and macOS the wallet file and the browser's
folder are yours alone (0600 and 0700): other users of the computer can't read them.

![Typing four words back](docs/images/03-type-back.png)

Already use Arcade? Choose **Use my existing 12 words instead**. You get the same addresses and the same @name as in
Arcade V1, and your Arcade wallet isn't changed.

### Step 4: your addresses and balances

The wallet shows your address on every chain, all from the same 12 words. Balances are asked of the mesh (the ↻ by
each chain spins while it's checking) and then shown with the time they were checked.

![Balances being checked on the mesh](docs/images/04-balances-loading.png)

![Balances checked](docs/images/05-balances.png)

### Step 5: register your @name to open Web3

Arcades share what's on the chains with people who hold a **registered @name**, so Web3 opens once you have one.

1. Get your first ARCADE with the button, or send a little to your ARCADE address shown there (with its QR code).
2. Type the name you want and press **Check**.
3. Press **Claim this @name**. It costs only the network fee, a fraction of an ARCADE, and it's ready in a few
   minutes.

![Claiming an @name](docs/images/06-claim-name.png)

Already have an @name? Type it and press **I already own this name**. The browser proves it to the arcades by
signing with your wallet's key. Nothing is spent, and the key never leaves the browser.

Once it's proven, the wallet says **Proven on the mesh as @yourname**, and every arcade shows you by that name instead
of "New user".

---

## 4. Browsing: Web2 and Web3

Flip the **Web2 | Web3** switch on the toolbar.

**Web2** is the ordinary web. Plain `http://` addresses are upgraded to `https://`, searches go to DuckDuckGo (no
tracking), and private tabs (Ctrl+Shift+N) keep nothing once closed.

**Web3** turns the bar gold and adds a chain picker. Everything you type is looked up on that chain through the mesh.

| You type | It opens |
|---|---|
| `doge/name.doge`, `pep/site.pep` | that name's website, from that chain (the chain always comes first) |
| `@name` | an Arcade member's profile |
| `$tick` | a token on the chain picked |
| a number, such as `6500000` | that block |
| `#1000`, or an id ending `i0` | an inscription |
| 64 hex characters | a transaction |
| an address | its balance, NFTs, tokens, names and history |
| `web3://store`, `web3://inscribe` | the App Store, the Inscribe page |
| `arcade://welcome` | the built-in guide |

![The welcome guide](docs/images/07-welcome.png)

**Name sites, apps and inscriptions run sandboxed.** Each has its own opaque origin, and none is ever put inside the
browser's own pages. They can't read your files, your other tabs, Web2 cookies or the browser's settings. The ⓘ at the
top right of an on-chain page opens its details: who made it, when, and on which chain.

![An inscription in Web3](docs/images/08-web3-inscription.png)

### On a phone

The Android app is the same browser around the same engine: the same wallet and words, the same @name, the same Web3
pages and the same Web3 cache. What differs is the frame: the address bar is at the top, Back, Forward, Home, your
tabs and the menu are at the bottom, and the wallet opens full screen. There is no split view on a phone. The menu
has **Developer view** (console, elements, network, source and storage for the page in the tab).

<p><img src="docs/images/17-phone-welcome.png" width="260" alt="The welcome guide on a phone"> &nbsp;
<img src="docs/images/18-phone-wallet.png" width="260" alt="The wallet's chains on a phone"></p>

---

## 5. The wallet

Click **Wallet** (your @name once you have one) on the toolbar.

- **Chains:** each with its address and balance. ↻ checks one now; **Refresh** checks them all. Balances are checked
  again every few minutes (Settings › Wallet), even while the wallet is locked, by address only.
- **A chain's page:** your balance (and anything waiting to confirm), **Send**, **Receive** (address and QR) and
  **Split**. Below are your NFTs, tokens, dunes, names, Dogemaps and history.
- **Split (every chain you can send on):** tick one coin of your own (Legacy) address, or several to join them, then
  split them into 2 to 25 even coins, all back to your own address. Each coin is at least 1 DOGE on Dogecoin, and at
  least ten times the chain's dust elsewhere. Games use this so you can do several things at once (buy, open, mint) without
  waiting for change to come back. Coins holding an inscription, token or dune are never offered.
- **Profile, Followers, Messages:** your public card (name, about, link, picture, and the addresses people can pay,
  each signed by its own key), who you follow, and private messages sealed on your device so only the people they're
  for can read them. Profile and follows cost a little ARCADE, always shown first.
- **Locked:** the wallet locks itself after 15 minutes unused. Your password unlocks it. Lost the password? Forget the
  wallet and bring the 12 words again.

![Dogecoin: Send, Receive and Split](docs/images/11-split.png)

**Coins that carry an inscription are never spent by mistake.** Plain payments leave out every coin that any arcade
asked says holds an inscription, token or dune.

---

## 6. When a page asks your wallet for something

Websites, name sites, apps and games can **ask** your wallet: to connect, sign, pay, sign a PSBT, list or buy an item,
split coins, inscribe a save. A page can only ask. Every request opens a **sheet** in the sidebar showing exactly what
would happen, with **Cancel** and the action itself. Nothing is signed or sent until you press it.

### On-chain pages always get the red warning

A page inscribed on a chain is code anyone could have written. When one asks for anything that could move your coins
or inscriptions, the sheet starts with a **red warning**, and its button only wakes after 4 seconds, so you read
first.

![A game on chain asks to buy an item](docs/images/14-onchain-warning.png)

**Always check what an inscription asks your wallet to do:**

- **Who asks:** the name or inscription shown at the top, read from the tab itself, never from what the page says.
  A page's own words are shown as "not checked".
- **Where the coins go:** every receiver, every amount, the network fee and the **total from your wallet**.
- **What you'd sign:** for a PSBT, every coin it spends ("You sign" or "Not yours"), what each signature allows, and
  any inscription riding on a coin you'd sign.
- **What comes back:** for an item or a world, that it comes to **your own address** in the same transaction.

**If anything looks wrong, or you didn't expect the request, press Cancel.** Cancelling is always safe.

![Listing an item: the market fee to the game is shown](docs/images/15-list-with-fee.png)

![A split asked for by a game](docs/images/16-split-sheet.png)

### What is always refused

- Any request for your keys or your 12 words: there is no call for them.
- Requests from frames inside another page: only the page in the tab may ask (it holds a key of its own that frames
  never see).
- Signing Arcade's own proofs for a site (an @name's proof, an ARCADE ID signature, a wallet proof).
- PSBT signatures that would let anyone change the outputs (`NONE`), any hash type besides `ALL`,
  `ALL|ANYONECANPAY` and `SINGLE|ANYONECANPAY`, inputs that aren't this wallet's or aren't unspent, and inputs without
  their previous transaction (amounts that can't be checked).
- Auto-approve (letting small payments through without a sheet) for on-chain pages. Only Web2 websites can ask for
  it, and only for plain payments up to limits you set.
- On real chains, payment and mint **proposals** from on-chain pages built for Arcade V1's site kit (test chains only
  for now). A connected site can still ask for a payment, which you review in full.

Changed your mind about a site? **≡ › Connected sites** lists every site you've connected, with what it may do, and
disconnects any of them.

---

## 7. Local storage and the Web3 cache

### Local storage for games and sites

On-chain pages run in an opaque origin, where the browser engine gives them **no** `localStorage`. The browser gives
each one a shelf of its own instead. This is **on from the start**; you can turn it off under **Settings › Games and
sites on chain › Use local storage for games**:

- **Each site has its own shelf:** each name site, and each inscription opened by id. One page can't reach another's.
  What it saves is taken with a key only its own page was served.
- **Only what the page saves is kept** on its shelf, on this device: a pet, a high score, a setting.
- **Private tabs save nothing.**
- **See what is saved** lists each site's shelf and lets you clear it.

Games that want saves to follow the player to another device inscribe them on chain instead (`inscribe()`, shown on a
sheet each time). See HDPlay (`docs/HDPLAY.md` in Arcade V1, `@strawberry/arcade-v1` on Arcade Git) for the protocol games use.

### The Web3 cache

On-chain pages and files you open are kept on this device, so a page you open again shows at once instead of waiting
for the mesh:

- **Only what the mesh already gave and the browser checked is kept**: inscriptions (`/content/<id>`), name sites and
  their files. Balances, listings, explorer pages and wallet answers are always asked fresh.
- **An inscription never changes**, so a kept copy is simply used.
- **A name can point somewhere new**, so a name site is shown from the cache first and asked for again on the mesh in
  the background. If it has changed, **↻ Newer version** appears beside the address; press it to load the new one.
- **Size:** 50 MB at first. Choose 50 MB, 100 MB, 250 MB, 500 MB or 1 GB under **Settings › Web3 cache**, where
  **Empty the cache** clears it. When it's full, the pages used least recently go first.
- **Private tabs keep nothing** in the cache.
- It's kept as plain files in the browser's folder (`web3-cache`): anyone who can read your files can see which
  on-chain pages you opened.

---

## 8. The relay

**Settings › Relay** lets this browser pass other people's links to the mesh on, so the network gets faster and
reaches further as more people use it.

![Settings: Relay](docs/images/12-settings-relay.png)

- **Encrypted end to end:** what passes through is encrypted between the other browser and the arcade. This browser
  can't read it.
- **Only to named arcades:** it only passes links on to arcades with a registered @name.
- **Off until you say yes.** On a computer, once your wallet is saved and your @name claimed, the browser asks once
  whether you'd like to be a relay. Say yes and Windows asks to let Arcade Browser through its firewall (choose
  Allow), and you're asked whether the router port should be opened too (optional, below). Say no and it stays off.
  On a phone, turn it on in Settings; it relays on Wi-Fi only, unless you tick **I have unlimited mobile data**.
- **What others see:** while it's on, your internet address and the relay's port are listed to other browsers, so
  they can reach you. The browser only opens that port while the relay is on, and closes it when you turn it off.
- **Your router (UPnP):** with **Open the port on my router automatically** ticked (it isn't until you tick it or say yes), the browser asks your home router
  to forward its port (8471 to 8479, TCP) to this computer. It's forwarded for an hour at a time and renewed every 20
  minutes while relaying is on. It's removed as soon as you turn the relay or the box off. A router forgets it within
  the hour if the browser stops. The browser only talks to a router on your own network. The box tells you what
  happened:
  - the router opened the port;
  - no router answered (UPnP is off on it): forward the port by hand;
  - the router refused;
  - your provider shares one internet address between homes (carrier-grade NAT), which nothing at home can fix.

  If you already forwarded the port yourself, the browser leaves the router alone.
- **The arcade checks** that other browsers can reach yours before it's offered as a relay.
- **The table** shows questions relayed, browsers helped and data passed on, today and in all, and how often this
  browser used someone else's relay.

---

## 9. Settings, one by one

Open **≡ › Mesh & settings**.

![Mesh & settings](docs/images/13-settings-top.png)

| Setting | What it does |
|---|---|
| **Updates** | Your version, whether a newer **signed** release is out, Check now. On Windows a new signed release is downloaded and you're **asked before it's installed**; turn on **Update by itself** (off by default) to have it installed without asking once no inscription is going out, then reopen with your tabs. On a phone, Android asks you to install it. Linux saves the new `.deb` to Downloads |
| **Arcade mesh** | The arcade you're linked to, its version, how many answers it has given, the chains it keeps, and this browser's mesh id |
| **Default browser** | Makes links from other apps open here |
| **Run in background** | Keeps the browser running when you close the window, so long inscriptions finish. An icon by the clock shows the mesh and any job going out |
| **Arcade on this computer** | Off by default. On: the browser links to the Arcade V1 running on this computer first (127.0.0.1:8421), which is the most private way to browse |
| **Your arcades** | Arcades to try first (`host:port` or `wss://host/mesh`), one per line. They need a registered @name too |
| **Developer: one arcade only** | For testing a build of Arcade: links to that arcade and no other |
| **Look** | Themes from the App Store change the browser's colours, font, corners and icons. Go back to the browser's own look here |
| **Relay** | Section 8 |
| **At start** | Open the welcome guide when the browser starts |
| **Games and sites on chain** | Local storage for on-chain games and sites (section 7, on from the start), and See what is saved |
| **Web3 cache** | How much the cache keeps (50 MB to 1 GB), how much it holds now, and Empty the cache (section 7) |
| **Search engine (Web2)** | DuckDuckGo |
| **Privacy** | Clear history. Logins and cookies stay on this device; Web3 pages can't read Web2 cookies; private tabs keep nothing (not even in the Web3 cache); no telemetry |
| **Wallet** | How often balances are checked (also while locked) |
| **Password manager** | Website logins the browser kept for you, locked with your wallet. Never filled in by itself: on a login page a small **Log in with saved details** box shows the user name, and only your click on **OK** fills the form. Offered only on `https://` websites (and `localhost` / `127.0.0.1` exactly), never on on-chain pages or in private tabs |

---

## 10. Your data: where it's kept and who sees what

Everything is kept in the browser's own folder: on Windows, `%APPDATA%\com.arcade.browser`; on Linux,
`~/.local/share/com.arcade.browser`; on Android, the app's private storage.

| What | Kept as |
|---|---|
| Your 12 words | encrypted with your password (and on Windows, also sealed to your Windows account), never sent anywhere. A new wallet's words are kept in memory only until you've typed them back and chosen a password: nothing is written to disk before then (close the browser first and the next start makes new words) |
| Saved passwords | encrypted, unlocked with the wallet |
| Messages | sealed: only the people they're for can read them |
| Favourites, history, settings, connected sites, auto-approve limits | plain files in the folder (history isn't kept in private tabs) |
| `freeze.log` (computers) | only when turned on (Settings, "Developer: freeze log"; off by default), and only if the window stops answering or the browser stops by itself: the time, and the last steps by fixed names ("tab: making"). Never an address or anything typed, and never sent |
| Your @name's proof, the mesh identity of this browser | files in the folder (the mesh identity isn't your wallet key) |
| Game and site saves (unless turned off) | one file per site, in `saves` |
| Inscription jobs | in `jobs`, so a job carries on if the browser closes |
| Web2 cookies and logins | kept by the browser engine (WebView2 on Windows, WebKitGTK on Linux, Android's WebView) |
| On-chain sites and inscriptions you opened | plain files in `web3-cache`, up to the size you chose (50 MB at first). Not from private tabs |

**Who sees what:**

- **The arcade you're linked to** sees what you look up on the chains and the transactions you send. It never sees
  your keys, your words or your Web2 browsing. Run Arcade V1 on your own computer and turn on Arcade on this computer
  for the most privacy.
- **Other people on the mesh** see your @name (or "New user" and this browser's mesh id). They don't see your
  internet address, unless you turn the relay on (section 8): a relay's internet address and port are listed to other
  browsers so they can reach it.
- **No telemetry.** The browser doesn't report anything about you to anyone.

---

### Login with ARCADE ID (a computer only)

**Settings › Connect the node's wallet › Login with ARCADE ID** is for people who run Arcade V1 on the same computer.
The browser uses the **@name of your Arcade account without ever holding its 12 words**: it pairs with the Arcade app
the way a website does with ARCADE ID.

1. Press **Login with ARCADE ID**. The browser shows a code (`arcadesign://arcade-browser.localhost/…`) and a 6-digit
   number.
2. In the Arcade app, open **ARCADE ID**, paste the code, check the app shows the same number, and send.
3. The app then shows the one thing the browser asks it to sign: the proof that this browser uses your @name. Approve
   it there. Arcades accept the @name from this browser from then on.

The words stay in the Arcade app, and it asks you before it signs anything. What passes between the two is sealed
end to end (X25519, AES-256-GCM) through the Arcade on this computer. **Log out** forgets the pairing here; unpair it
in the Arcade app too. Payments, inscriptions and signatures for websites still use this browser's own wallet.

(Versions up to 0.1.61 had **Use my node's wallet**, which read the node's 12 words into the browser's memory. It is
gone; a `node-profile` folder it left is not opened again.)

## 11. For developers: the wallet calls

Every page open in Arcade Browser gets the wallet as **`window.arcade`**: Web2 websites as well as Web3 name sites,
apps and inscriptions. A call returns a promise, and a user who says no rejects it with code `4001`.

```js
const arcade = await new Promise((ok) => {
  if (window.arcade && window.arcade.isArcade) return ok(window.arcade);
  addEventListener('arcade#initialized', () => ok(window.arcade), { once: true });
  setTimeout(() => ok(window.arcade || null), 2500);   // not the Arcade Browser
});
const { address } = await arcade.doge.connect();                      // asks once per site
const { txid, fee } = await arcade.doge.sendTransaction({ to: 'D…', amount: '1.5' });   // a sheet every time
```

**[docs/CALLS.md](docs/CALLS.md)** lists every call in one place. **[docs/WALLET-API.md](docs/WALLET-API.md)** is the
full guide, with PSBTs, auto-approve, events and worked examples.

In short:

| Kind | Calls | Who can use them |
|---|---|---|
| **Connect and read** | `connect`, `getAddress`, `getBalance(s)`, `getHoldings`, `getChains`, `disconnect`, `on` | every page |
| **Sign and pay** (a sheet each time) | `signMessage`, `sendTransaction` / `sendPayment`, `signTransaction`, `broadcast`, `signPsbt`, `signPsbts` | every page |
| **Auto-approve** | `requestAutoApprove`, `getAutoApprove` | **Web2 websites only** |
| **Games on chain** (Arcade only) | `inscribe` (a save), `findSaves`, `getMaps`, `getCoins`, `splitCoin` | every page; mostly used by on-chain games |
| **HDPlay games and markets** (Arcade only) | reads: `getGame`, `getItems`, `getItem`, `getMap`, `getListings`, `getListing`, `getSales`, `getOpen`, `getOpened`, `getUnpaidFees`, `getMint`, `pickMint`; with a sheet: `signListing`, `buyListing`, `mintItem`, `sendInscription`, `payItemFee` | every page |
| **Arcade V1 site kit** | `{arcade: "propose"}` and `{arcade: "ask"}` messages, answered by the browser | on-chain pages |
| **Chain reads** | `read('explorer.map' / 'explorer.block' / 'explorer.inscription', args)` | every page |

The **Arcade-only** calls work because the browser reads the chains' indexes from the mesh: who holds which
inscription, which coins are free, which saves and items belong to whom. Pages built for them work in Arcade Browser
and in Arcade V1.

---

## 12. Updates and signed releases

Releases are published in this repository on **Arcade Git** (`@the_wizard/arcade-browser`), and the browser reads them
over the mesh, not from a web server.

- `releases/latest.json` and `releases/<version>/release.json` hold a **record**: name, version, the source commit it
  was built from, the previous release's id, the date, notes, and each file with its SHA-256 and size.
- The record is signed with **two keys**: an **ed25519** key (`sig`) and an **ML-DSA-65** post-quantum key (`pq_sig`),
  both over `"ARCADE browser release\0"` followed by the record's SHA-256 (hex). The browser needs **both** to check
  out. The public keys are in the source: `src-tauri/src/update.rs` (`RELEASE_KEY`) and
  `src-tauri/src/release_pq_key.hex`.
- The browser only takes a release **newer** than the one it runs, and checks each file's size and SHA-256 before
  opening it.
- The release tool is `src-tauri/examples/release.rs`. The private keys never go in this repository.
- To check a release yourself with the browser's own keys: in `src-tauri`, run
  `LATEST=../releases/latest.json REPO_DIR=.. cargo test --release --lib tool_output -- --ignored --nocapture`.

---

## 13. Building from source

See **[BUILDING.md](BUILDING.md)**. In short: the browser is [Tauri 2](https://tauri.app) (Rust, with the system's
web view) on Windows and Linux, and a Kotlin shell around the same Rust engine on Android. It builds against Arcade
V1's crates (`arcade-chain`, `arcade-wallet`, `arcade-mesh`, `arcade-ledger`, `arcade-msg`), checked out beside it as
`arcade-src/`. Release 0.1.61 was built against Arcade V1 commit `5d4eb096` (its main branch, 20 Dec 2026).

---

Made by @the_wizard for the Arcade mesh.
