//! The wallet: Arcade's own key scheme (arcade-wallet), so the same 12 words give the same addresses as in Arcade.
//! Keys exist only here, in memory while unlocked; pages and the window get addresses, balances and signatures.

use crate::mesh::Mesh;
use crate::vault;
use arcade_chain::params::{self, ChainParams};
use arcade_chain::OutPoint;
use arcade_wallet::keys::{self, AddrKind, Paths};
use arcade_ledger::aproto::WalletProof;
use arcade_wallet::tx::{TxOutSpec, Utxo};
use secp256k1::{PublicKey, SecretKey, SECP256K1};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The wallet locks itself after this long without use.
/// The wallet locks itself after this many minutes unused (Settings › Wallet: 5, 10, 15, 30, 45 or 60; 15 at first).
/// The node's wallet too: its words go from memory, and Unlock reads them from the node again.
static LOCK_AFTER_MIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(15);
pub const LOCK_CHOICES: [u64; 6] = [5, 10, 15, 30, 45, 60];

pub fn set_lock_after(min: u64) -> Result<(), String> {
    if !LOCK_CHOICES.contains(&min) {
        return Err("choose 5, 10, 15, 30, 45 or 60 minutes".into());
    }
    LOCK_AFTER_MIN.store(min, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

pub fn lock_after() -> Duration {
    Duration::from_secs(LOCK_AFTER_MIN.load(std::sync::atomic::Ordering::Relaxed) * 60)
}

/// A chain the wallet shows.
#[derive(Clone, Copy)]
pub struct WChain {
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub test: bool,
    /// The coin's parameters (None: the ARCADE chain, whose parameters come from its genesis; addresses only here).
    pub p: Option<&'static ChainParams>,
    pub p2pkh: u8,
    coin_shared: u32,
    coin_standard: u32,
}

const fn coin(key: &'static str, name: &'static str, unit: &'static str, test: bool, p: &'static ChainParams) -> WChain {
    WChain { key, name, unit, test, p: Some(p), p2pkh: p.p2pkh_version, coin_shared: p.bip44_coin_type, coin_standard: p.slip44_coin_type }
}

/// Every chain an Arcade wallet has, in Arcade's order: the ARCADE chain and the coins.
pub static CHAINS: &[WChain] = &[
    WChain { key: "arc", name: "ARCADE", unit: "ARCADE", test: false, p: None, p2pkh: 0x17, coin_shared: 3, coin_standard: 3 },
    coin("doge", "Dogecoin", "DOGE", false, &params::DOGECOIN_MAIN),
    coin("pep", "Pepecoin", "PEP", false, &params::PEPECOIN_MAIN),
    coin("ltc", "Litecoin", "LTC", false, &params::LITECOIN_MAIN),
    coin("dgb", "DigiByte", "DGB", false, &params::DIGIBYTE_MAIN),
    coin("btc", "Bitcoin", "BTC", false, &params::BITCOIN_MAIN),
    coin("bel", "Bellscoin", "BEL", false, &params::BELLSCOIN_MAIN),
    coin("lky", "Luckycoin", "LKY", false, &params::LUCKYCOIN_MAIN),
    coin("jkc", "Junkcoin", "JKC", false, &params::JUNKCOIN_MAIN),
    coin("shic", "Shibacoin", "SHIC", false, &params::SHIBACOIN_MAIN),
    coin("wjk", "Wojakcoin", "WJK", false, &params::WOJAKCOIN_MAIN),
    coin("kot", "Kotia", "KOT", false, &params::KOTIA_MAIN),
    coin("flop", "Flopcoin", "FLOP", false, &params::FLOPCOIN_MAIN),
    WChain { key: "arctest", name: "ARCADE testnet", unit: "ARCADEt", test: true, p: None, p2pkh: 0x53, coin_shared: 1, coin_standard: 1 },
    coin("dogetest", "Dogecoin testnet", "tDOGE", true, &params::DOGECOIN_TEST),
    coin("peptest", "Pepecoin testnet", "PEPtest", true, &params::PEPECOIN_TEST),
    coin("ltctest", "Litecoin testnet", "tLTC", true, &params::LITECOIN_TEST),
    coin("dgbtest", "DigiByte testnet", "tDGB", true, &params::DIGIBYTE_TEST),
    coin("btctest", "Bitcoin testnet", "tBTC", true, &params::BITCOIN_TEST),
];

/// An ARCADE chain's parameters as its store makes them (arcade-arc store::chain_params; the Net values of
/// arcade-arc params MAINNET and TESTNET): its transactions are laid out and signed as Dogecoin's, by the same
/// signer Arcade's own claims use. Only for building and signing here; the block fields don't matter for a transaction.
fn arc_params(key: &'static str, name: &'static str, chain_no: u16, p2pkh: u8, p2sh: u8, wif: u8, coin: u32) -> ChainParams {
    ChainParams {
        key,
        net: key,
        chain_no,
        name,
        format: arcade_chain::format::Format::ARCADE,
        p2pkh_version: p2pkh,
        p2sh_version: p2sh,
        wif_version: wif,
        bip44_coin_type: coin,
        slip44_coin_type: coin,
        bech32_hrp: None,
        auxpow_chain_id: None,
        ..params::DOGECOIN_MAIN
    }
}
static ARC_MAIN: std::sync::LazyLock<ChainParams> = std::sync::LazyLock::new(|| arc_params("arc", "ARCADE", 1000, 0x17, 0x1c, 0x97, 3));
/// The ARCADE testnet: the live ARCADE network until mainnet's genesis (2027-01-01).
static ARC_TEST: std::sync::LazyLock<ChainParams> = std::sync::LazyLock::new(|| arc_params("arctest", "ARCADE testnet", 1001, 0x53, 0x57, 0xd3, 1));

/// Parameters for building a transaction on chain `c`: the coin's, or an ARCADE chain's.
pub(crate) fn tx_params(c: &WChain) -> Option<&'static ChainParams> {
    c.p.or(match c.key {
        "arc" => Some(&*ARC_MAIN),
        "arctest" => Some(&*ARC_TEST),
        _ => None,
    })
}

/// The fee per 1,000 bytes the browser pays on `p`: the arcade's answer, held between what the chain's nodes relay and
/// the most Arcade V1 itself pays (coinsend.rs fee_policy and ceiling_per_kb), as inscribing does. An arcade's answer
/// can't make a payment dearer than that (security review AB-01).
pub(crate) fn pay_rate(p: &ChainParams, said: u64) -> u64 {
    match p.key {
        "dgb" | "dgbtest" => said.clamp(100_000, 1_000_000),
        // (ARCADE: its pool's floor, 0.001 ARCADE/kB; Arcade pays twice that.)
        "arc" | "arctest" => said.clamp(100_000, 400_000),
        _ => crate::inscribe::rate(p, said),
    }
}

/// The smallest change worth making on `p`, as the arcade says, but never more than the chain's own rule: change under
/// it goes to the fee, so a bigger answer would be a bigger fee (AB-01).
pub(crate) fn pay_dust(p: &ChainParams, said: Option<u64>) -> u64 {
    let most = match p.key {
        "arc" | "arctest" => 100_000,
        _ => crate::inscribe::dust(p),
    };
    said.unwrap_or(0).min(most)
}

/// The fee rate and dust to pay on `p` now: an arcade's answer within [`pay_rate`] and [`pay_dust`].
pub(crate) fn fee_rules(mesh: &Mesh, p: &ChainParams, key: &str) -> Result<(u64, u64), String> {
    let f = mesh.ask(json!({"do": "fee", "chain": key}), Vec::new())?.json()?;
    let said = f["fee_per_kb"].as_u64().ok_or("the arcade gave no fee rate")?;
    Ok((pay_rate(p, said), pay_dust(p, f["dust"].as_u64())))
}

/// A Legacy (P2PKH) coin's script: its signature doesn't cover the value it spends.
fn legacy(script: &[u8]) -> bool {
    script.len() == 25 && script[..3] == [0x76, 0xa9, 0x14] && script[23..] == [0x88, 0xac]
}

pub fn chain(key: &str) -> Option<&'static WChain> {
    CHAINS.iter().find(|c| c.key == key)
}

/// The words a message is signed under on each coin (Core's signmessage), so sites can check with the coin's tools.
pub fn magic(key: &str) -> &'static str {
    match key {
        "doge" | "dogetest" => "Dogecoin Signed Message:\n",
        "ltc" | "ltctest" => "Litecoin Signed Message:\n",
        "btc" | "btctest" => "Bitcoin Signed Message:\n",
        "dgb" | "dgbtest" => "DigiByte Signed Message:\n",
        _ => keys::PEPECOIN_MAGIC,
    }
}

/// The address types a chain offers, in menu order, as Arcade V1 (arcade_wallet keys::kinds_for): Legacy, Nested
/// SegWit, Native SegWit and Taproot on Bitcoin, Litecoin and DigiByte; Legacy and Native SegWit on Bellscoin; Legacy
/// alone everywhere else.
pub fn kinds_of(c: &WChain) -> &'static [AddrKind] {
    c.p.map(keys::kinds_for).unwrap_or(&[AddrKind::Legacy])
}

/// The type the Wallet shows until the user picks another: Taproot on Bitcoin (the user's choice, 22 Dec 2026), Legacy on
/// the others (V1's default).
pub fn default_kind(c: &WChain) -> AddrKind {
    if matches!(c.key, "btc" | "btctest") && kinds_of(c).contains(&AddrKind::Taproot) {
        AddrKind::Taproot
    } else {
        AddrKind::Legacy
    }
}

struct Open {
    seed: Zeroizing<[u8; 64]>,
    paths: Paths,
    touched: Instant,
    /// Wallets added beside the 12 words (one key and address each, as Arcade's imported wallets).
    more: Vec<More>,
    /// Addresses the user took off their card: (coin, address).
    hidden: BTreeSet<(String, String)>,
    /// The last balances seen: address row id -> what wallet_balance answered, and when.
    balances: Map<String, Value>,
    /// The address type the Wallet shows on each chain, as the user picked it (V1's wallet.addr_kind).
    kinds: BTreeMap<String, String>,
}

impl Open {
    /// The address type shown on `c`.
    fn pref(&self, c: &WChain) -> AddrKind {
        self.kinds.get(c.key).and_then(|k| AddrKind::from_id(k)).filter(|k| kinds_of(c).contains(k)).unwrap_or_else(|| default_kind(c))
    }
    /// The key of address type `kd` on `c`: m/<purpose>'/coin'/0'/0/0 (Legacy's is [`Open::key`]).
    fn kind_key(&self, c: &WChain, kd: AddrKind) -> Result<SecretKey, String> {
        Ok(keys::kind_key(&self.seed[..], kd, self.coin_type(c), 0).map_err(|e| e.to_string())?.key)
    }
    fn kind_address(&self, c: &WChain, kd: AddrKind) -> Result<String, String> {
        if kd == AddrKind::Legacy {
            return self.address(c);
        }
        let p = c.p.ok_or("not a chain with address types")?;
        keys::kind_address(p, kd, &PublicKey::from_secret_key(SECP256K1, &self.kind_key(c, kd)?)).ok_or_else(|| format!("{} has no {} addresses", c.name, kd.label()))
    }
    /// Every address type's address on `c`, in menu order.
    fn own_kinds(&self, c: &WChain) -> Result<Vec<(AddrKind, String)>, String> {
        kinds_of(c).iter().map(|k| Ok((*k, self.kind_address(c, *k)?))).collect()
    }
    /// The address the Wallet shows on `c` (its receiving address).
    fn shown(&self, c: &WChain) -> Result<String, String> {
        self.kind_address(c, self.pref(c))
    }
    fn coin_type(&self, c: &WChain) -> u32 {
        if self.paths == Paths::Standard { c.coin_standard } else { c.coin_shared }
    }
    fn key(&self, c: &WChain) -> Result<SecretKey, String> {
        Ok(keys::kind_key(&self.seed[..], AddrKind::Legacy, self.coin_type(c), 0).map_err(|e| e.to_string())?.key)
    }
    fn address(&self, c: &WChain) -> Result<String, String> {
        Ok(keys::p2pkh_address(&PublicKey::from_secret_key(SECP256K1, &self.key(c)?), c.p2pkh))
    }
    /// The key of this wallet's own files (vault::put_box): made from the seed, good for nothing else.
    fn box_key(&self) -> Zeroizing<[u8; 32]> {
        use sha2::Digest;
        Zeroizing::new(sha2::Sha256::new().chain_update(b"Arcade Browser wallet files\0").chain_update(&self.seed[..]).finalize().into())
    }
    fn more_json(&self) -> Value {
        json!({"more": self.more.iter().map(More::json).collect::<Vec<_>>(), "hidden": self.hidden, "kinds": self.kinds})
    }
}

