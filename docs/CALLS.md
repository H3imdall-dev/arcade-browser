# Every wallet call, in one place

`window.arcade` in every page open in Arcade Browser. This is the list; **[WALLET-API.md](WALLET-API.md)** explains
each in depth, with examples.

- Each call returns a promise. A user who says no rejects it with `code: 4001`.
- **Sheet** means the user sees the request in full in the wallet sidebar and must press its button first.
- On-chain pages (Web3: name sites, apps, inscriptions) get a red warning on every sheet, and its button wakes after
  4 seconds.
- Amounts in requests are strings in the coin (`"1.5"`) unless the call says **koinu** (1 DOGE = 100,000,000 koinu).
- Every call is on two forms: `arcade.doge.getBalance()` and `arcade.getBalance({chain: 'doge'})`.

Chains: `arc`, `doge`, `pep`, `ltc`, `dgb`, `btc`, `bel`, `lky`, `jkc`, `shic`, `wjk`, `kot`, `flop`, and the test
chains `arctest`, `dogetest`, `peptest`, `ltctest`, `dgbtest`, `btctest`.

---

## Web2 and Web3 alike: the wallet

| Call | Takes | Gives | Sheet |
|---|---|---|---|
| `connect()` | `{chain}` | `{chain, address, tag}` | the first time per site and chain |
| `getAddress()` | | the address, or `null` (not connected, or locked). Never asks | no |
| `getBalance()` | | `{chain, address, balance, amount, pending, unit}` | no (connected) |
| `getBalances()` | `{chains: [...]}` or nothing (every connected chain) | `{doge: {...}, pep: {...} \| {error}}` | no |
| `getHoldings()` | `{limit?}` | `{balance, inscriptions, names, tokens, dunes, ...}` | no (connected) |
| `getChains()` | | `{connected: [...], all: [...]}` | no |
| `signMessage(text)` | the text | `{chain, address, signature}` (Core's `signmessage`, base64) | every time |
| `sendTransaction()` / `sendPayment()` | `{to, amount}` or `{outputs: [{to, amount} \| {data: "hex"}]}`, `label?` | `{txid, fee}` | every time |
| `signTransaction()` | as `sendTransaction` | `{chain, hex, txid, fee}`, signed, **not sent** | every time |
| `broadcast()` | `{hex}` | `{chain, txid}`, sent through the mesh | no (connected) |
| `signPsbt()` | `{psbtHex, signInputs?, sighashTypes?, autoFinalized?, label?}` | `{signedPsbtHex, signedPsbtBase64, txHex?}` | every time |
| `signPsbts()` | `{psbts: [...]}` | `{signedPsbts: [...]}` | one sheet for all |
| `disconnect()` | | `{}` | no |
| `on(event, fn)` | `"locked"` or `"disconnect"` | | |
| `read(cmd, args)` | `explorer.map`, `explorer.block` or `explorer.inscription` | what the arcade answers | no |

## Web2 websites only

| Call | Takes | Gives | Sheet |
|---|---|---|---|
| `requestAutoApprove()` | `{each: "5", day?: "50"}` | the limits the user allowed | yes: lets plain payments up to `each` (fee included), and up to `day` in 24 hours, through without a sheet |
| `getAutoApprove()` | | `{on, each, day, left}` | no |

On-chain pages can't be given auto-approve, and auto-approve never covers data outputs, signatures handed back, or
PSBTs.

## Arcade only: games on chain

These read Arcade's indexes over the mesh, so they work in Arcade Browser (and Arcade V1) and nowhere else.

| Call | Takes | Gives | Sheet |
|---|---|---|---|
| `inscribe()` | `{contentType: "application/json" \| "text/plain", data, encoding?: "utf8" \| "base64", meta?: {title}}` | `{inscriptionId, commitTxid, revealTxid, owner, size, feeKoinu, status}`: a save, inscribed to the player's own address | every time |
| `findSaves()` | `{p, tag, since?, map?, address?, slot?, item?, page, per, random?}` | `{total, complete, on, items: [{map?, n?, slot?, item?, owner, owner_tag, maker, carried, save_id, rev, height, time}]}` | no |
| `getMaps()` | `{page, per, search}` | `{address, total, page, per, complete, items: [{claim, n, id, number}]}`: the Dogemaps the wallet holds | no (connected) |
| `getCoins()` | | `{address, coins: [{coin: "txid:vout", value, amount}], checked, most: 25, least, inputs_most: 20}`: Dogecoin coins free to split (in a block, holding nothing), biggest first | no (connected) |
| `splitCoin()` | `{coin, n}` or `{coins: [up to 20], n: 2 to 25}` | `{txid, n, each, fee, inputs}`: n even coins back to the wallet's own address | every time; one split at a time per page |

## Arcade only: HDPlay games and their market

For games built on the HDPlay protocol (`docs/HDPLAY.md` in Arcade V1, `@strawberry/arcade-v1` on Arcade Git). Dogecoin. Every call takes the game's
`tag`. HDPlay ops a page inscribes with `inscribe()` (save, open, list) are signed by the browser, with `sig` last
(from 0.1.60; see WALLET-API.md, "Saving a game on chain").

| Call | Takes | Gives | Sheet |
|---|---|---|---|
| `getGame()` | `{tag}` | `{tag, name, owner, fee_bps, fee_min, pay_to, saves, series, test, lapses_at, ...}` | no |
| `getItems()` | `{tag, address?}` | `{address, tag, realFrom, items: [item]}` | no |
| `getItem()` | `{tag, item}` | the item: `status` (`sealed`, `for_sale`, `mint_offer`, `opened`, `owes_fee`, `inactive`), `canOpen`, `canList`, `kind`, `tier`, `holder`, `listing`, `feeOwed`, ... | no |
| `getMap()` | `{tag, map}` | a Dogemap with its world: `{map, holder, world, listing, canList, feeOwed, ...}` | no |
| `getListings()` | `{tag, kind?, tier?, opened?, seller?, sort?, page?, per?}`, or `{tag, maps: true, ...}` for worlds | `{total, page, per, items}` | no |
| `getListing()` | `{tag, item}` or `{tag, map}` | `{listingId, price, fee, to, seller, height, pay, psbt}` or `null` | no |
| `getSales()` | `{tag, item}` / `{tag, address}` / `{tag, all: true}`, `paid?` | `[{item, buyer, seller, price, fee, paid, h, txid}]` | no |
| `getOpen()` / `getOpened()` | `{tag, item}` / `{tag, address?}` | the opening (receipt, seed, roll) / the items an address opened | no |
| `getUnpaidFees()` | `{tag, page?, per?}` | what owes a market fee | no |
| `getMint()` | `{tag}` | `{open, test, to, tiers: [{kind, tier, price, left, total}]}` | no |
| `pickMint()` | `{tag, kind, tier}` | a free item at random: `{id, n, kind, tier, price, psbt, coin}` | no |
| `signListing()` | `{tag, item, price, fee?}` or `{tag, map, price, fee?}` (koinu) | `{psbt}` (and `save` for a map): the seller's signed offer, not sent | yes |
| `buyListing()` | `{tag, item, listing?}` or `{tag, map, listing?}` | `{txid, txids}` | yes |
| `mintItem()` | `{tag, item, psbt?}` | `{txid, txids, item}` | yes |
| `sendInscription()` | `{inscription, to?}` or `{tag, map, to?}` | `{txid}`; to the wallet's own address when `to` is left out (delist) | yes |
| `payItemFee()` | `{tag, item}` or `{tag, map}` | `{txid}`: the item to its holder's own address, with the owed fee to the game | yes |

Errors carry a `reason` where a game should act on it: `SOLD_OUT`, `ALREADY_MINTED`, `NO_FUNDS`, `USER_REJECTED`.

## Arcade V1 site kit (on-chain pages)

Pages built with Arcade V1's site kit ask the window around them with `postMessage`. In the browser an on-chain page
is the whole tab, so the browser stands in for that window:

| Message | Does | Sheet |
|---|---|---|
| `{arcade: "propose", v: 1, kind: "pay", chain, to, amount, label?, seq}` | a payment | yes (**test chains only** for now) |
| `{arcade: "propose", v: 1, kind: "mint", chain, launch, label?, seq}` | one item of a launch | yes (**test chains only** for now) |
| `{arcade: "ask", op, seq, ...}` | builder questions: `resolve`, `latest`, `feed`, `thread`, `collection`, `connect` | `connect` asks once |

Answers come back as Arcade V1's do: a `message` event with `{arcade, seq, ok, ...}`.

## Never

There is no call for keys or the 12 words, and none can be added by a page. A frame inside a page can't use the wallet
of the page around it.
