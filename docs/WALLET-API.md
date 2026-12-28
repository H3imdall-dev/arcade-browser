# Arcade Browser wallet API, for websites and on-chain pages

Every page open in the Arcade Browser, on the PC or the phone, gets the Arcade wallet as `window.arcade`. That covers
web2 websites like dogefeed.app as well as web3 sites, games and mint pages inscribed on a chain.

A page can only **ask**. The private keys never leave the browser and a page never sees them. Connecting, signing and
paying each open a sheet in the browser's own side panel, and nothing happens until the user presses the button there.
The only exception is auto-approve: a web2 site can ask the user to let small payments through (part 8).

This document covers browser version 0.1.15 and later. Calls added since (games on chain, coin splits, HDPlay) are
listed in **[CALLS.md](CALLS.md)**, with every other call.

---

## Contents

1. [Finding the wallet](#1-finding-the-wallet)
2. [Chains](#2-chains)
3. [Calls per chain: `arcade.<chain>.…`](#3-calls-per-chain-arcadechain)
4. [The same calls with `{chain}`](#4-the-same-calls-with-chain)
5. [Answers and errors](#5-answers-and-errors)
6. [Payments](#6-payments)
7. [PSBTs](#7-psbts)
8. [Auto-approve (web2 only)](#8-auto-approve-web2-only)
9. [Events](#9-events)
10. [On-chain pages (web3)](#10-on-chain-pages-web3)
11. [Pages built for Arcade V1: propose and ask](#11-pages-built-for-arcade-v1-propose-and-ask)
12. [Full examples](#12-full-examples)
13. [What the user sees, and what is always refused](#13-what-the-user-sees-and-what-is-always-refused)
14. [Test checklist](#14-test-checklist)

---

## 1. Finding the wallet

```js
function arcadeReady() {
  return new Promise((resolve) => {
    if (window.arcade && window.arcade.isArcade) return resolve(window.arcade);
    window.addEventListener('arcade#initialized', () => resolve(window.arcade), { once: true });
    setTimeout(() => resolve(window.arcade || null), 2500);   // not the Arcade Browser
  });
}

const arcade = await arcadeReady();
if (!arcade) showMessage('Open this page in the Arcade Browser to use your Arcade wallet.');
```

| Field | Value |
|---|---|
| `arcade.isArcade` | `true`: show the Arcade name and icon |
| `arcade.version` | `"2"` |
| `arcade.chains` | every chain key the wallet has (table below) |

The wallet is only in the page itself, not in frames inside it. A frame from another site can't use the wallet of
the page around it.

---

## 2. Chains

Every call names its chain, so a page never has to guess which coin it is dealing with. There are two ways to name
it: per chain (`arcade.doge.getAddress()`) or with `{chain: "doge"}`.

The wallet has one account. It's the same 12 words as in Arcade, and each chain has its own address from those words.

| Key | Chain | Unit | Message words (signMessage) |
|---|---|---|---|
| `doge` | Dogecoin | DOGE | Dogecoin Signed Message |
| `pep` | Pepecoin | PEP | Pepecoin's |
| `ltc` | Litecoin | LTC | Litecoin Signed Message |
| `dgb` | DigiByte | DGB | DigiByte Signed Message |
| `btc` | Bitcoin | BTC | Bitcoin Signed Message |
| `bel` | Bellscoin | BEL | Pepecoin's |
| `lky` | Luckycoin | LKY | Pepecoin's |
| `jkc` | Junkcoin | JKC | Pepecoin's |
| `shic` | Shibacoin | SHIC | Pepecoin's |
| `wjk` | Wojakcoin | WJK | Pepecoin's |
| `kot` | Kotia | KOT | Pepecoin's |
| `flop` | Flopcoin | FLOP | Pepecoin's |
| `arc` | ARCADE | ARCADE | Pepecoin's (sending opens 1 January 2027) |
| `arctest` | ARCADE testnet | ARCADEt | Pepecoin's |
| `dogetest` | Dogecoin testnet | tDOGE | Dogecoin Signed Message |
| `peptest` | Pepecoin testnet | PEPtest | Pepecoin's |
| `ltctest` | Litecoin testnet | tLTC | Litecoin Signed Message |
| `dgbtest` | DigiByte testnet | tDGB | DigiByte Signed Message |
| `btctest` | Bitcoin testnet | tBTC | Bitcoin Signed Message |

Inscriptions, names, tokens and dunes (`getHoldings`) come from what the arcades on the mesh index for that chain.
Dogecoin has all of them, and other chains have some, so a chain with no index for something returns an empty list. Signatures use each chain's own key and the standard `signmessage` format (base64, 65-byte compact).

---

## 3. Calls per chain: `arcade.<chain>.…`

This is the way to use the wallet. `arcade.doge`, `arcade.pep`, `arcade.dgb`, … each have the same calls, with the chain
already named:

| Call | Asks the user? | Returns |
|---|---|---|
| `connect()` | once per site and chain | `{chain, address, tag}` (`tag`: the user's @name, or null) |
| `getAddress()` | **never** | the address, or `null` when the site isn't connected or the wallet is locked |
| `getBalance()` | no (connected) | `{chain, address, balance, amount, pending, unit}` |
| `getHoldings({limit})` | no (connected) | `{balance, amount, inscriptions, inscription_count, names, tokens, dunes, other_inscriptions}` |
| `signMessage(text)` | **every time** | the signature string (base64) |
| `sendTransaction({to, amount})` | **every time** (or auto-approve) | `{txid, fee}` |
| `sendTransaction({outputs: [...]})` | **every time** (or auto-approve) | `{txid, fee}` |
| `signTransaction({to, amount})` | **every time** | `{chain, hex, txid, fee}`: signed, not sent |
| `broadcast(hex)` | no (connected) | `{chain, txid}` |
| `signPsbt({psbtHex, signInputs, sighashTypes, autoFinalized})` | **every time** | `{signedPsbtHex, signedPsbtBase64, txHex?}` |
| `signPsbts({psbts: [...]})` | **once for all of them** | `{signedPsbts: [...]}` |
| `requestAutoApprove({each, day})` | yes | `{on, chain, each, day, left}` (web2 only) |
| `getAutoApprove()` | no | `{on, chain, each?, day?, left?}` |
| `inscribe({contentType, data, encoding?, meta?})` | **every time** | `{inscriptionId, commitTxid, revealTxid, owner, size, feeKoinu, status}`: a game save to the player's own wallet (part 10, "Saving a game on chain") |

| `getMaps({page, per, search})` | no (connected) | `{address, total, page, per, complete, items: [{claim, n, id, number}]}`: the Dogemaps held (below) |
| `findSaves({p, since, map?, page, per, random?})` | no (any page) | `{total, complete, items: [{map, n, owner, owner_tag, save_id, rev, height, time}]}` (below) |
| `read(cmd, args)` | no (any page) | what the arcade answers to `explorer.map {claim}`, `explorer.block {id, offset?, n?}` or `explorer.inscription {id}` |

**Game reads** (`getMaps`, `findSaves`, `read`) never show a sheet and never spend. They are read over the mesh in the
background and kept in memory only.
- `getMaps`: claims held by the wallet's address now, valid and the first for their number (Arcade's maps index rules),
  namespace `dogemap`. Ordered by block number `n`, lowest first. `per` 1 to 100 (20). `search`: digits; claims whose number
  **starts with** them. `complete: false` while the wallet is still being read (what is found so far is in `items`); ask
  again every few seconds. The wallet is looked at again at most once a minute.
- `findSaves`: inscriptions `application/json` only (a `text/plain` save is never one), at most 102,400 bytes, `{"p": <p>, "op": "save", "map":
  "<n>.dogemap", "rev"}`, from block `since` (required) to now. One item per map: of its saves **made by** the holder of the
  map's claim now (the address the save was inscribed to: the first coin of its last transaction) and still held by them, the
  highest `rev`, then the newest. So a map sold starts afresh for its new holder. Each item has `maker` (= `owner`). The height
  the claim moved to its holder is not checked: a holder who sells and buys a map back gets their old build back. Newest save
  first. `random: true`: one item. `complete: false` until the first read down to `since` is done; later calls read only newer
  inscriptions (at most every 30 s).
- `read`: those three commands only, with only those arguments. Blocks are kept in memory (they never change).

`balance` is in the smallest unit (koinu, satoshis). `amount` is the same number in coins, as text.

Amounts the page **sends** are always in coins as text: `"1.5"` means 1.5 DOGE. Numbers like `1.5` are taken too.

### Examples, Dogecoin

```js
// Restoring a session on page load: no pop-up, ever.
const address = await arcade.doge.getAddress();          // "D8x…" or null
if (!address) showConnectButton();

// The Connect button.
const { address, tag } = await arcade.doge.connect();    // the user sees "dogefeed.app wants to connect"

// Log in: sign the site's challenge (any time, not only while connecting).
const signature = await arcade.doge.signMessage(
  'Log in to DogeFeed\nnonce: 7f3a91c2\nissued: 2026-12-18T10:00:00Z'
);
// Check it on the server with Dogecoin Core's verifymessage (address, signature, message).

// A tip.
const { txid } = await arcade.doge.sendTransaction({ to: 'DH5yaieqoZN36fDVciNyRueRGvGLR3mr7L', amount: '10' });

// A split payment in one transaction.
await arcade.doge.sendTransaction({ outputs: [
  { address: 'DH5yaieqoZN36fDVciNyRueRGvGLR3mr7L', amount: '9' },
  { address: 'DFfG4T1xqjPFh6rNc3wdJhjp4BTTw8rsDN', amount: '1' },
]});

// What the wallet holds.
const h = await arcade.doge.getHoldings({ limit: 200 });
// h.inscriptions: [{id, number, type, size, height, location}]   location: "txid:vout:offset"
// h.names, h.tokens (DRC-20), h.dunes: as the arcade's address page lists them
```

### The same on other chains

```js
await arcade.pep.connect();
await arcade.pep.sendTransaction({ to: 'P…', amount: '250' });          // 250 PEP

await arcade.dgb.connect();
const sig = await arcade.dgb.signMessage('hello');                       // DigiByte's message words

await arcade.ltc.getBalance();                                           // {amount: "0.12", unit: "LTC", …}

await arcade.dgbtest.connect();                                          // test coins, for trying things out
await arcade.dgbtest.sendTransaction({ to: 'dgbt1…', amount: '0.5' });
```

### Several chains at once

```js
await arcade.doge.connect();
await arcade.pep.connect();
const all = await arcade.getBalances(['doge', 'pep', 'ltc']);
// {doge: {amount: "120.5", unit: "DOGE", …},
//  pep:  {amount: "9000", unit: "PEP", …},
//  ltc:  {error: "connect first (arcade.connect({chain: \"ltc\"}))"}}

const everything = await arcade.getBalances();   // every chain this site is connected to
```

---

## 4. The same calls with `{chain}`

These are the older form and still work. The chain is in the options; when a call leaves it out, the wallet uses the
first chain the site connected, otherwise Dogecoin.

```js
await arcade.connect({ chain: 'doge' });                    // or arcade.connect('doge')
await arcade.getAddress({ chain: 'doge' });                 // {chain, address}; an error if not connected
await arcade.getBalance('pep');
await arcade.getHoldings({ chain: 'doge', limit: 50 });
await arcade.signMessage('text', { chain: 'doge' });        // {chain, address, signature}
await arcade.sendTransaction({ chain: 'doge', to: 'D…', amount: '1' });
await arcade.signTransaction({ chain: 'doge', to: 'D…', amount: '1' });
await arcade.broadcast({ chain: 'doge', hex: '0100…' });
await arcade.signPsbt({ chain: 'doge', psbtHex: '70736274ff…', signInputs: [0], sighashTypes: [1] });
await arcade.signPsbts({ chain: 'doge', psbts: [ … ] });
await arcade.getChains();                                   // {connected: ["doge"], all: [{chain, name, unit, test}]}
await arcade.disconnect();                                  // this site forgets its connection (every chain)
```

`arcade.<chain>.getAddress()` returns the address or null and never asks. `arcade.getAddress({chain})` returns
`{chain, address}`, and fails with an error when the site isn't connected.

---

## 5. Answers and errors

Every call returns a Promise. A refusal rejects with an `Error` whose `.code` says why:

| `code` | Meaning |
|---|---|
| `4001` | The user pressed Cancel or closed the tab |
| `4100` | This page or frame may not use the wallet |
| `4000` | Anything else, no answer within 5 minutes included; `message` says what, in words the user can read |

```js
try {
  await arcade.doge.sendTransaction({ to, amount: '5' });
} catch (e) {
  if (e.code === 4001) return;            // they said no: nothing to show
  toast(e.message);                       // e.g. "connect first …", "not enough DOGE …"
}
```

A page can have at most two questions waiting on the user at once. The wallet locks itself after 15 minutes unused;
a call that needs it then asks the user for the wallet password first.

---

## 6. Payments

- `{to, amount}`: one payment. `to` is an address of that chain.
- `{outputs: [{to | address, amount} | {data: "hex"}]}`: 1 to 50 outputs. `data` is up to 80 bytes put on chain
  (OP_RETURN), and the sheet shows it as text.
- The wallet picks the coins, adds the fee and sends the change back to the user. **Coins carrying an inscription,
  token or dune are never spent by a payment.**
- The sheet shows every receiver in full, every amount, the network fee and the total.
- `signTransaction` is the same, but the signed transaction goes back to the site instead of being sent. The sheet says so.

---

## 7. PSBTs

For marketplaces, swaps, D:// posts and anything else the site builds itself. The wallet signs only **its own coins**
in the PSBT. It never broadcasts: the site sends the result itself.

### What a site sends

```js
const r = await arcade.doge.signPsbt({
  psbtHex: '70736274ff01…',      // or psbtBase64 / psbt (hex or base64)
  signInputs: [0, 2],            // which inputs to sign
  sighashTypes: [1, 1],          // one per input in signInputs (or one number for all)
  autoFinalized: true,           // default true: ALL inputs get their final scriptSig
  label: 'Buy Doge Punk #77',    // shown as "the site calls it (not checked)"
});
// r.signedPsbtHex, r.signedPsbtBase64, and r.txHex when every input ends up final
```

Other shapes it reads too (UniSat and Arcade V1):

```js
{ psbtHex, toSignInputs: [{ index: 0, sighashTypes: [131] }] }
{ psbt,    inputToSign:  [{ inputIndex: 0, sighashType: 1 }], finalize: false }
{ psbtHex }   // nothing named: every input that is this wallet's coin, with the hash type the PSBT names (ALL if none)
```

### Hash types

| Hash type | Use | Left |
|---|---|---|
| `0x01` ALL | buys, payments, anything final | finalized (unless `autoFinalized: false`) |
| `0x81` ALL\|ANYONECANPAY | bids: this coin pays these outputs, others may add coins | partly signed |
| `0x83` SINGLE\|ANYONECANPAY | **listings**: the coin goes to whoever completes the transaction, provided the output at the same index pays the price | **never finalized** |
| `0x02`, `0x82`, `0x03`, anything else | | **always refused** |

### Rules every PSBT must meet

- Each input to sign carries its whole previous transaction (`non_witness_utxo`), and that transaction must hash to
  the input's txid. That way the amounts the user sees are the real ones, not what the site claims.
- Each input to sign is a P2PKH coin of this wallet's address on that chain **and unspent as the arcade sees it**.
  Otherwise the call fails and nothing is signed.
- If the PSBT names a hash type for an input (`PSBT_IN_SIGHASH_TYPE`), the request must ask for the same one.
- A `0x83` input must have an output at its own index (otherwise the signature would allow any transaction).
- One more kind of input can be signed: an **inscription reveal** (D:// style). That is a P2SH coin whose redeem
  script (given in the PSBT) is an inscription envelope ending in this wallet's P2PKH. It is signed ALL only and left
  as a partial signature, for the site to build the scriptSig.

### Listing an inscription (0x83)

```js
// Input 0: the coin holding the inscription. Output 0: the price, to the seller (this wallet).
const { signedPsbtHex } = await arcade.doge.signPsbt({
  psbtHex: listingPsbt, signInputs: [0], sighashTypes: [0x83], label: 'List Sword of Much Wow #12 for 50 DOGE',
});
// Store signedPsbtHex; a buyer later adds their inputs and outputs and completes it.
```

The sheet says: **"You list: input 0 for 50 DOGE to you."** It names the inscription riding on that coin and warns
that the listing stays valid until the coin is spent.

### Buying (0x01)

```js
const r = await arcade.doge.signPsbt({ psbtHex: buyPsbt, signInputs: [1, 2], sighashTypes: [1, 1] });
await fetch('/api/broadcast', { method: 'POST', body: r.txHex || r.signedPsbtHex });
```

The sheet shows the seller's input as "Not yours" and the buyer's coins as "You sign", then every output and the
fee, and sums it up as **"55.2 DOGE leave your wallet …"**.

### Several at once (one sheet, one yes)

```js
const r = await arcade.doge.signPsbts({ psbts: [
  { psbtHex: list1, signInputs: [0], sighashTypes: [0x83], label: 'List #1 for 10 DOGE' },
  { psbtHex: list2, signInputs: [0], sighashTypes: [0x83], label: 'List #2 for 12 DOGE' },
]});
// r.signedPsbts: [{signedPsbtHex, signedPsbtBase64}, …], in the same order
```

Up to 500 PSBTs, all on one chain (above 20 the sheet asks the user if they are sure). If any one breaks a rule, nothing is signed.

---

## 8. Auto-approve (web2 only)

Tips and likes can feel instant: the site asks once, and the user picks yes or no. It's off in the whole browser until the
user ticks **Websites may ask to take small payments** (Connected sites); until then `requestAutoApprove` is refused and
every payment is asked.

```js
const s = await arcade.doge.getAutoApprove();       // {on: false, chain: "doge"}
if (!s.on) {
  await arcade.doge.requestAutoApprove({ each: '5', day: '50' });
  // the sheet: "dogefeed.app asks to take payments without asking you": up to 5 DOGE each, 50 DOGE in any 24 hours
}
await arcade.doge.sendTransaction({ to: author, amount: '1' });   // under the limit: no sheet, just a note
```

- `each` is the most per payment, fee included. `day` is the most in any 24 hours (default 10 × `each`).
- It covers **only** `sendTransaction` and plain payments to addresses: never `signMessage`, `signTransaction`,
  `signPsbt`, data outputs, or anything over the limits. Those still get a sheet.
- **On-chain pages can never have it.**
- The user can turn it off any time: per site and chain in **Connected sites → Turn off**, or for every site with the
  switch at the top of Connected sites. Disconnecting a site turns it off too.
- Every auto-approved payment shows a note at the bottom of the window: "dogefeed.app paid 1.01 DOGE by itself
  (auto-approve)".
- If the wallet is locked, the full payment sheet comes up with the password box: auto-approve only works while the
  wallet is open.

---

## 9. Events

```js
arcade.on('disconnect', () => logOut());     // the user disconnected this site in Connected sites
arcade.on('locked', () => showLocked());     // the user locked the wallet
```

There is no `accountsChanged`: the wallet has one account, so the address on a chain never changes.

---

## 10. On-chain pages (web3)

Sites, games, mint pages and apps inscribed on a chain get the same `window.arcade`, with everything in parts 3 to 7.
A game can read the player's balances and items and sell items with a payment or a PSBT.

What is different for them:

- Each on-chain site is its own: connecting `shop.doge` doesn't connect `game.doge`. A bare inscription
  (`/content/<id>`) counts as its own site too.
- **Every sheet from an on-chain page has a red warning on top:** "This page is code on the blockchain. Anyone can
  write one. Signing or paying what it asks could hand over your coins or inscriptions. Read everything below before
  you say yes."
- Its button stays as "Read it first…" for 4 seconds, so the user reads first (and no click aimed at the game lands
  on it). For web2 sites the wait is 2.5 seconds for PSBTs and under a second for the rest.
- No auto-approve.

### A game shop, all on chain

```html
<button id="buy">Buy a Sword (25 DOGE)</button>
<p id="said"></p>
<script>
const SHOP = 'DShopAddressOfTheGameMaker1111111';
document.getElementById('buy').onclick = async () => {
  const said = document.getElementById('said');
  try {
    if (!(await arcade.doge.getAddress())) await arcade.doge.connect();
    const { txid } = await arcade.doge.sendTransaction({ to: SHOP, amount: '25', label: 'Sword' });
    said.textContent = 'Bought! ' + txid;
  } catch (e) {
    said.textContent = e.code === 4001 ? 'Maybe next time.' : e.message;
  }
};
</script>
```

### Rewards: what the player holds

```js
await arcade.doge.connect();
const h = await arcade.doge.getHoldings({ limit: 500 });
const hasBadge = h.inscriptions.some((i) => i.id === 'abc…i0');
const tokens = h.tokens;      // DRC-20 balances, as the arcade lists them
```

### Trading an item with a PSBT

```js
// The game's own code (or its server) builds the PSBT; the wallet signs the player's coins only.
const r = await arcade.doge.signPsbt({ psbtHex, signInputs: [0], sighashTypes: [0x83], label: 'Sell Shield #4 for 15 DOGE' });
```

The PSBT sheet names every inscription riding on the coins being signed.

### Saving a game on chain: `inscribe()`

A game can inscribe a small save to the player's own wallet, on the Doginals chains (Dogecoin, Pepecoin, DigiByte and
the like, and their testnets). The player sees a sheet every time: what is saved, its size, the fee and the total.

```js
const r = await arcade.doge.inscribe({
  contentType: 'application/json',
  data: JSON.stringify({ p: 'dogecraft', op: 'save', v: 1, map: '6505258.dogemap', d: '…' }),
  meta: { title: 'DogeCraft save · 6505258.dogemap' },
});
// r.inscriptionId: find it later with getHoldings() or /r/explorer/held
```

The rules (anything else is refused with `4000` and the reason):

- To the player's own wallet only: `to` is refused.
- `application/json` or `text/plain` only, UTF-8, 1 to 8,192 bytes (`encoding: 'base64'` for bytes).
- JSON (and plain text that is JSON) needs the game's own protocol in `p`, 2 to 32 letters, digits, `-` or `_`. It may not
  be a protocol other programs read (DRC-20 and other `-20` tokens, names, Dogemaps and other `…map`, launches and mints,
  collections, Dunes, DogeFeed, the ARCADE ledger, sites, profiles…), and `op` may not be `deploy`, `mint`, `transfer`,
  `claim`, `register`, `list`, `buy`, `send` or `burn`.
- Plain text may not be one word with a dot (how names and Dogemaps are claimed) or start with `D://`.
- The page doesn't choose the fee: the arcades' fee rate is used, and a save whose fee would pass 5 coins is refused.
- Only clean coins pay for it: coins carrying inscriptions, tokens or Dogemaps are never spent.
- One sheet at a time, and 5 seconds after each before the next. No auto-approve.
- The site must be connected, and the player needs a registered Arcade @name.
- **HDPlay ops** (`"p": "hdplay"`: a player's `save`, `open` or `list`, docs/HDPLAY.md in Arcade V1) may be bigger
  (a save up to 512 KB, an open 1,024 bytes, a list 4,096). **The browser signs them for the game** (from 0.1.60): it
  signs the op's text with the key that signs the reveal and puts `,"sig":"…"}` last, as the arcades' HDPlay index
  wants. Send `JSON.stringify(op)` with no `sig`, and leave about 100 bytes of room for it (an open at most 927 bytes, a
  list 3,999). An op that already has a `sig` is inscribed as it is. Each signed op is read once, so put a changing
  field (`ts` or `nonce`) in any op the game may send twice. The Inscribe tab signs HDPlay ops the same way, the
  creator's included (deploy, series, update…).

### Saving a game in the browser

Games on chain can save in the browser too (local storage), as long as the user has "Use local storage for games"
switched on. See WEB3-SITES "Saving" in Arcade V1.

---

## 11. Pages built for Arcade V1: propose and ask

Pages made with Arcade V1's site kit use `propose.js` (from the chain) and the builder library, and talk to the window
around them with `postMessage`. The Arcade Browser answers them the same way, so **the same page works in both**:

```html
<script src="/content/756f360eebc9360e34337266f62682c926b9831606fdaa65735ebc73d26590bdi0" defer></script>

<!-- No script of your own: -->
<button data-propose="mint" data-chain="dgbtest" data-launch="<launch id>" data-label="A Digi" data-out="said">Mint</button>
<button data-propose="pay" data-chain="dogetest" data-to="n…" data-amount="2.5" data-label="Entry fee" data-out="said">Pay</button>
<p id="said"></p>

<!-- Or from code: -->
<script>
arcadePropose.pay({ chain: 'dogetest', to: 'n…', amount: '2.5', label: 'Entry fee' })
  .then((r) => console.log('sent', r.txid))
  .catch((e) => console.log(e.message));          // "declined", or why not
</script>
```

| Message | Does | In the Arcade Browser |
|---|---|---|
| `{arcade: "propose", kind: "pay", chain, to, amount}` | a payment | the payment sheet (with the red on-chain warning); no connect needed first |
| `{arcade: "propose", kind: "mint", chain, launch}` | one item of a launch | checks the launch on the mesh (sold out, open, per address), then the inscribe sheet; the item is inscribed to the user's wallet |
| `{arcade: "ask", op: "resolve", name}` | a name's site | `{site: {name, chain, holder, kind, page, deploy}}` |
| `{arcade: "ask", op: "latest", name}` | its newest deploy | `{id, deploys: [{id, height}]}` |
| `{arcade: "ask", op: "feed", chain, type?, limit?, cursor?}` | the chain's D:// feed | `{feed}` |
| `{arcade: "ask", op: "thread", chain, id}` | a post and its replies | `{feed}` |
| `{arcade: "ask", op: "collection", chain, id}` | a collection | `{collection}` |
| `{arcade: "ask", op: "connect", chain}` | the wallet's address | the connect sheet, then `{address, chain}` |

Limits, the same as Arcade V1's:

- **Proposals (pay, mint) work on test chains only for now** (`arctest`, `dogetest`, `peptest`, `ltctest`, `dgbtest`,
  `btctest`). On a chain with real coins, use `arcade.<chain>.sendTransaction` instead: it needs the user to connect
  first and is reviewed in full.
- **A launch with a price is minted with its price.** The mint's last reveal pays the item to the user and the price to
  the launch's payee, as the launch counts it. The browser reads the price and payee from the launch inscription
  itself, not only from the arcade that answered, and the sheet shows both before anything is sent. On Litecoin and
  Bitcoin (Taproot inscriptions) a priced mint isn't built yet, as in Arcade V1; there the page gets the reason as its
  error.
- Minting needs the user to have a registered @name, as all inscribing does.

---

## 12. Full examples

### DogeFeed (web2): log in, tip, list, buy

```js
const arcade = await arcadeReady();
const doge = arcade.doge;

// On load: restore without a pop-up.
let me = await doge.getAddress();

async function connect() {
  me = (await doge.connect()).address;
  const challenge = await (await fetch('/api/challenge?address=' + me)).text();
  const signature = await doge.signMessage(challenge);
  await fetch('/api/login', { method: 'POST', body: JSON.stringify({ address: me, signature }) });
}

async function tip(author, amount) {
  const { txid } = await doge.sendTransaction({ to: author, amount: String(amount) });
  return txid;
}

async function list(psbtHex) {
  const r = await doge.signPsbt({ psbtHex, signInputs: [0], sighashTypes: [0x83], autoFinalized: false });
  return r.signedPsbtHex;                     // partly signed, for a buyer to complete
}

async function buy(psbtHex, mine) {
  const r = await doge.signPsbt({ psbtHex, signInputs: mine, sighashTypes: mine.map(() => 1) });
  await fetch('/api/broadcast', { method: 'POST', body: r.txHex });
}

async function likesWithoutPopups() {
  const s = await doge.getAutoApprove();
  if (!s.on) await doge.requestAutoApprove({ each: '5', day: '50' });
}

arcade.on('disconnect', () => { me = null; showLoggedOut(); });
```

### A multi-chain dashboard

```js
for (const k of ['doge', 'pep', 'dgb']) {
  if (!(await arcade[k].getAddress())) await arcade[k].connect();
}
const b = await arcade.getBalances(['doge', 'pep', 'dgb']);
for (const [k, v] of Object.entries(b)) row(k, v.error ? v.error : `${v.amount} ${v.unit}`);
```

### A mint page (on chain, V1 site kit)

Like the Digi example (`digi.dgb`, DigiByte testnet). With a free launch, the button mints in both Arcade V1 and the
browser:

```html
<script src="/content/756f360eebc9360e34337266f62682c926b9831606fdaa65735ebc73d26590bdi0" defer></script>
<button class="btn" data-propose="mint" data-chain="dgbtest" data-launch="<launch id>" data-label="A Digi" data-out="mint-said">Mint a Digi</button>
<p id="mint-said" aria-live="polite"></p>
```

---

## 13. What the user sees, and what is always refused

What every sheet shows:

- **Who asks**: the site's address (`dogefeed.app`), or for on-chain pages the name (`shop.doge (a site on the
  chain)`) or "an inscription (abc…)". The page's own words (`label`) are shown as "not checked".
- **Connect**: which chain's address the site will see.
- **Sign a message**: the whole text, word for word.
- **Pay**: every receiver in full, every amount, the network fee, the total.
- **PSBT**: one line summing it up ("You list: input 0 for 50 DOGE to you." / "55.2 DOGE leave your wallet").
  Then every coin it spends, marked "You sign" or "Not yours", with what each signature allows in words and every
  inscription riding on a coin being signed. Then every output, with "To you" marked, and the fee.
- **On-chain pages**: the red warning on top, and a button that wakes after 4 seconds.

What is always refused:

- NONE signatures (`0x02`, `0x82`) and any hash type besides `0x01`, `0x81` and `0x83`.
- Signing a coin that isn't this wallet's, or that the arcade doesn't list as unspent.
- PSBT inputs that don't carry their previous transaction (amounts that can't be checked).
- A SINGLE signature with no output at its index.
- Pages in frames inside another page, and any page asking for keys or the 12 words. There is no call for those.
- Auto-approve for on-chain pages, and for anything other than plain payments.

---

## 14. Test checklist

- [ ] `window.arcade` and the `arcade#initialized` event; `arcade.isArcade === true`
- [ ] `arcade.doge.connect()` / `arcade.doge.getAddress()` (null before connecting, no pop-up) / `arcade.disconnect()`
- [ ] `arcade.doge.signMessage(text)` on its own, any time; verify with Core's `verifymessage`
- [ ] `arcade.doge.sendTransaction({to, amount})` returns `{txid}`
- [ ] `sendTransaction({outputs: [...]})` to two receivers
- [ ] `signPsbt` with `0x01` (finalized, `txHex` back) and with `0x83` (left partly signed)
- [ ] `signPsbts` with two listings: one sheet, one yes
- [ ] a NONE (`0x82`) request is refused
- [ ] `arcade.on('disconnect')` fires when the site is disconnected in Connected sites
- [ ] `requestAutoApprove`, then a payment under the limit goes through with only a note; one over it shows the sheet;
      Turn off in Connected sites stops it
- [ ] `getBalances(['doge', 'pep'])` and `getHoldings()`
- [ ] on chain: a page's `arcade.dogetest.sendTransaction` shows the red warning and waits 4 seconds
- [ ] on chain, V1 site kit: a `data-propose="pay"` button on a test chain, and a free launch's mint button