/// A wallet added beside the 12 words.
#[derive(Clone)]
pub struct More {
    pub c: &'static WChain,
    pub address: String,
    /// legacy, p2sh-p2wpkh or p2wpkh.
    pub kind: String,
    pub compressed: bool,
    pub name: String,
    key: SecretKey,
}

impl More {
    fn json(&self) -> Value {
        json!({"chain": self.c.key, "address": self.address, "kind": self.kind, "compressed": self.compressed, "name": self.name, "key": hex::encode(self.key.secret_bytes())})
    }
    fn read(v: &Value) -> Option<More> {
        Some(More {
            c: chain(v["chain"].as_str()?)?,
            address: v["address"].as_str()?.into(),
            kind: v["kind"].as_str()?.into(),
            compressed: v["compressed"] == true,
            name: v["name"].as_str().unwrap_or("").into(),
            key: SecretKey::from_slice(&hex::decode(v["key"].as_str()?).ok()?).ok()?,
        })
    }
}

/// The most wallets added on one chain (Arcade's own limit).
const MORE_PER_CHAIN: usize = 20;

/// The address a key has on a coin, by kind.
fn address_of(p: &ChainParams, kind: &str, key: &SecretKey, compressed: bool) -> Result<String, String> {
    use arcade_ledger::address::{base58check, bech32, hash160};
    let pk = PublicKey::from_secret_key(SECP256K1, key);
    if !compressed {
        return if kind == "legacy" { Ok(base58check(p.p2pkh_version, &hash160(&pk.serialize_uncompressed()))) } else { Err("SegWit addresses need a compressed key".into()) };
    }
    let h = hash160(&pk.serialize());
    match kind {
        "legacy" => Ok(base58check(p.p2pkh_version, &h)),
        "p2sh-p2wpkh" if p.bech32_hrp.is_some() => Ok(base58check(p.p2sh_version, &hash160(&[&[0x00, 0x14][..], &h].concat()))),
        "p2wpkh" if p.bech32_hrp.is_some() => Ok(bech32::segwit_v0(p.bech32_hrp.unwrap_or(""), &h)),
        "p2sh-p2wpkh" | "p2wpkh" => Err(format!("{} has no SegWit addresses", p.name)),
        _ => Err("not a kind of address".into()),
    }
}

/// The wallets a secret can mean on `c`: one for a private key (WIF); for 12 or 24 words the first address under each key
/// scheme in use (the coin's registered number, as most wallets, and the one Arcade shares).
pub fn read_secret(c: &'static WChain, secret: &str, kind: &str, name: &str) -> Result<Vec<(&'static str, More)>, String> {
    let p = c.p.ok_or("add a wallet of one of the coins: your ARCADE address is the one your profile belongs to")?;
    let s = Zeroizing::new(secret.trim().to_string());
    let name: String = name.trim().chars().take(60).collect();
    let made = |key: SecretKey, compressed: bool| Ok::<_, String>(More { c, address: address_of(p, kind, &key, compressed)?, kind: kind.into(), compressed, name: name.clone(), key });
    if s.split_whitespace().count() >= 12 {
        let words = Zeroizing::new(keys::check_phrase(&s).map_err(|e| e.to_string())?);
        let seed = keys::seed_from_phrase(&words).map_err(|e| e.to_string())?;
        let k = match kind { "p2sh-p2wpkh" => 49, "p2wpkh" => 84, _ => 44 };
        let mut out = Vec::new();
        for (scheme, ct) in [("standard", c.coin_standard), ("shared", c.coin_shared)] {
            if out.is_empty() || c.coin_standard != c.coin_shared {
                let x = keys::XPriv::master(&seed[..]).and_then(|m| m.derive(&[k | keys::HARDENED, ct | keys::HARDENED, keys::HARDENED, 0, 0])).map_err(|e| e.to_string())?;
                out.push((scheme, made(x.key, true)?));
            }
        }
        return Ok(out);
    }
    let (version, key, compressed) = keys::from_wif(&s).ok_or("that is neither a private key (WIF) nor 12 or 24 words")?;
    if version != p.wif_version {
        return Err(format!("that isn't a {} key", c.name));
    }
    Ok(vec![("", made(key, compressed)?)])
}

#[derive(Default)]
pub struct Wallet {
    open: Mutex<Option<Open>>,
    /// Payments made here lately (coins).
    sent: Mutex<Vec<Sent>>,
    /// Coins of the inscribing jobs (inscribe.rs): those they spend, and those their inscriptions land on.
    jobs: Mutex<(HashSet<OutPoint>, HashSet<OutPoint>)>,
    /// Opened from the Arcade on this computer (nodewallet.rs): it doesn't lock by itself, the arcade holds it open.
    from_node: std::sync::atomic::AtomicBool,
    /// Coins whose value and script were read from their own previous transaction ([`Wallet::prove`]).
    proven: Mutex<std::collections::HashMap<OutPoint, (u64, Vec<u8>)>>,
}

#[derive(Serialize, Clone)]
pub struct Addr {
    pub chain: String,
    pub name: String,
    pub unit: String,
    pub test: bool,
    pub address: String,
    pub path: String,
    pub can_send: bool,
    /// Its row: the chain, or chain:address for an added wallet.
    pub id: String,
    /// An added wallet's name (empty for the 12 words' own).
    pub label: String,
    pub added: bool,
    /// Its address type (legacy, p2sh-p2wpkh, p2wpkh, p2tr), and for the 12 words' own on a chain with several, each
    /// type with its address and path (the menu).
    pub kind: String,
    pub kinds: Value,
}

impl Wallet {
    pub fn unlock(&self, stored: &str) -> Result<(), String> {
        let (words, paths) = keys::read_stored_phrase(stored);
        let seed = keys::seed_from_phrase(words).map_err(|e| e.to_string())?;
        *self.open.lock().unwrap() = Some(Open { seed, paths, touched: Instant::now(), more: Vec::new(), hidden: BTreeSet::new(), balances: Map::new(), kinds: BTreeMap::new() });
        Ok(())
    }

    /// Opened with the words of the Arcade on this computer (nodewallet.rs), in memory only.
    pub fn unlock_from_node(&self, stored: &str) -> Result<(), String> {
        self.unlock(stored)?;
        self.from_node.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub fn from_node(&self) -> bool {
        self.from_node.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Just unlocked: the last balances seen and the added wallets, from this wallet's own files.
    pub fn load(&self, dir: &Path) {
        let _ = self.with(|o| {
            let k = o.box_key();
            if let Ok(Some(Value::Object(b))) = vault::get_box(dir, vault::BALANCES, &k) {
                o.balances = b;
            }
            match vault::get_box(dir, vault::MORE, &k) {
                Ok(Some(v)) => {
                    o.more = v["more"].as_array().into_iter().flatten().filter_map(More::read).collect();
                    o.hidden = serde_json::from_value(v["hidden"].clone()).unwrap_or_default();
                    o.kinds = serde_json::from_value(v["kinds"].clone()).unwrap_or_default();
                }
                Ok(None) => {}
                // Another wallet's: kept aside, never written over.
                Err(_) => {
                    let _ = std::fs::rename(dir.join(vault::MORE), dir.join(format!("{}.other", vault::MORE)));
                }
            }
            Ok(())
        });
    }

    /// The last balances seen, by address row.
    pub fn balances(&self) -> Result<Value, String> {
        self.peek(|o| Ok(Value::Object(o.balances.iter().map(|(k, v)| (k.clone(), settled(v))).collect())))
    }

    /// Takes a balance just read into the ones kept. A short answer (the amount alone) leaves the tokens and NFTs known.
    pub fn keep_balance(&self, dir: &Path, id: &str, v: &Value) -> Result<Value, String> {
        self.peek(|o| {
            let mut m = o.balances.get(id).and_then(Value::as_object).cloned().unwrap_or_default();
            for (k, x) in v.as_object().into_iter().flatten().filter(|(k, x)| !x.is_null() || *k == "waiting") {
                m.insert(k.clone(), x.clone());
            }
            m.insert("at".into(), json!(now()));
            let v = Value::Object(m);
            o.balances.insert(id.into(), v.clone());
            vault::put_box(dir, vault::BALANCES, &o.box_key(), &json!(o.balances))?;
            Ok(v)
        })
    }

    pub fn add_more(&self, dir: &Path, m: More) -> Result<(), String> {
        self.with(|o| {
            if o.own_kinds(m.c)?.iter().any(|(_, x)| *x == m.address) || o.more.iter().any(|x| x.c.key == m.c.key && x.address == m.address) {
                return Err(format!("{} is already in this wallet", m.address));
            }
            if o.more.iter().filter(|x| x.c.key == m.c.key).count() >= MORE_PER_CHAIN {
                return Err(format!("at most {MORE_PER_CHAIN} added wallets on one chain"));
            }
            o.more.push(m);
            let kept = vault::put_box(dir, vault::MORE, &o.box_key(), &o.more_json());
            if kept.is_err() {
                o.more.pop();
            }
            kept
        })
    }

    pub fn remove_more(&self, dir: &Path, chain: &str, address: &str) -> Result<(), String> {
        self.with(|o| {
            o.more.retain(|m| m.c.key != chain || m.address != address);
            o.hidden.remove(&(chain.to_string(), address.to_string()));
            o.balances.remove(&format!("{chain}:{address}"));
            vault::put_box(dir, vault::MORE, &o.box_key(), &o.more_json())
        })
    }

    /// Takes an address off the user's card, or puts it back (the next proofs sent say so on the chain).
    pub fn hide(&self, dir: &Path, coin: &str, address: &str, hide: bool) -> Result<(), String> {
        self.with(|o| {
            let k = (coin.to_string(), address.to_string());
            if hide {
                o.hidden.insert(k);
            } else {
                o.hidden.remove(&k);
            }
            vault::put_box(dir, vault::MORE, &o.box_key(), &o.more_json())
        })
    }

    pub fn hidden(&self) -> Result<BTreeSet<(String, String)>, String> {
        self.peek(|o| Ok(o.hidden.clone()))
    }

    /// Every address a card can show, in Arcade's order (walletproofs.rs every_signer): this wallet's on each coin, then
    /// each added wallet's; not ARCADE, whose address the profile itself belongs to.
    pub fn provable(&self) -> Result<Vec<(String, String)>, String> {
        self.peek(|o| Ok(signers(o)?.into_iter().map(|s| (s.0, s.1)).collect()))
    }

    /// The addresses these words give under the other key scheme, where that differs.
    pub fn other_scheme(&self) -> Result<BTreeSet<(String, String)>, String> {
        self.peek(|o| {
            let other = if o.paths == Paths::Standard { Paths::Shared } else { Paths::Standard };
            let o2 = Open { seed: o.seed.clone(), paths: other, touched: o.touched, more: Vec::new(), hidden: BTreeSet::new(), balances: Map::new(), kinds: BTreeMap::new() };
            let mine: BTreeSet<_> = signers(o)?.into_iter().map(|s| (s.0, s.1)).collect();
            Ok(signers(&o2)?.into_iter().map(|s| (s.0, s.1)).filter(|x| !mine.contains(x)).collect())
        })
    }

    /// The proofs of `which` for `owner` (this wallet's ARCADE address), each signed by its own key.
    pub fn proofs(&self, owner: &str, which: &[(String, String)]) -> Result<Vec<WalletProof>, String> {
        self.with(|o| {
            let all = signers(o)?;
            Ok(all
                .iter()
                .filter(|(c, a, ..)| which.iter().any(|w| w.0 == *c && w.1 == *a))
                .map(|(coin, address, k, compressed)| WalletProof { coin: coin.clone(), address: address.clone(), sig: arcade_ledger::aproto::sign_wallet_proof(k, *compressed, owner, coin, address) })
                .collect())
        })
    }

    /// Counted as use while it is open (a maps run, which signs each claim as its block comes): no idle lock meanwhile.
    pub fn keep_open(&self) {
        if let Some(o) = self.open.lock().unwrap().as_mut() {
            o.touched = Instant::now();
        }
    }

    pub fn lock(&self) {
        self.from_node.store(false, std::sync::atomic::Ordering::Relaxed);
        *self.open.lock().unwrap() = None;
    }

    /// Locked now (also when it sat unused too long).
    pub fn locked(&self) -> bool {
        let mut o = self.open.lock().unwrap();
        if o.as_ref().is_some_and(|x| x.touched.elapsed() > lock_after()) {
            *o = None;
        }
        o.is_none()
    }

    fn with<T>(&self, f: impl FnOnce(&mut Open) -> Result<T, String>) -> Result<T, String> {
        if self.locked() {
            return Err("the wallet is locked".into());
        }
        let mut g = self.open.lock().unwrap();
        let o = g.as_mut().ok_or("the wallet is locked")?;
        o.touched = Instant::now();
        f(o)
    }

    /// As [`Wallet::with`], but not counted as use: what the browser does by itself doesn't keep the wallet unlocked.
    fn peek<T>(&self, f: impl FnOnce(&mut Open) -> Result<T, String>) -> Result<T, String> {
        if self.locked() {
            return Err("the wallet is locked".into());
        }
        f(self.open.lock().unwrap().as_mut().ok_or("the wallet is locked")?)
    }

    pub(crate) fn key(&self, c: &WChain) -> Result<SecretKey, String> {
        self.with(|o| o.key(c))
    }

    pub fn address(&self, key: &str) -> Result<String, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        self.with(|o| o.address(c))
    }

    /// The address of a row: the 12 words' own on `key`, or the added wallet `address` there. Not counted as use.
    pub fn row_address(&self, key: &str, address: Option<&str>) -> Result<String, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        self.peek(|o| {
            let own = o.shown(c)?;
            match address {
                Some(a) if a != own => {
                    if o.own_kinds(c)?.iter().any(|(_, x)| x == a) {
                        return Ok(a.to_string());
                    }
                    o.more.iter().find(|m| m.c.key == key && m.address == a).map(|m| m.address.clone()).ok_or_else(|| "not an address of this wallet".into())
                }
                _ => Ok(own),
            }
        })
    }

    /// Whether `address` is one of the 12 words' own on `key` (any address type).
    pub fn is_own(&self, key: &str, address: &str) -> Result<bool, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        self.peek(|o| Ok(o.own_kinds(c)?.iter().any(|(_, x)| x == address)))
    }

    /// The address types on `key` (V1's wallet.addr_kind): the one shown, and each with its address and path.
    pub fn kinds(&self, key: &str) -> Result<Value, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        self.peek(|o| {
            let ct = o.coin_type(c);
            let list: Vec<Value> = o.own_kinds(c)?.into_iter().map(|(k, a)| json!({"id": k.id(), "label": k.label(), "path": k.path(ct, 0), "address": a})).collect();
            Ok(json!({"chain": c.key, "kind": o.pref(c).id(), "kinds": list}))
        })
    }

    /// Show address type `kind` on `key` from now on (remembered with this wallet).
    pub fn set_kind(&self, dir: &Path, key: &str, kind: &str) -> Result<Value, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let kd = AddrKind::from_id(kind).filter(|k| kinds_of(c).contains(k)).ok_or_else(|| format!("{} has no {kind} addresses here", c.name))?;
        self.with(|o| {
            let before = o.kinds.insert(c.key.to_string(), kd.id().to_string());
            let kept = vault::put_box(dir, vault::MORE, &o.box_key(), &o.more_json());
            if kept.is_err() {
                match before {
                    Some(b) => o.kinds.insert(c.key.to_string(), b),
                    None => o.kinds.remove(c.key),
                };
            }
            kept
        })?;
        self.kinds(key)
    }

    pub fn addresses(&self) -> Result<Vec<Addr>, String> {
        self.rows(true)
    }

    /// Every address row (`used`: asked for by the user, so counted as use).
    pub fn rows(&self, used: bool) -> Result<Vec<Addr>, String> {
        if used {
            self.with(|_| Ok(()))?;
        }
        self.peek(|o| {
            let row = |c: &WChain, address: String, path: String| Addr {
                chain: c.key.into(),
                name: c.name.into(),
                unit: c.unit.into(),
                test: c.test,
                address,
                path,
                // (ARCADE itself starts on 1 January 2027.)
                can_send: c.p.is_some() || c.key == ARC_TEST.key,
                id: c.key.into(),
                label: String::new(),
                added: false,
                kind: "legacy".into(),
                kinds: Value::Null,
            };
            let mut out = Vec::new();
            for c in CHAINS {
                let kd = o.pref(c);
                let mut a = row(c, o.shown(c)?, kd.path(o.coin_type(c), 0));
                a.kind = kd.id().into();
                if kinds_of(c).len() > 1 {
                    let ct = o.coin_type(c);
                    a.kinds = json!(o.own_kinds(c)?.into_iter().map(|(k, x)| json!({"id": k.id(), "label": k.label(), "path": k.path(ct, 0), "address": x})).collect::<Vec<_>>());
                }
                out.push(a);
            }
            for m in &o.more {
                let mut a = row(m.c, m.address.clone(), "a wallet you added".into());
                a.id = format!("{}:{}", m.c.key, m.address);
                a.label = if m.name.is_empty() { "Added wallet".into() } else { m.name.clone() };
                a.can_send = m.compressed;
                a.added = true;
                a.kind = m.kind.clone();
                out.push(a);
            }
            Ok(out)
        })
    }

    /// Core's signmessage with the chain's words (base64, recoverable).
    pub fn sign_message(&self, key: &str, text: &str) -> Result<(String, String), String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let k = self.key(c)?;
        Ok((self.address(key)?, keys::signmessage(&k, magic(key), text)))
    }

    /// The `op me` frame proving `tag` is ours (handlegate.rs): signed by the key of its home address.
    pub fn handle_proof(&self, mesh_id: &str, tag: &str, home_chain: &str, home_address: &str) -> Result<Value, String> {
        let c = chain(home_chain).ok_or("the @tag lives on a chain this wallet doesn't have")?;
        let ours = self.address(c.key)?;
        if ours != home_address {
            return Err(format!("@{tag} was claimed by a different wallet. To use it here, use that wallet's 12 words (Wallet → Forget this wallet, then \"Already use Arcade?\")"));
        }
        let words = format!("arcade operator\nnode {mesh_id}\nhandle @{tag}\nchain {home_chain}");
        let sig = keys::signmessage(&self.key(c)?, keys::PEPECOIN_MAGIC, &words);
        Ok(json!({"t": "op", "op": "me", "version": "Arcade Browser", "lora": false, "links": [], "tag": tag,
                  "proof": {"net": home_chain, "addr": home_address, "sig": sig}}))
    }

    /// Build, sign and broadcast a payment: `outs` are (address or "data:<hex>", amount in coin units of 1e-8).
    /// Coins carrying inscriptions are never spent (the arcade holds them back from the coin list).
    /// `go`: None builds it and tells the fee and total without sending (the Send sheet shows them first); Some(fee)
    /// sends it, only when its fee is no more than that one (AB-01).
    pub fn pay(&self, mesh: &Mesh, key: &str, outs: &[(String, u64)], go: Option<u64>) -> Result<Value, String> {
        let plan = self.plan(mesh, key, outs)?;
        self.finish(mesh, key, plan, go, json!({}))
    }

    /// A payment built: its fee and total told (`go` None), or sent when its fee is at most what was agreed.
    fn finish(&self, mesh: &Mesh, key: &str, plan: Plan, go: Option<u64>, more: Value) -> Result<Value, String> {
        let mut out = json!({"fee": plan.fee, "fee_amount": fmt_amount(plan.fee), "sent": plan.sent, "total": fmt_amount(plan.sent + plan.fee), "checked": plan.checked});
        if let (Some(o), Some(m)) = (out.as_object_mut(), more.as_object()) {
            o.extend(m.clone());
        }
        match go {
            None => {
                out["quote"] = json!(true);
                Ok(out)
            }
            Some(most) if plan.fee > most => Err(format!("the network fee came to {} instead of the {} shown, so nothing was sent: try again", fmt_amount(plan.fee), fmt_amount(most))),
            Some(_) => {
                out["txid"] = json!(self.send(mesh, key, &plan, Vec::new())?);
                Ok(out)
            }
        }
    }

    /// The coins of the 12 words' own address on `key` (Dogecoin) that may be split: in a block and carrying no
    /// inscription, token or dune by the word of every arcade asked (as an inscription's are chosen). Biggest first;
    /// and how many arcades were asked.
    pub fn split_coins(&self, mesh: &Mesh, key: &str) -> Result<(Vec<Utxo>, usize), String> {
        split_chain(key)?;
        let from = self.address(key)?;
        let (mut coins, checked) = self.clean_coins(mesh, key, &from, crate::inscribe::SMALL)?;
        coins.sort_by(|a, b| b.value.cmp(&a.value));
        Ok((coins, checked))
    }

    /// Splits coins of the 12 words' own Dogecoin address (`coins`: one, or up to 20 joined) into `n` (2 to 25) coins of
    /// about the same value, all back to the same address, so a game can spend several at once without waiting for
    /// change. The network fee comes out of them. `go` false: a dry run (built, signed and checked, not sent).
    pub fn split(&self, mesh: &Mesh, key: &str, coins: &[OutPoint], n: u64, go: bool) -> Result<Value, String> {
        split_chain(key)?;
        if !(2..=SPLIT_MOST).contains(&n) {
            return Err(format!("split into 2 to {SPLIT_MOST} coins"));
        }
        let mut picked: Vec<OutPoint> = Vec::new();
        for o in coins {
            if !picked.contains(o) {
                picked.push(*o);
            }
        }
        if picked.is_empty() || picked.len() > SPLIT_INPUTS_MOST {
            return Err(format!("pick 1 to {SPLIT_INPUTS_MOST} coins to split"));
        }
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let p = tx_params(c).ok_or("not a chain the browser sends on")?;
        let (free, checked) = self.split_coins(mesh, key)?;
        let ins: Vec<Utxo> = picked
            .iter()
            .map(|o| free.iter().find(|u| u.outpoint == *o).cloned().ok_or_else(|| format!(
                "the coin {}…:{} can't be split now: it isn't in a block yet, it was spent, or an arcade says it may hold an inscription or token",
                &o.txid.to_hex()[..10], o.vout)))
            .collect::<Result<_, _>>()?;
        let (per_kb, _) = fee_rules(mesh, p, key)?;
        let from = self.address(key)?;
        let own = arcade_ledger::address::script_for_address(p, &from).ok_or("a bad address")?;
        let k = self.key(c)?;
        let (tx, network, each) = split_tx(p, &ins, n, per_kb, &k, &own, now() as u32).map_err(|e| e.replace("{unit}", c.unit))?;
        let value: u64 = ins.iter().map(|u| u.value).sum();
        let names: Vec<String> = ins.iter().map(|u| format!("{}:{}", u.outpoint.txid.to_hex(), u.outpoint.vout)).collect();
        let mut shown = json!({"coin": names[0], "coins": names, "inputs": ins.len(), "value": value, "amount": fmt_amount(value), "n": n,
                               "each": each, "each_amount": fmt_amount(each), "fee": network, "fee_amount": fmt_amount(network), "checked": checked,
                               "unit": c.unit, "txid": tx.txid.to_hex(), "sent": false});
        if !go {
            return Ok(shown);
        }
        let note = Sent {
            chain: key.into(),
            from,
            at: Instant::now(),
            spent: ins.iter().map(|u| u.outpoint).collect(),
            back: tx.outputs.iter().enumerate().map(|(i, o)| Utxo { outpoint: OutPoint { txid: tx.txid, vout: i as u32 }, value: o.value, script: own.clone() }).collect(),
        };
        let plan = Plan { hex: hex::encode(&tx.raw), txid: tx.txid.to_hex(), fee: network, sent: 0, note, checked };
        let txid = self.send(mesh, key, &plan, Vec::new())?;
        shown["txid"] = json!(txid);
        shown["sent"] = json!(true);
        Ok(shown)
    }

    /// Broadcasts a planned payment (`blob`: the bytes of the blob it brings, if any), and takes it into this wallet's
    /// coins from now on.
    pub fn send(&self, mesh: &Mesh, key: &str, plan: &Plan, blob: Vec<u8>) -> Result<String, String> {
        let r = mesh.ask(json!({"do": "send", "chain": key, "hex": plan.hex}), blob)?.json()?;
        self.sent.lock().unwrap().push(plan.note.clone());
        Ok(r["txid"].as_str().unwrap_or(&plan.txid).to_string())
    }

    pub fn plan(&self, mesh: &Mesh, key: &str, outs: &[(String, u64)]) -> Result<Plan, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let p = tx_params(c).ok_or("not a chain the browser sends on")?;
        if outs.is_empty() || outs.len() > 50 {
            return Err("give 1 to 50 outputs".into());
        }
        let mut specs = Vec::new();
        for (to, v) in outs {
            let script = if let Some(h) = to.strip_prefix("data:") {
                let d = hex::decode(h).map_err(|_| "data must be hex".to_string())?;
                if d.len() > 80 {
                    return Err("at most 80 bytes of data in one output".into());
                }
                arcade_wallet::tx::op_return(&d)
            } else {
                arcade_ledger::address::script_for_address(p, to.trim()).ok_or_else(|| format!("{to} is not a {} address", c.name))?
            };
            specs.push(arcade_wallet::tx::TxOutSpec { value: *v, script });
        }
        self.build(mesh, c, p, specs, 0)
    }

    /// The key of the wallet's own files (passwords.rs keeps website logins with it). Not counted as use.
    pub(crate) fn file_key(&self) -> Result<Zeroizing<[u8; 32]>, String> {
        self.peek(|o| Ok(o.box_key()))
    }

    /// The keys this wallet's messages are sealed to (messages.rs), and the key of its own files. Not counted as use.
    pub fn mail_keys(&self) -> Result<(arcade_msg::keys::MsgKeys, Zeroizing<[u8; 32]>), String> {
        self.peek(|o| Ok((arcade_msg::keys::MsgKeys::from_seed(&o.seed[..]), o.box_key())))
    }

    /// About what a record ([`Wallet::plan_record`]) takes from the wallet at `per_kb`: its fee, and what its outputs lock.
    pub fn record_cost(&self, payload: &[u8], per_kb: u64) -> Result<u64, String> {
        let own = self.peek(|o| o.key(chain(ARC_TEST.key).ok_or("no ARCADE chain")?))?;
        let pk = PublicKey::from_secret_key(SECP256K1, &own);
        let outs = arcade_wallet::tx::arcade_outputs(&ARC_TEST, payload, &pk, arcade_wallet::tx::ARCADE_CLASS_C_MAX).map_err(|e| e.to_string())?;
        // (One coin in, the change back.)
        let size = 10 + 148 + 34 + outs.iter().map(|o| 11 + o.script.len() as u64).sum::<u64>();
        Ok((size * per_kb).div_ceil(1000) + outs.iter().map(|o| o.value).sum::<u64>())
    }

    /// One record of ours on the ARCADE chain (`payload`: what follows "arcd"), from this wallet's ARCADE address, laid out
    /// as Arcade does (arcledger.rs send): one output however long, only the fee spent.
    pub fn plan_record(&self, mesh: &Mesh, payload: &[u8]) -> Result<Plan, String> {
        let p = &*ARC_TEST;
        let c = chain(p.key).ok_or("no ARCADE chain")?;
        let pk = PublicKey::from_secret_key(SECP256K1, &self.key(c)?);
        let outs = arcade_wallet::tx::arcade_outputs(p, payload, &pk, arcade_wallet::tx::ARCADE_CLASS_C_MAX).map_err(|e| e.to_string())?;
        self.build(mesh, c, p, outs, 0)
    }

    /// An ARCADE transaction with one data output (a blob's record) that pays `more` on top of its fee (the blob's own).
    pub fn plan_script(&self, mesh: &Mesh, script: Vec<u8>, more: u64) -> Result<Plan, String> {
        let p = &*ARC_TEST;
        self.build(mesh, chain(p.key).ok_or("no ARCADE chain")?, p, vec![TxOutSpec { value: 0, script }], more)
    }

    /// Builds and signs a transaction of the 12 words' own address on `c` paying `specs`, and `more` on top of the fee.
    fn build(&self, mesh: &Mesh, c: &WChain, p: &'static ChainParams, specs: Vec<TxOutSpec>, more: u64) -> Result<Plan, String> {
        let key = c.key;
        let k = self.key(c)?;
        let pk = PublicKey::from_secret_key(SECP256K1, &k);
        let from = keys::p2pkh_address(&pk, c.p2pkh);
        let (per_kb, dust) = fee_rules(mesh, p, key)?;
        if specs.iter().any(|s| s.value < dust && !s.script.starts_with(&[0x6a])) {
            return Err(format!("an amount is below {}'s smallest output", c.name));
        }
        // (Coins every arcade asked agrees are free, with the same value: AB-03.)
        let (coins, checked) = self.clean_coins(mesh, key, &from, crate::inscribe::SMALL)?;
        let sent: u64 = specs.iter().map(|s| s.value).sum();
        let (chosen, final_outs) = spend(p, specs, &pk, &coins, per_kb, dust, more)?;
        let have: u64 = chosen.iter().map(|u| u.value).sum();
        let out_total: u64 = final_outs.iter().map(|o| o.value).sum();
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        let tx = arcade_wallet::tx::sign_p2pkh(p, &chosen, &final_outs, &k, time);
        let ours = arcade_ledger::address::script_for_address(p, &from).ok_or("a bad address")?;
        let back = final_outs.iter().enumerate().filter(|(_, o)| o.script == ours);
        let note = Sent {
            chain: key.to_string(),
            from,
            at: std::time::Instant::now(),
            spent: chosen.iter().map(|u| u.outpoint).collect(),
            back: back.map(|(i, o)| Utxo { outpoint: OutPoint { txid: tx.txid, vout: i as u32 }, value: o.value, script: o.script.clone() }).collect(),
        };
        Ok(Plan { hex: hex::encode(&tx.raw), txid: tx.txid.to_hex(), fee: have - out_total, sent, note, checked })
    }

    /// Pays from an added wallet: one payment, the change back to it.
    pub fn pay_more(&self, mesh: &Mesh, key: &str, from: &str, to: &str, value: u64, go: Option<u64>) -> Result<Value, String> {
        let m = self.with(|o| o.more.iter().find(|m| m.c.key == key && m.address == from).cloned().ok_or_else(|| "not an address of this wallet".into()))?;
        let p = m.c.p.ok_or("not a chain the browser sends on")?;
        if !m.compressed {
            return Err("this wallet's old kind of key is spent from Arcade".into());
        }
        let script = |a: &str| arcade_ledger::address::script_for_address(p, a.trim()).ok_or_else(|| format!("{a} is not a {} address", m.c.name));
        let (to_script, ours) = (script(to)?, script(from)?);
        let (per_kb, dust) = fee_rules(mesh, p, key)?;
        if value < dust.max(1) {
            return Err(format!("an amount is below {}'s smallest output", m.c.name));
        }
        let (coins, checked) = self.clean_coins(mesh, key, from, crate::inscribe::SMALL)?;
        let tx = arcade_wallet::tx::build_send_keyhash(p, &to_script, value, &m.key, &coins, &ours, per_kb, dust, now() as u32)?;
        let spent: Vec<OutPoint> = tx.inputs.iter().map(|i| i.prevout).collect();
        let have: u64 = coins.iter().filter(|c| spent.contains(&c.outpoint)).map(|c| c.value).sum();
        let back = tx.outputs.iter().enumerate().filter(|(_, o)| o.script_pubkey == ours);
        let note = Sent {
            chain: key.into(),
            from: from.into(),
            at: Instant::now(),
            spent,
            back: back.map(|(i, o)| Utxo { outpoint: OutPoint { txid: tx.txid, vout: i as u32 }, value: o.value, script: ours.clone() }).collect(),
        };
        let plan = Plan { hex: hex::encode(&tx.raw), txid: tx.txid.to_hex(), fee: have.saturating_sub(tx.outputs.iter().map(|o| o.value).sum()), sent: value, note, checked };
        self.finish(mesh, key, plan, go, json!({}))
    }

    /// The coins of address `from` on chain `key`, each once: as the arcade lists them, with this browser's own payments
    /// taken in (another arcade may not have heard of one yet: it would still list what it spent, and not its change).
    fn coins(&self, mesh: &Mesh, key: &str, from: &str) -> Result<Vec<Coin>, String> {
        let v = mesh.ask(json!({"do": "coins", "chain": key, "addresses": [from]}), Vec::new())?.json()?;
        Ok(self.ours(listed(&v["addresses"][from])?, key, from))
    }

    /// The address's unspent coins as the arcade lists them (with this browser's own payments taken in): each coin,
    /// its value, and whether it is free to spend (false: it carries an inscription or token, or is a reward too young).
    pub(crate) fn unspent(&self, mesh: &Mesh, key: &str, from: &str) -> Result<Vec<(OutPoint, u64, bool)>, String> {
        Ok(self.coins(mesh, key, from)?.into_iter().map(|c| (c.coin.outpoint, c.coin.value, c.free)).collect())
    }

    /// An arcade's list with this browser's own payments and inscribing jobs taken in.
    fn ours(&self, listed: Vec<Coin>, key: &str, from: &str) -> Vec<Coin> {
        let mut sent = self.sent.lock().unwrap();
        sent.retain(|s| s.at.elapsed() < SENT_KEEP);
        let mut coins = with_sent(listed, sent.iter().filter(|s| s.chain == key && s.from == from));
        let jobs = self.jobs.lock().unwrap();
        coins.retain(|c| !jobs.0.contains(&c.coin.outpoint));
        for c in coins.iter_mut().filter(|c| jobs.1.contains(&c.coin.outpoint)) {
            c.free = false;
        }
        coins
    }

    /// Who signs for address `from` (default: the 12 words' own) on chain `key`.
    pub(crate) fn signer(&self, key: &str, from: Option<&str>) -> Result<Signer, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let p = tx_params(c).ok_or("not a chain the browser sends on")?;
        let (from, key) = self.with(|o| {
            let own = o.address(c)?;
            match from.filter(|f| *f != own) {
                None => Ok((own, o.key(c)?)),
                Some(f) => {
                    let m = o.more.iter().find(|m| m.c.key == c.key && m.address == f).ok_or("not an address of this wallet")?;
                    if m.compressed { Ok((m.address.clone(), m.key)) } else { Err("this wallet's old kind of key is spent from Arcade".into()) }
                }
            }
        })?;
        Ok(Signer { c, p, own: arcade_ledger::address::script_for_address(p, &from).ok_or("a bad address")?, key, from })
    }

    /// Every coin of `from` in a block, the ones carrying an inscription or dunes too.
    pub(crate) fn settled(&self, mesh: &Mesh, key: &str, from: &str) -> Result<Vec<Utxo>, String> {
        let coins = self.coins(mesh, key, from)?.into_iter().filter(|c| !c.waiting).map(|c| c.coin).collect();
        self.prove(mesh, key, coins, 1)
    }

    /// The inscribing jobs' coins, from now on (inscribe.rs).
    pub fn hold(&self, spent: HashSet<OutPoint>, lands: HashSet<OutPoint>) {
        *self.jobs.lock().unwrap() = (spent, lands);
    }

    /// Whether a payment made here lately spent one of `coins`.
    pub fn paid(&self, coins: &[OutPoint]) -> bool {
        self.sent.lock().unwrap().iter().any(|s| s.spent.iter().any(|o| coins.contains(o)))
    }

    /// The coins an inscription may be paid from: in a block, and carrying no inscription, token or dune by the word of
    /// every arcade asked (a second one when there is one that can say). With one arcade's word only, none as small as
    /// those such things sit on (`small`). Also how many arcades said so.
    pub fn clean_coins(&self, mesh: &Mesh, key: &str, from: &str, small: u64) -> Result<(Vec<Utxo>, usize), String> {
        self.clean_coins_of(mesh, key, &[from.to_string()], small)
    }

    /// [`Wallet::clean_coins`] for several of this wallet's addresses on `key` at once (a payment from every address
    /// type). Every coin also has its value proved ([`Wallet::prove`]).
    pub fn clean_coins_of(&self, mesh: &Mesh, key: &str, addrs: &[String], small: u64) -> Result<(Vec<Utxo>, usize), String> {
        let ask = json!({"do": "coins", "chain": key, "addresses": addrs});
        let (mut lists, mut why) = (Vec::new(), String::new());
        for (_, r) in mesh.each(&ask, &[], 3) {
            let got = r.and_then(|r| r.json()).and_then(|v| {
                let mut all = Vec::new();
                for a in addrs {
                    all.extend(self.ours(listed(&v["addresses"][a.as_str()])?, key, a));
                }
                Ok(all)
            });
            match got {
                Ok(l) => lists.push(l),
                Err(e) => why = e,
            }
        }
        if lists.is_empty() {
            return Err(format!("couldn't read your coins: {why}"));
        }
        // (A send of several types names one address; what it spent of the others goes too.)
        let (own, spent) = {
            let sent = self.sent.lock().unwrap();
            let mine = sent.iter().filter(|s| s.chain == key && s.at.elapsed() < SENT_FRESH);
            let own: HashSet<OutPoint> = mine.clone().flat_map(|s| s.back.iter().map(|b| b.outpoint)).collect();
            let spent: HashSet<OutPoint> = sent.iter().filter(|s| s.chain == key && addrs.contains(&s.from)).flat_map(|s| s.spent.iter().copied()).collect();
            (own, spent)
        };
        let coins: Vec<Utxo> = agreed(&lists, small, &own).into_iter().filter(|u| !spent.contains(&u.outpoint)).collect();
        Ok((self.prove(mesh, key, coins, lists.len())?, lists.len()))
    }

    /// Coins with each Legacy coin's value and script read from its own previous transaction (an arcade's
    /// `explorer.raw_txs`), which must hash to the coin's txid: a Legacy signature doesn't cover the value it spends, so
    /// an arcade that gave a smaller value would turn the rest into fee (security review AB-02). A different value is an
    /// error and nothing is signed. Change of this browser's own payments is known already, and so is every coin proved
    /// once. A coin that can't be proved (explorer reads need an @name) is kept only when at least two arcades gave the
    /// same value for it, or on ARCADE, where the @name's own claim is paid.
    pub(crate) fn prove(&self, mesh: &Mesh, key: &str, coins: Vec<Utxo>, agreeing: usize) -> Result<Vec<Utxo>, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let Some(p) = tx_params(c) else { return Ok(coins) };
        let own: HashSet<OutPoint> = self.sent.lock().unwrap().iter().filter(|s| s.chain == key).flat_map(|s| s.back.iter().map(|b| b.outpoint)).collect();
        let mut need: Vec<arcade_chain::Hash256> = Vec::new();
        {
            let known = self.proven.lock().unwrap();
            let mut by_value: Vec<&Utxo> = coins.iter().filter(|u| legacy(&u.script) && !own.contains(&u.outpoint) && !known.contains_key(&u.outpoint)).collect();
            by_value.sort_by(|a, b| b.value.cmp(&a.value));
            for u in by_value {
                if !need.contains(&u.outpoint.txid) && need.len() < PROVE_MOST {
                    need.push(u.outpoint.txid);
                }
            }
        }
        // (Four at a time: an arcade lending a chain fetches at most four blocks for one answer.)
        for part in need.chunks(4) {
            let ask = json!({"do": "x", "chain": key, "cmd": "explorer.raw_txs", "req": {"txids": part.iter().map(|h| h.to_hex()).collect::<Vec<_>>()}});
            let Ok(v) = mesh.ask(ask, Vec::new()).and_then(|r| r.json()) else { continue };
            for t in v["txs"].as_array().into_iter().flatten() {
                let Some(raw) = t["hex"].as_str().and_then(|h| hex::decode(h).ok()) else { continue };
                let Ok(tx) = arcade_chain::Tx::parse_with(&raw, &p.format) else { continue };
                // (The txid is the hash of these bytes: only the transaction asked for can match.)
                if !part.contains(&tx.txid) {
                    continue;
                }
                let mut known = self.proven.lock().unwrap();
                for u in coins.iter().filter(|u| u.outpoint.txid == tx.txid) {
                    if let Some(o) = tx.outputs.get(u.outpoint.vout as usize) {
                        known.insert(u.outpoint, (o.value, o.script_pubkey.clone()));
                    }
                }
            }
        }
        let known = self.proven.lock().unwrap();
        let mut out = Vec::with_capacity(coins.len());
        for u in coins {
            if !legacy(&u.script) || own.contains(&u.outpoint) {
                out.push(u);
                continue;
            }
            match known.get(&u.outpoint) {
                Some((v, s)) if *v == u.value && *s == u.script => out.push(u),
                Some((v, _)) => {
                    return Err(format!(
                        "an arcade gave the wrong value for one of your coins ({} instead of {}), so nothing was signed. Try again in a moment; if it keeps happening, an arcade you're linked to is giving false answers",
                        fmt_amount(u.value),
                        fmt_amount(*v)
                    ))
                }
                None if agreeing >= 2 || matches!(key, "arc" | "arctest") => out.push(u),
                None => {}
            }
        }
        Ok(out)
    }

    /// What address `from` can spend on chain `key` now, and how much more is waiting for a block.
    pub fn free(&self, mesh: &Mesh, key: &str, from: &str) -> Result<(u64, u64), String> {
        let coins = self.all_coins(mesh, key, from)?;
        let sum = |waiting: bool| coins.iter().filter(|c| c.waiting == waiting && (c.free || waiting)).map(|c| c.coin.value).sum();
        Ok((sum(false), sum(true)))
    }

    /// What address `from` of this wallet has on chain `key`, and how much of it is waiting to confirm.
    pub fn balance(&self, mesh: &Mesh, key: &str, from: &str) -> Result<(u64, u64), String> {
        // (The balance is what is in a block. Change still waiting is told apart and not counted in: an arcade can go on
        // listing change that never confirms, and a phone showed 83 DOGE for 30, 22 Dec 2026.)
        let coins = self.all_coins(mesh, key, from)?;
        Ok((coins.iter().filter(|c| !c.waiting).map(|c| c.coin.value).sum(), coins.iter().filter(|c| c.waiting).map(|c| c.coin.value).sum()))
    }

    /// The coins of `from`; for one of the 12 words' own addresses on a chain with several address types, every
    /// type's (V1: the balance counts every type).
    fn all_coins(&self, mesh: &Mesh, key: &str, from: &str) -> Result<Vec<Coin>, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        if kinds_of(c).len() > 1 {
            let own = self.peek(|o| o.own_kinds(c))?;
            if own.iter().any(|(_, a)| a == from) {
                return self.coins_of(mesh, key, &own.into_iter().map(|x| x.1).collect::<Vec<_>>());
            }
        }
        self.coins(mesh, key, from)
    }

    /// The coins of several of this wallet's addresses on `key`, asked at once, with this browser's payments from any
    /// of them taken in.
    fn coins_of(&self, mesh: &Mesh, key: &str, addrs: &[String]) -> Result<Vec<Coin>, String> {
        let v = mesh.ask(json!({"do": "coins", "chain": key, "addresses": addrs}), Vec::new())?.json()?;
        let mut all = Vec::new();
        for a in addrs {
            all.extend(self.ours(listed(&v["addresses"][a.as_str()])?, key, a));
        }
        // (A send of several types names one address; what it spent of the others goes too.)
        let sent = self.sent.lock().unwrap();
        all.retain(|c| !sent.iter().any(|s| s.chain == key && addrs.contains(&s.from) && s.spent.contains(&c.coin.outpoint)));
        Ok(all)
    }

    /// Each address type's balance on `key` (the 12 words' own), and how much of each is waiting.
    pub fn kind_balances(&self, mesh: &Mesh, key: &str) -> Result<Value, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let own = self.peek(|o| o.own_kinds(c))?;
        let coins = self.coins_of(mesh, key, &own.iter().map(|x| x.1.clone()).collect::<Vec<_>>())?;
        let p = c.p.ok_or("not a chain with address types")?;
        let mut out = Map::new();
        for (k, a) in own {
            let script = arcade_ledger::address::script_for_address(p, &a).unwrap_or_default();
            let mine: Vec<&Coin> = coins.iter().filter(|x| x.coin.script == script).collect();
            let (b, w): (u64, u64) = (mine.iter().filter(|x| !x.waiting).map(|x| x.coin.value).sum(), mine.iter().filter(|x| x.waiting).map(|x| x.coin.value).sum());
            out.insert(k.id().into(), json!({"balance": b, "amount": fmt_amount(b), "waiting": if w > 0 { json!(fmt_amount(w)) } else { Value::Null }}));
        }
        Ok(Value::Object(out))
    }

    /// A payment from the 12 words' own addresses on a chain with several address types, as Arcade V1 sends
    /// (arcaded coinsend.rs own_spend): the coins of the type shown, or of every type with `all_kinds`, each signed by
    /// its own key (arcade_wallet tx::sign_keys: legacy, BIP143 SegWit, BIP341 Taproot key path), the change back to
    /// the type shown, and every input checked (tx::verify_keyhash) before it is sent.
    pub fn pay_kinds(&self, mesh: &Mesh, key: &str, to: &str, value: u64, all_kinds: bool, go: Option<u64>) -> Result<Value, String> {
        let c = chain(key).ok_or("not a chain this wallet has")?;
        let p = c.p.ok_or("not a chain the browser sends on")?;
        let (pref, own, ks) = self.with(|o| {
            let ks = kinds_of(c).iter().map(|k| o.kind_key(c, *k)).collect::<Result<Vec<_>, String>>()?;
            Ok((o.pref(c), o.own_kinds(c)?, ks))
        })?;
        let change_addr = own.iter().find(|(k, _)| *k == pref).map(|x| x.1.clone()).ok_or("no address of that type")?;
        let script = |a: &str| arcade_ledger::address::script_for_address(p, a.trim()).ok_or_else(|| format!("{a} is not a {} address", c.name));
        let (to_script, change) = (script(to)?, script(&change_addr)?);
        let (per_kb, dust) = fee_rules(mesh, p, key)?;
        if value < dust.max(1) {
            return Err(format!("an amount is below {}'s smallest output", c.name));
        }
        let addrs: Vec<String> = own.iter().filter(|(k, _)| all_kinds || *k == pref).map(|x| x.1.clone()).collect();
        let (coins, checked) = self.clean_coins_of(mesh, key, &addrs, crate::inscribe::SMALL)?;
        let tx = arcade_wallet::tx::build_send_outputs(p, &[(&to_script[..], value)], &ks, &coins, &change, per_kb, dust, now() as u32).map_err(|e| {
            if !all_kinds && own.len() > 1 { format!("{e} (only the {} address's coins are spent: tick \"Spend from every address type\" to use the others)", pref.label()) } else { e }
        })?;
        let spent_coins: Vec<Utxo> = tx.inputs.iter().map(|i| coins.iter().find(|u| u.outpoint == i.prevout).cloned().ok_or("a coin that isn't ours")).collect::<Result<_, _>>()?;
        if !arcade_wallet::tx::verify_keyhash(p, &tx, &spent_coins) {
            return Err("the payment didn't check, so it wasn't sent".into());
        }
        let have: u64 = spent_coins.iter().map(|u| u.value).sum();
        let back = tx.outputs.iter().enumerate().filter(|(_, o)| o.script_pubkey == change);
        let note = Sent {
            chain: key.into(),
            from: change_addr,
            at: Instant::now(),
            spent: spent_coins.iter().map(|u| u.outpoint).collect(),
            back: back.map(|(i, o)| Utxo { outpoint: OutPoint { txid: tx.txid, vout: i as u32 }, value: o.value, script: change.clone() }).collect(),
        };
        let plan = Plan { hex: hex::encode(&tx.raw), txid: tx.txid.to_hex(), fee: have.saturating_sub(tx.outputs.iter().map(|o| o.value).sum()), sent: value, note, checked };
        self.finish(mesh, key, plan, go, json!({"kind": pref.id()}))
    }
}

/// The coins and outputs that pay `specs`, the fee, and `more` on top of it (a blob's own fee): planned as one more
/// output, then left out, so it goes to the fee.
pub(crate) fn spend(p: &ChainParams, mut specs: Vec<TxOutSpec>, pk: &PublicKey, coins: &[Utxo], per_kb: u64, dust: u64, more: u64) -> Result<(Vec<Utxo>, Vec<TxOutSpec>), String> {
    let at = specs.len();
    if more > 0 {
        specs.push(TxOutSpec { value: more, script: Vec::new() });
    }
    let (chosen, mut outs) = arcade_wallet::tx::plan_spend(p, specs, pk, coins, per_kb, dust).map_err(|e| e.to_string())?;
    if more > 0 {
        outs.remove(at);
    }
    Ok((chosen, outs))
}

/// Coins named "txid:vout" (a page's or the wallet panel's), each once.
pub fn parse_coins(coins: &[String]) -> Result<Vec<OutPoint>, String> {
    let bad = |c: &str| format!("{c:?} isn't a coin: \"txid:vout\", from getCoins");
    coins
        .iter()
        .map(|c| {
            let (t, v) = c.trim().split_once(':').ok_or_else(|| bad(c))?;
            Ok(OutPoint { txid: arcade_chain::Hash256::from_hex(t).map_err(|_| bad(c))?, vout: v.parse().map_err(|_| bad(c))? })
        })
        .collect()
}

/// The most coins one split makes.
pub const SPLIT_MOST: u64 = 25;
/// The least each split coin may be: 1 DOGE (smaller ones cost more in fees than they're worth to a game).
pub const SPLIT_LEAST: u64 = 100_000_000;
/// The most coins one split joins.
pub const SPLIT_INPUTS_MOST: usize = 20;

/// Splitting is on every chain the wallet sends coins on, ARCADE too (the coins of its own Legacy address).
fn split_chain(key: &str) -> Result<(), String> {
    if chain(key).and_then(tx_params).is_some() { Ok(()) } else { Err("coins can't be split on this chain".into()) }
}

/// The least each split coin may be on `key`: 1 DOGE on Dogecoin (as before), else ten times the chain's dust, so no
/// coin is too small to spend.
pub fn split_least(key: &str) -> u64 {
    match key {
        "doge" | "dogetest" => SPLIT_LEAST,
        _ => chain(key).and_then(tx_params).map(|p| crate::inscribe::dust(p) * 10).unwrap_or(SPLIT_LEAST),
    }
}

/// A split of `k` coins worth `value` into `n` at `per_kb`: its network fee (`k` P2PKH inputs, `n` P2PKH outputs, under
/// the chain's own fee rule, as every payment here: Dogecoin's by the started kB), and each coin's value (0 if they
/// can't pay the fee).
pub fn split_sums(p: &ChainParams, value: u64, k: u64, n: u64, per_kb: u64) -> (u64, u64) {
    let size = 10 + 148 * k + 34 * n;
    let fee = arcade_wallet::tx::fee_for_size(p, size, per_kb);
    (fee, value.saturating_sub(fee) / n)
}

/// The split transaction itself: `ins` (P2PKH coins of `own`, signed by `key`) into `n` coins to `own`, equal but for
/// the last, which takes what rounding leaves. Checked input by input before it is handed back: (it, its fee, each).
pub fn split_tx(p: &ChainParams, ins: &[Utxo], n: u64, per_kb: u64, key: &SecretKey, own: &[u8], time: u32) -> Result<(arcade_chain::Tx, u64, u64), String> {
    if ins.iter().any(|u| u.script != own) {
        return Err("every coin split must be on this wallet's own address".into());
    }
    let value: u64 = ins.iter().map(|u| u.value).sum();
    let (fee, each) = split_sums(p, value, ins.len() as u64, n, per_kb);
    let least = split_least(p.key);
    if each < least {
        return Err(format!("each coin would be {} {{unit}}: split into fewer, or add coins, so each is at least {}", fmt_amount(each), fmt_amount(least)));
    }
    let outs: Vec<TxOutSpec> = (0..n).map(|i| TxOutSpec { value: if i + 1 == n { value - fee - each * (n - 1) } else { each }, script: own.to_vec() }).collect();
    let tx = arcade_wallet::tx::sign_p2pkh(p, ins, &outs, key, time);
    arcade_wallet::verify::all(p, &tx, ins).map_err(|(i, e)| format!("the split didn't check out at input {i} ({e:?}): nothing was sent"))?;
    Ok((tx, fee, each))
}

/// Every address a card can show, in Arcade's order (walletproofs.rs every_signer): this wallet's on each coin, then
/// Every address a card can show, with its key: (coin, address, key, compressed).
fn signers(o: &Open) -> Result<Vec<(String, String, SecretKey, bool)>, String> {
    let mut out = Vec::new();
    for c in params::ALL_CHAINS.iter().filter_map(|p| chain(p.key)) {
        out.push((c.key.to_string(), o.address(c)?, o.key(c)?, true));
    }
    for m in &o.more {
        if !out.iter().any(|(c, a, ..)| c == m.c.key && *a == m.address) {
            out.push((m.c.key.to_string(), m.address.clone(), m.key, m.compressed));
        }
    }
    Ok(out)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// How long this browser's own payments are taken into its coin lists (well past a block or a few).
const SENT_KEEP: std::time::Duration = std::time::Duration::from_secs(2 * 3600);

/// A payment made here: what it spent and what came back to the same address.
#[derive(Clone)]
struct Sent {
    chain: String,
    from: String,
    at: std::time::Instant,
    spent: Vec<OutPoint>,
    back: Vec<Utxo>,
}

#[derive(Clone)]
struct Coin {
    coin: Utxo,
    waiting: bool,
    /// May be spent (not holding an inscription, not a reward too young).
    free: bool,
}

/// An arcade's coin list for one address (tx.coins), each coin once: one that just confirmed can be in its blocks and
/// still in its pool.
fn listed(a: &Value) -> Result<Vec<Coin>, String> {
    let bad = || "a bad coin list".to_string();
    let script = hex::decode(a["script"].as_str().unwrap_or("")).map_err(|_| bad())?;
    let mut out: Vec<Coin> = Vec::new();
    for (list, waiting, free) in [("confirmed", false, true), ("immature", true, false), ("held_back", false, false), ("unconfirmed", true, true)] {
        for u in a[list].as_array().into_iter().flatten() {
            let txid = arcade_chain::Hash256::from_hex(u["txid"].as_str().unwrap_or("")).map_err(|_| bad())?;
            let outpoint = OutPoint { txid, vout: u["vout"].as_u64().ok_or_else(bad)? as u32 };
            if out.iter().any(|c| c.coin.outpoint == outpoint) {
                continue;
            }
            // (A held back coin has no height while it waits.)
            let waiting = waiting || list == "held_back" && !u["height"].is_u64();
            out.push(Coin { coin: Utxo { outpoint, value: u["value"].as_u64().unwrap_or(0), script: script.clone() }, waiting, free });
        }
    }
    Ok(out)
}

/// How long a payment made here is taken in on top of what an arcade lists: long enough for the arcades to hear of
/// it. After that the arcade's own list is the word (it lists a waiting transaction's change itself); a payment it
/// doesn't know by then was dropped, and its change never came (counted on, it made balances climb, 22 Dec 2026).
const SENT_FRESH: std::time::Duration = std::time::Duration::from_secs(120);
/// At most this many transactions are read to prove coins' values for one payment ([`Wallet::prove`]).
const PROVE_MOST: usize = 64;

/// `coins` with the payments `sent` (oldest first) taken in: only fresh ones, and of payments spending the same coin
/// only the newest (only one of them can ever be in a block).
fn with_sent<'a>(mut coins: Vec<Coin>, sent: impl Iterator<Item = &'a Sent>) -> Vec<Coin> {
    let mut taken: HashSet<OutPoint> = HashSet::new();
    let mut sent: Vec<&Sent> = sent.collect::<Vec<_>>().into_iter().rev().filter(|s| s.at.elapsed() < SENT_FRESH && s.spent.iter().all(|o| taken.insert(*o))).collect();
    sent.reverse();
    for s in &sent {
        // (Change listed already stays as the arcade has it: confirmed, once it is.)
        for b in &s.back {
            if !coins.iter().any(|c| c.coin.outpoint == b.outpoint) {
                coins.push(Coin { coin: b.clone(), waiting: true, free: true });
            }
        }
    }
    coins.retain(|c| !sent.iter().any(|s| s.spent.contains(&c.coin.outpoint)));
    coins
}

/// The coins every list has as confirmed and free; with one list only, none up to `small`.
/// (Every list must give the coin the same value and script too: AB-02. Change of this browser's own payments, `own`,
/// may be spent before it is in a block, as before.)
fn agreed(lists: &[Vec<Coin>], small: u64, own: &HashSet<OutPoint>) -> Vec<Utxo> {
    let ok = |l: &Vec<Coin>, u: &Utxo| l.iter().any(|c| c.coin.outpoint == u.outpoint && c.coin.value == u.value && c.coin.script == u.script && c.free && (!c.waiting || own.contains(&u.outpoint)));
    lists
        .first()
        .into_iter()
        .flatten()
        .filter(|c| lists.iter().all(|l| ok(l, &c.coin)) && (lists.len() > 1 || c.coin.value > small || own.contains(&c.coin.outpoint)))
        .map(|c| c.coin.clone())
        .collect()
}

/// An address of this wallet and its key, to sign one transaction.
pub(crate) struct Signer {
    pub c: &'static WChain,
    pub p: &'static ChainParams,
    pub key: SecretKey,
    pub from: String,
    pub own: Vec<u8>,
}

impl Signer {
    pub fn plan(&self, t: &arcade_chain::Tx, ins: &[Utxo], fee: u64) -> Plan {
        // (Only its change is free to spend again: an output as small as a dune's may hold some.)
        let back = t.outputs.iter().enumerate().filter(|(_, o)| o.script_pubkey == self.own && o.value > crate::inscribe::POSTAGE);
        let note = Sent {
            chain: self.c.key.into(),
            from: self.from.clone(),
            at: Instant::now(),
            spent: ins.iter().map(|u| u.outpoint).collect(),
            back: back.map(|(i, o)| Utxo { outpoint: OutPoint { txid: t.txid, vout: i as u32 }, value: o.value, script: self.own.clone() }).collect(),
        };
        Plan { hex: hex::encode(&t.raw), txid: t.txid.to_hex(), fee, sent: 0, note, checked: 0 }
    }

    /// [`Signer::plan`], with outputs `keep` never counted as change to spend (hdplay.rs: a bought crate's coin).
    pub fn plan_except(&self, t: &arcade_chain::Tx, ins: &[Utxo], fee: u64, keep: &[usize]) -> Plan {
        let mut p = self.plan(t, ins, fee);
        p.note.back.retain(|u| !keep.contains(&(u.outpoint.vout as usize)));
        p
    }
}

pub struct Plan {
    note: Sent,
    pub hex: String,
    pub txid: String,
    pub fee: u64,
    pub sent: u64,
    /// How many arcades agreed on the coins it spends (0: not told).
    pub checked: usize,
}

/// New words for a new wallet.
pub fn new_words() -> String {
    keys::new_phrase()
}

/// Checks typed words; the text to store for them (Arcade's default key scheme).
pub fn check_words(words: &str, standard: bool) -> Result<String, String> {
    let w = keys::check_phrase(words).map_err(|e| e.to_string())?;
    Ok(keys::stored_phrase(&w, if standard { Paths::Standard } else { Paths::Shared }))
}

/// Amount text ("1.5") in units of 1e-8.
pub fn parse_amount(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let (w, f) = s.split_once('.').unwrap_or((s, ""));
    if w.is_empty() && f.is_empty() || f.len() > 8 || !w.chars().chain(f.chars()).all(|c| c.is_ascii_digit()) {
        return Err(format!("{s} is not an amount"));
    }
    let whole: u64 = if w.is_empty() { 0 } else { w.parse().map_err(|_| "too much".to_string())? };
    let frac: u64 = format!("{f:0<8}").parse().unwrap_or(0);
    whole.checked_mul(100_000_000).and_then(|x| x.checked_add(frac)).ok_or("too much".into())
}

/// A kept balance as shown before the mesh is asked again: what was waiting to confirm back out of it. (What was
/// waiting may never have come; the mesh says what did. Counted on, it made a phone show 113 DOGE for 30, 22 Dec 2026.)
pub fn settled(v: &Value) -> Value {
    let mut v = v.clone();
    if v["sure"] == true {
        // (Kept since the balance stopped counting what waits: what was in a block, as it is.)
        v["waiting"] = Value::Null;
        return v;
    }
    let (Some(a), Some(w)) = (v["amount"].as_str().and_then(|x| parse_amount(x).ok()), v["waiting"].as_str().and_then(|x| parse_amount(x).ok())) else { return v };
    let b = a.saturating_sub(w);
    v["amount"] = json!(fmt_amount(b));
    if v.get("balance").is_some() {
        v["balance"] = json!(b);
    }
    v["waiting"] = Value::Null;
    v
}

pub fn fmt_amount(v: u64) -> String {
    let s = format!("{}.{:08}", v / 100_000_000, v % 100_000_000);
    let t = s.trim_end_matches('0');
    t.strip_suffix('.').unwrap_or(t).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_after_takes_only_the_choices() {
        for bad in [0, 1, 14, 61, 1000] {
            assert!(set_lock_after(bad).is_err());
        }
        for m in LOCK_CHOICES {
            set_lock_after(m).unwrap();
            assert_eq!(lock_after(), Duration::from_secs(m * 60));
        }
        set_lock_after(15).unwrap();
    }

    #[test]
    fn a_split_pays_its_fee_from_the_coin() {
        let p = &params::DOGECOIN_MAIN;
        // 100 DOGE into 25 at 0.01 DOGE/kB: 10 + 148 + 850 = 1,008 bytes, two started kB, so 0.02 DOGE; 3.9992 DOGE each.
        assert_eq!(split_sums(p, 10_000_000_000, 1, 25, 1_000_000), (2_000_000, 399_920_000));
        // Into 2: 226 bytes, one started kB.
        assert_eq!(split_sums(p, 500_000_000, 1, 2, 1_000_000), (1_000_000, 249_500_000));
        // Five coins joined into 25: 10 + 740 + 850 = 1,600 bytes, still two started kB.
        assert_eq!(split_sums(p, 10_000_000_000, 5, 25, 1_000_000).0, 2_000_000);
        // A coin that can't pay the fee: nothing each.
        assert_eq!(split_sums(p, 1_000, 1, 5, 1_000_000).1, 0);
        assert!(split_chain("doge").is_ok() && split_chain("dogetest").is_ok() && split_chain("pep").is_ok() && split_chain("btc").is_ok() && split_chain("ltc").is_ok());
        assert!(split_chain("arc").is_ok() && split_chain("arctest").is_ok() && split_chain("nope").is_err());
        assert_eq!((split_least("doge"), split_least("btc"), split_least("ltc"), split_least("pep")), (100_000_000, 5_460, 54_600, 10_000_000));
    }

    /// A dry run of the split as the wallet signs it: one coin, and three joined; every input checks, the values add up,
    /// every output is ours; too small, someone else's coin.
    #[test]
    fn a_split_is_signed_and_checks_out() {
        let p = &params::DOGECOIN_MAIN;
        let key = SecretKey::from_slice(&[7u8; 32]).unwrap();
        let pk = PublicKey::from_secret_key(SECP256K1, &key);
        let addr = keys::p2pkh_address(&pk, p.p2pkh_version);
        let own = arcade_ledger::address::script_for_address(p, &addr).unwrap();
        let coin = |b: u8, value: u64| Utxo { outpoint: OutPoint { txid: arcade_chain::Hash256([b; 32]), vout: b as u32 }, value, script: own.clone() };
        for ins in [vec![coin(1, 4_203_500_000)], vec![coin(1, 1_500_000_000), coin(2, 700_000_000), coin(3, 250_000_000)]] {
            let (tx, fee, each) = split_tx(p, &ins, 10, 1_000_000, &key, &own, 1_800_000_000).unwrap();
            assert_eq!(tx.inputs.len(), ins.len());
            assert_eq!(tx.inputs.iter().map(|i| i.prevout).collect::<Vec<_>>(), ins.iter().map(|u| u.outpoint).collect::<Vec<_>>());
            assert_eq!(tx.outputs.len(), 10);
            assert!(tx.outputs.iter().all(|o| o.script_pubkey == own));
            assert!(tx.outputs[..9].iter().all(|o| o.value == each) && tx.outputs[9].value >= each && tx.outputs[9].value - each < 10);
            assert_eq!(fee + tx.outputs.iter().map(|o| o.value).sum::<u64>(), ins.iter().map(|u| u.value).sum::<u64>());
            assert!(each >= SPLIT_LEAST && fee == 1_000_000, "{fee} {each}");
        }
        // 1.5 DOGE can't make 2 coins of 1 DOGE; three such coins together can.
        assert!(split_tx(p, &[coin(4, 150_000_000)], 2, 1_000_000, &key, &own, 0).unwrap_err().contains("at least 1"));
        assert!(split_tx(p, &[coin(4, 150_000_000), coin(5, 150_000_000), coin(6, 150_000_000)], 4, 1_000_000, &key, &own, 0).is_ok());
        // A coin of another address isn't ours to split.
        let mut other = coin(8, 900_000_000);
        other.script = arcade_ledger::address::script_for_address(p, &keys::p2pkh_address(&PublicKey::from_secret_key(SECP256K1, &SecretKey::from_slice(&[9u8; 32]).unwrap()), p.p2pkh_version)).unwrap();
        assert!(split_tx(p, &[coin(1, 900_000_000), other], 2, 1_000_000, &key, &own, 0).is_err());
    }

    #[test]
    fn a_kept_balance_opens_without_what_was_waiting() {
        let v = settled(&json!({"amount": "113.4053577", "balance": 11_340_535_770u64, "waiting": "82.6653952", "at": 1}));
        assert_eq!((v["amount"].as_str(), v["balance"].as_u64(), v["waiting"].is_null(), v["at"].as_u64()), (Some("30.7399625"), Some(3_073_996_250), true, Some(1)));
        assert_eq!(settled(&json!({"amount": "5", "waiting": null})), json!({"amount": "5", "waiting": null}));
        assert_eq!(settled(&json!({"amount": "30.7", "waiting": "52", "sure": true})), json!({"amount": "30.7", "waiting": null, "sure": true}));
    }

    #[test]
    fn a_coin_one_arcade_holds_back_is_never_spent() {
        let c = |n: u8, value: u64, waiting: bool, free: bool| Coin { coin: Utxo { outpoint: OutPoint { txid: arcade_chain::Hash256([n; 32]), vout: 0 }, value, script: vec![] }, waiting, free };
        let a = vec![c(1, 5_000_000, false, true), c(2, 5_000_000, false, true), c(3, 100_000, false, true), c(4, 5_000_000, true, true), c(5, 9, false, true)];
        let b = vec![c(1, 5_000_000, false, true), c(2, 5_000_000, false, false), c(3, 100_000, false, true), c(4, 5_000_000, false, true)];
        let ns = |v: Vec<Utxo>| v.iter().map(|u| u.outpoint.txid.0[0]).collect::<Vec<_>>();
        let none = HashSet::new();
        assert_eq!(ns(agreed(&[a.clone(), b.clone()], 1_000_000, &none)), [1, 3]);
        // One arcade's word: not the small ones either.
        assert_eq!(ns(agreed(&[a.clone()], 1_000_000, &none)), [1, 2]);
        assert!(agreed(&[], 0, &none).is_empty());
        // Two arcades giving one coin different values: not spent (AB-02).
        let mut lie = b.clone();
        lie[0].coin.value = 4_000_000;
        assert_eq!(ns(agreed(&[a.clone(), lie], 1_000_000, &none)), [3]);
        // This browser's own change, still waiting: spendable when every arcade lists it.
        let own: HashSet<OutPoint> = [a[3].coin.outpoint].into_iter().collect();
        let mut b4 = b.clone();
        b4[3].waiting = true;
        assert_eq!(ns(agreed(&[a.clone(), b4], 1_000_000, &own)), [1, 3, 4]);
    }

    #[test]
    fn a_payment_tried_twice_or_gone_stale_adds_nothing() {
        let op = |n: u8| OutPoint { txid: arcade_chain::Hash256::from_hex(&format!("{n:064x}")).unwrap(), vout: 0 };
        let coin = |n: u8, v: u64| Coin { coin: Utxo { outpoint: op(n), value: v, script: vec![1] }, waiting: false, free: true };
        let note = |spent: u8, back: u8, v: u64, ago: u64| Sent { chain: "doge".into(), from: "D".into(), at: Instant::now() - Duration::from_secs(ago), spent: vec![op(spent)], back: vec![Utxo { outpoint: op(back), value: v, script: vec![1] }] };
        let total = |c: &[Coin]| c.iter().map(|c| c.coin.value).sum::<u64>();
        // Two tries spending the same coin: one change counts, not both.
        let tries = [note(1, 10, 90, 5), note(1, 11, 90, 3)];
        assert_eq!(total(&with_sent(vec![coin(1, 100)], tries.iter())), 90);
        // A payment the arcades never heard of, minutes on: the arcade's list as it is.
        let stale = [note(1, 12, 90, 600)];
        assert_eq!(total(&with_sent(vec![coin(1, 100)], stale.iter())), 100);
    }

    #[test]
    fn coins_count_once_and_own_payments_are_taken_in() {
        let id = |n: u8| format!("{n:02x}").repeat(32);
        let op = |n: u8, v: u32| OutPoint { txid: arcade_chain::Hash256::from_hex(&id(n)).unwrap(), vout: v };
        let sum = |c: &[Coin]| (c.iter().map(|c| c.coin.value).sum::<u64>(), c.iter().filter(|c| c.waiting).map(|c| c.coin.value).sum::<u64>());
        // One coin in the blocks and still in the pool: once.
        let l = listed(&json!({"script": "51", "confirmed": [{"txid": id(1), "vout": 1, "value": 899, "height": 5}], "unconfirmed": [{"txid": id(1), "vout": 1, "value": 899}], "held_back": [{"txid": id(2), "vout": 0, "value": 1, "height": 4}]})).unwrap();
        assert_eq!((l.len(), sum(&l)), (2, (900, 0)));
        let pay = |spent: OutPoint, back: OutPoint, value| Sent { chain: "doge".into(), from: "D".into(), at: std::time::Instant::now(), spent: vec![spent], back: vec![Utxo { outpoint: back, value, script: vec![0x51] }] };
        let (a, b) = (pay(op(1, 1), op(3, 1), 700), pay(op(3, 1), op(4, 1), 600));
        // An arcade that hasn't heard of the payment, one that lists nothing for now, one that has its change.
        assert_eq!(sum(&with_sent(l.clone(), [&a].into_iter())), (701, 700));
        assert_eq!(sum(&with_sent(Vec::new(), [&a].into_iter())), (700, 700));
        let done = listed(&json!({"script": "51", "confirmed": [{"txid": id(3), "vout": 1, "value": 700, "height": 6}]})).unwrap();
        assert_eq!(sum(&with_sent(done, [&a].into_iter())), (700, 0));
        // A second payment spends the first one's change, confirmed or not.
        assert_eq!(sum(&with_sent(l, [&a, &b].into_iter())), (601, 600));
        let last = listed(&json!({"script": "51", "confirmed": [{"txid": id(4), "vout": 1, "value": 600, "height": 7}]})).unwrap();
        assert_eq!(sum(&with_sent(last, [&a, &b].into_iter())), (600, 0));
    }

    /// The browser's @name claim on ARCADE (lib.rs wallet_claim_tag: an "arcd" + claim record data output, spent
    /// through plan's plan_spend + sign_p2pkh) is byte for byte the transaction Arcade's own claim builder makes.
    #[test]
    fn arcade_claim_is_the_nodes() {
        for p in [&*ARC_TEST, &*ARC_MAIN] {
            claim_matches(p);
        }
        assert!(keys::p2pkh_address(&PublicKey::from_secret_key(SECP256K1, &SecretKey::from_slice(&[7u8; 32]).unwrap()), ARC_MAIN.p2pkh_version).starts_with('A'));
    }

    fn claim_matches(arc: &'static ChainParams) {
        use arcade_wallet::tx::{build_claim, op_return, plan_spend, sign_p2pkh, TxOutSpec, Utxo};
        let k = SecretKey::from_slice(&[7u8; 32]).unwrap();
        let pk = PublicKey::from_secret_key(SECP256K1, &k);
        let script = arcade_ledger::address::p2pkh_script(&arcade_ledger::address::hash160(&pk.serialize()));
        let coins = vec![Utxo { outpoint: arcade_chain::OutPoint { txid: arcade_chain::Hash256::from_hex(&"ab".repeat(32)).unwrap(), vout: 1 }, value: 500_000_000, script }];
        let (fee, dust, time) = (1_000_000, 1_000_000, 1_797_320_000);
        let payload = arcade_ledger::tags::claim_payload("examplename");
        assert_eq!(arcade_ledger::tags::parse(&payload), Some(Ok(arcade_ledger::tags::TagOp::Claim("examplename".into()))));
        let node = build_claim(arc, &payload, &k, &coins, fee, dust, time).unwrap();
        let mut data = arcade_ledger::extract::MARKER.to_vec();
        data.extend_from_slice(&payload);
        let (chosen, outs) = plan_spend(arc, vec![TxOutSpec { value: 0, script: op_return(&data) }], &pk, &coins, fee, dust).unwrap();
        let ours = sign_p2pkh(arc, &chosen, &outs, &k, time);
        assert_eq!(hex::encode(&ours.raw), hex::encode(&node.raw));
        // The address it's paid from (and owns the name): ARCADE's form, as Arcade shows it.
        assert!(keys::p2pkh_address(&pk, ARC_MAIN.p2pkh_version).starts_with('A'));
    }

    const WORDS: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn balances_and_added_wallets_are_kept_for_this_wallet_only() {
        let d = std::env::temp_dir().join(format!("abv-more-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let w = Wallet::default();
        w.unlock(WORDS).unwrap();
        w.keep_balance(&d, "doge", &json!({"amount": "5", "waiting": null, "tokens": [{"tick": "arca"}]})).unwrap();
        w.keep_balance(&d, "doge", &json!({"amount": "6", "waiting": null, "tokens": null})).unwrap();
        let k = SecretKey::from_slice(&[9u8; 32]).unwrap();
        let doge = chain("doge").unwrap();
        let m = read_secret(doge, &keys::wif(&k, doge.p.unwrap().wif_version), "legacy", "cold").unwrap().remove(0).1;
        let addr = m.address.clone();
        w.add_more(&d, m.clone()).unwrap();
        assert!(w.add_more(&d, m).is_err(), "once");
        w.hide(&d, "pep", "Pxyz", true).unwrap();
        // Locked and opened again.
        let w = Wallet::default();
        w.unlock(WORDS).unwrap();
        w.load(&d);
        let b = w.balances().unwrap();
        assert_eq!((b["doge"]["amount"].as_str(), b["doge"]["tokens"][0]["tick"].as_str()), (Some("6"), Some("arca")));
        assert!(b["doge"]["at"].is_u64());
        assert!(w.hidden().unwrap().contains(&("pep".into(), "Pxyz".into())));
        assert_eq!(w.addresses().unwrap().last().unwrap().id, format!("doge:{addr}"));
        assert_eq!(w.row_address("doge", Some(&addr)).unwrap(), addr);
        assert!(w.row_address("doge", Some("Dsomeone")).is_err());
        // Another wallet's words read nothing of it, and don't write over it.
        let o = Wallet::default();
        o.unlock("legal winner thank year wave sausage worth useful legal winner thank yellow").unwrap();
        o.load(&d);
        assert_eq!(o.balances().unwrap(), json!({}));
        assert!(d.join("wallets.box.other").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn every_address_proves_itself_as_arcade_checks_it() {
        let w = Wallet::default();
        w.unlock(WORDS).unwrap();
        let owner = w.address("arctest").unwrap();
        let d = std::env::temp_dir().join(format!("abv-prove-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (kind, first) in [("p2sh-p2wpkh", "M"), ("p2wpkh", "ltc1")] {
            let m = read_secret(chain("ltc").unwrap(), WORDS, kind, "").unwrap().remove(0).1;
            assert!(m.address.starts_with(first), "{kind} {}", m.address);
            w.add_more(&d, m).unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
        let all = w.provable().unwrap();
        assert_eq!(all.len(), params::ALL_CHAINS.len() + 2, "every coin Arcade knows, and the two added");
        let proofs = w.proofs(&owner, &all).unwrap();
        assert_eq!(proofs.len(), all.len());
        assert!(proofs.iter().all(|p| arcade_ledger::aproto::wallet_proof_ok(&owner, p)));
        assert!(!proofs.iter().any(|p| arcade_ledger::aproto::wallet_proof_ok("someone else", p)));
        assert!(read_secret(chain("doge").unwrap(), WORDS, "p2wpkh", "").is_err(), "no SegWit on Dogecoin");
    }

    #[test]
    fn what_is_paid_on_top_goes_to_the_fee() {
        let k = SecretKey::from_slice(&[7u8; 32]).unwrap();
        let pk = PublicKey::from_secret_key(SECP256K1, &k);
        let coins = vec![Utxo { outpoint: OutPoint { txid: arcade_chain::Hash256([9; 32]), vout: 0 }, value: 100_000_000, script: keys::p2pkh_script_for(&pk) }];
        let specs = || vec![TxOutSpec { value: 0, script: vec![0x6a, 1, 2] }];
        let fee = |more| {
            let (c, o) = spend(&ARC_TEST, specs(), &pk, &coins, 100_000, 1_000, more).unwrap();
            assert_eq!((o.len(), o[0].script[0]), (2, 0x6a), "the record and the change");
            c.iter().map(|c| c.value).sum::<u64>() - o.iter().map(|o| o.value).sum::<u64>()
        };
        let d = fee(5_000_000) - fee(0);
        assert!((5_000_000..5_002_000).contains(&d), "{d}");
    }

    #[test]
    fn amounts_read_and_print_exactly() {
        assert_eq!(parse_amount("1.5").unwrap(), 150_000_000);
        assert_eq!(parse_amount("0.00000001").unwrap(), 1);
        assert!(parse_amount("1.000000001").is_err());
        assert!(parse_amount("-1").is_err());
        assert_eq!(fmt_amount(150_000_000), "1.5");
        assert_eq!(fmt_amount(100_000_000), "1");
    }

    #[test]
    fn bitcoin_starts_on_taproot_and_offers_v1s_address_types() {
        let d = std::env::temp_dir().join(format!("abv-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let words = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let w = Wallet::default();
        w.unlock(words).unwrap();
        let rows = w.rows(false).unwrap();
        let btc = rows.iter().find(|r| r.chain == "btc" && !r.added).unwrap();
        // BIP86's own test vector: the first Taproot address of these words, m/86'/0'/0'/0/0.
        assert_eq!((btc.address.as_str(), btc.kind.as_str(), btc.path.as_str()), ("bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr", "p2tr", "m/86'/0'/0'/0/0"));
        let ids = |r: &Addr| r.kinds.as_array().map(|k| k.iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(","));
        assert_eq!(ids(btc).as_deref(), Some("legacy,p2sh-p2wpkh,p2wpkh,p2tr"));
        for (c, want) in [("ltc", Some("legacy,p2sh-p2wpkh,p2wpkh,p2tr")), ("dgb", Some("legacy,p2sh-p2wpkh,p2wpkh,p2tr")), ("bel", Some("legacy,p2wpkh")), ("doge", None), ("pep", None)] {
            let r = rows.iter().find(|r| r.chain == c && !r.added).unwrap();
            assert_eq!(ids(r).as_deref(), want, "{c}");
            if c != "btc" {
                assert_eq!(r.kind, "legacy", "{c}: Legacy first, as V1");
            }
        }
        // The identity stays on the Legacy key: the @name, proofs, sites and inscribing.
        assert!(w.address("btc").unwrap().starts_with('1'));
        // BIP84's first address once Native SegWit is picked; remembered with the wallet.
        w.set_kind(&d, "btc", "p2wpkh").unwrap();
        assert_eq!(w.row_address("btc", None).unwrap(), "bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu");
        assert!(w.set_kind(&d, "doge", "p2tr").is_err());
        let w = Wallet::default();
        w.unlock(words).unwrap();
        w.load(&d);
        assert_eq!(w.row_address("btc", None).unwrap(), "bc1qcr8te4kr609gcawutmrza0j4xv80jy8z306fyu");
        assert!(w.is_own("btc", "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr").unwrap());
        assert!(w.row_address("btc", Some("bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr")).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A send spending coins of every type at once is signed by each type's own key and checks (V1's sign_keys).
    #[test]
    fn a_send_of_every_type_signs_and_checks() {
        let w = Wallet::default();
        w.unlock(WORDS).unwrap();
        let c = chain("btctest").unwrap();
        let p = c.p.unwrap();
        let (own, ks) = w.with(|o| Ok((o.own_kinds(c)?, kinds_of(c).iter().map(|k| o.kind_key(c, *k)).collect::<Result<Vec<_>, String>>()?))).unwrap();
        let coins: Vec<Utxo> = own.iter().enumerate().map(|(i, (_, a))| Utxo {
            outpoint: OutPoint { txid: arcade_chain::Hash256::from_hex(&format!("{:064x}", i + 1)).unwrap(), vout: 0 },
            value: 20_000,
            script: arcade_ledger::address::script_for_address(p, a).unwrap(),
        }).collect();
        let to = arcade_ledger::address::script_for_address(p, &own[0].1).unwrap();
        let change = coins[3].script.clone();
        let tx = arcade_wallet::tx::build_send_outputs(p, &[(&to[..], 70_000)], &ks, &coins, &change, 1_000, 546, 0).unwrap();
        assert_eq!(tx.inputs.len(), 4);
        let spent: Vec<Utxo> = tx.inputs.iter().map(|i| coins.iter().find(|u| u.outpoint == i.prevout).unwrap().clone()).collect();
        assert!(arcade_wallet::tx::verify_keyhash(p, &tx, &spent));
    }

    #[test]
    fn the_same_words_give_arcades_addresses() {
        // Arcade's own test words: its tag key is m/44'/coin'/0'/0/0, the Legacy key at index 0.
        let w = Wallet::default();
        w.unlock("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about").unwrap();
        let seed = keys::seed_from_phrase("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about").unwrap();
        for c in CHAINS {
            let tk = keys::tag_key(&seed[..], c.coin_shared, 0).unwrap();
            let pk = PublicKey::from_secret_key(SECP256K1, &tk.key);
            assert_eq!(w.address(c.key).unwrap(), keys::p2pkh_address(&pk, c.p2pkh), "{}", c.key);
        }
        assert!(w.address("doge").unwrap().starts_with('D'));
    }
}
