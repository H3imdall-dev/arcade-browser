use super::*;
use std::collections::HashMap;

fn want(name: &str, n: usize) -> Want {
    Want { name: name.into(), ctype: "image/png".into(), body: (0..n as u32).map(|i| (i * 13 % 251) as u8).collect(), kind: "file".into(), ..Default::default() }
}
fn text(t: &str) -> Want {
    Want { name: t.into(), ctype: "text/plain;charset=utf-8".into(), body: t.as_bytes().to_vec(), kind: "name".into(), ..Default::default() }
}

struct Bench {
    w: Wallet,
    jobs: Jobs,
    c: &'static WChain,
    dir: PathBuf,
}
const WORDS: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn bench(tag: &str, chain: &str) -> Bench {
    let dir = std::env::temp_dir().join(format!("arcade-jobs-{tag}-{chain}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let w = Wallet::default();
    w.unlock(&wallet::check_words(WORDS, false).unwrap()).unwrap();
    Bench { w, jobs: Jobs::load(&dir), c: wallet::chain(chain).unwrap(), dir }
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Bench {
    fn plan(&self, wants: &[Want], coins: &[u64]) -> Result<Plan, String> {
        let p = writable(self.c).unwrap();
        let from = self.w.address(self.c.key).unwrap();
        let script = arcade_ledger::address::script_for_address(p, &from).unwrap();
        let coins = coins.iter().enumerate().map(|(i, v)| Utxo { outpoint: OutPoint { txid: Hash256([i as u8 + 1; 32]), vout: 0 }, value: *v, script: script.clone() }).collect();
        build(self.c, p, &self.w.key(self.c).unwrap(), &from, &from, wants, coins, rate(p, 20_000), dust(p), 1_000)
    }
    fn go(&self, wants: &[Want]) -> Job {
        self.jobs.start(&self.w, self.plan(wants, &[5_000_000_000]).unwrap(), false).unwrap()
    }
    fn turn(&self, net: &Fake, now: u64) -> Job {
        let r = self.jobs.runs()[0].clone();
        self.jobs.turn(&r, net, &self.w, now).unwrap();
        r.job()
    }
}

/// A coin's network: a transaction is taken when its parents are there, and a block takes what waits.
struct Fake {
    p: &'static ChainParams,
    pool: Mutex<Vec<Tx>>,
    blocks: Mutex<HashMap<String, Tx>>,
    /// Answers given instead, once each.
    say: Mutex<Vec<Sent>>,
    most: Mutex<usize>,
    holder: Mutex<Option<String>>,
    left: Mutex<Option<u128>>,
}
impl Fake {
    fn new(c: &WChain) -> Fake {
        Fake { p: writable(c).unwrap(), pool: Default::default(), blocks: Default::default(), say: Default::default(), most: Default::default(), holder: Default::default(), left: Default::default() }
    }
    fn block(&self) {
        self.blocks.lock().unwrap().extend(self.pool.lock().unwrap().drain(..).map(|t| (t.txid.to_hex(), t)));
    }
    fn say(&self, s: Sent) {
        self.say.lock().unwrap().push(s);
    }
    fn waiting(&self) -> usize {
        self.pool.lock().unwrap().len()
    }
}
impl Net for Fake {
    fn send(&self, _: &str, raw: &[u8], _: bool) -> Sent {
        if let Some(s) = self.say.lock().unwrap().pop() {
            return s;
        }
        let t = Tx::parse_with(raw, &self.p.format).unwrap();
        let mut pool = self.pool.lock().unwrap();
        let blocks = self.blocks.lock().unwrap();
        if pool.iter().any(|x| x.txid == t.txid) || blocks.contains_key(&t.txid.to_hex()) {
            return Sent::Taken;
        }
        // (The wallet's own coins are the ones made of one byte.)
        let there = |h: &Hash256| h.0.iter().all(|b| *b == h.0[0]) || pool.iter().any(|x| x.txid == *h) || blocks.contains_key(&h.to_hex());
        if !t.inputs.iter().all(|i| there(&i.prevout.txid)) {
            return Sent::Orphan("unknown coin".into());
        }
        assert!(!pool.iter().chain(blocks.values()).any(|x| x.inputs.iter().any(|i| t.inputs.iter().any(|j| i.prevout == j.prevout))), "a coin spent twice");
        pool.push(t);
        let mut m = self.most.lock().unwrap();
        *m = (*m).max(pool.len());
        Sent::Taken
    }
    fn mined(&self, _: &str, txid: &str) -> Option<bool> {
        Some(self.blocks.lock().unwrap().contains_key(txid))
    }
    fn holder(&self, _: &str, _: &str) -> Result<Option<String>, String> {
        Ok(self.holder.lock().unwrap().clone())
    }
    fn dune_left(&self, _: &str) -> Result<Option<u128>, String> {
        Ok(*self.left.lock().unwrap())
    }
}

#[test]
fn the_chains_written_on() {
    let on: Vec<&str> = wallet::CHAINS.iter().filter(|c| writable(c).is_some()).map(|c| c.key).collect();
    println!("{on:?}");
    // Exactly Arcade V1's (doginals.rs), but for ARCADE testnet's own kind.
    let mut v1 = ["doge", "dogetest", "pep", "peptest", "dgb", "dgbtest", "flop", "wjk", "shic", "bel", "lky", "ltc", "ltctest", "btc", "btctest", "jkc"];
    let mut on = on.clone();
    v1.sort();
    on.sort();
    assert_eq!(on, v1);
}

/// On every chain: what is built reads back, costs what it says, and a job of several runs to its end.
#[test]
fn a_job_runs_to_its_end_on_every_chain() {
    for c in wallet::CHAINS.iter().filter(|c| writable(c).is_some()) {
        let b = bench("end", c.key);
        let plan = b.plan(&[text("alice.doge"), want("a.png", 9_000), text("bob.doge")], &[700_000_000, 600_000_000]).unwrap_or_else(|e| panic!("{}: {e}", c.key));
        let (total, fee, postage) = (plan.total, plan.job.fee, plan.job.postage);
        assert!(total == fee + postage && fee > 0, "{}", c.key);
        b.jobs.start(&b.w, plan, false).unwrap();
        let net = Fake::new(c);
        let mut now = 2_000;
        for _ in 0..20 {
            b.turn(&net, now);
            net.block();
            now += 60;
        }
        let j = b.turn(&net, now);
        assert_eq!((j.state.as_str(), j.mined), ("confirmed", j.txids.len()), "{}", c.key);
        // What left the wallet is the fee (the inscriptions went to itself): coins in, less what is still its own.
        let blocks = net.blocks.lock().unwrap();
        assert_eq!(blocks.len(), j.txids.len());
        let own = arcade_ledger::address::script_for_address(net.p, &j.from).unwrap();
        let spent: HashSet<OutPoint> = blocks.values().flat_map(|t| t.inputs.iter().map(|i| i.prevout)).collect();
        let back: u64 = blocks.values().flat_map(|t| t.outputs.iter().enumerate().map(move |(n, o)| (OutPoint { txid: t.txid, vout: n as u32 }, o))).filter(|(o, x)| !spent.contains(o) && x.script_pubkey == own).map(|(_, x)| x.value).sum();
        let untouched: u64 = [(1u8, 700_000_000u64), (2, 600_000_000)].iter().filter(|(i, _)| !spent.contains(&OutPoint { txid: Hash256([*i; 32]), vout: 0 })).map(|x| x.1).sum();
        assert_eq!(1_300_000_000 - back - untouched, fee, "{}", c.key);
    }
}

/// A big file: never more than may wait in a row, goes on after a restart, and nothing is signed or paid again.
#[test]
fn a_big_file_goes_out_as_blocks_take_it_and_after_a_restart() {
    let mut b = bench("big", "doge");
    b.go(&[want("big.png", 120_000)]);
    let net = Fake::new(b.c);
    let mut now = 2_000;
    let j = b.turn(&net, now);
    assert!(j.txids.len() > 80 && j.offered == ROW && j.mined == 0);
    for _ in 0..2 {
        net.block();
        now += 60;
        b.turn(&net, now);
    }
    b.jobs = Jobs::load(&b.dir);
    assert!(b.jobs.held().0.len() == 1);
    for _ in 0..8 {
        net.block();
        now += 60;
        b.turn(&net, now);
    }
    let j = b.turn(&net, now);
    assert_eq!(j.state, "confirmed");
    assert!(*net.most.lock().unwrap() <= ROW);
    assert_eq!(net.blocks.lock().unwrap().len(), j.txids.len());
    // Later, still there: the pieces are let go and the coins are no longer held.
    let j = b.turn(&net, now + SETTLE + 60);
    assert_eq!(j.state, "settled");
    assert!(b.jobs.held().0.is_empty() && !b.dir.join("jobs").join(&j.file).exists());
}

/// Peers drop the waiting pieces: they are offered again, in order; so are they to an arcade that never heard of them.
#[test]
fn dropped_pieces_are_offered_again() {
    let b = bench("drop", "doge");
    b.go(&[want("big.png", 60_000)]);
    let net = Fake::new(b.c);
    assert_eq!(b.turn(&net, 2_000).offered, ROW);
    net.pool.lock().unwrap().truncate(5);
    net.block();
    // Five are in a block: the next ones don't find their parents, so the dropped ones go first.
    let j = b.turn(&net, 2_060);
    assert_eq!((j.mined, j.offered, net.waiting()), (5, ROW + 5, ROW));
    // All dropped and nothing moves: offered again by themselves after a while.
    net.pool.lock().unwrap().clear();
    b.turn(&net, 2_200);
    assert_eq!(net.waiting(), 0);
    b.turn(&net, 2_060 + STALL + 60);
    assert_eq!(net.waiting(), ROW);
}

/// The arcade hasn't the piece before ("spends a coin this arcade doesn't know"): tried again within seconds each time,
/// never backed off for minutes, and on it goes once the arcade takes it.
#[test]
fn a_missing_parent_is_tried_again_soon() {
    let b = bench("orphan", "doge");
    b.go(&[want("a.png", 60_000)]);
    let net = Fake::new(b.c);
    let said = || Sent::Orphan("input ab:0 spends a coin this arcade doesn't know (spent, or never existed)".into());
    let mut now = 2_000;
    for _ in 0..6 {
        net.say(said());
        let j = b.turn(&net, now);
        assert!(j.offered == 0 && j.state == "sending" && j.retry_at == now + ORPHAN_AGAIN, "{j:?}");
        // (Not before then.)
        assert_eq!(b.turn(&net, now + 1).offered, 0);
        now += ORPHAN_AGAIN;
    }
    let j = b.turn(&net, now);
    assert_eq!((j.offered, net.waiting(), j.why.as_str()), (ROW, ROW, ""));
}

/// No clear answer counts as sent; a clear refusal doesn't; one for good waits for the user.
#[test]
fn refusals() {
    let b = bench("no", "doge");
    b.go(&[want("a.png", 60_000)]);
    let net = Fake::new(b.c);
    net.say(Sent::No("refused: the pool is full".into()));
    let j = b.turn(&net, 2_000);
    assert!(j.offered == 0 && j.state == "sending" && j.retry_at > 2_000);
    net.say(Sent::Unsure("no answer from the mesh".into()));
    assert_eq!(b.turn(&net, 3_000).offered, 1);
    // It never arrived: the next piece finds no parent, and both go.
    let j = b.turn(&net, 4_000);
    assert_eq!((j.offered, net.waiting()), (ROW, ROW));
    net.block();
    net.say(Sent::Never("refused: dust".into()));
    let j = b.turn(&net, 5_000);
    assert_eq!((j.state.as_str(), j.offered), ("refused", ROW));
    b.jobs.retry(&j.id).unwrap();
    assert!(b.turn(&net, 5_060).offered > ROW);
    // The commit refused for good: nothing is out, and its coins are free again.
    let b = bench("no2", "doge");
    b.go(&[want("a.png", 100)]);
    assert!(!b.jobs.held().0.is_empty());
    net.say(Sent::Never("refused: dust".into()));
    assert_eq!(b.turn(&net, 2_000).state, "failed");
    assert!(b.jobs.held().0.is_empty());
}

/// Stop in the middle: the locked coins come back, the rest never goes, on Doginals chains and a Taproot one.
#[test]
fn stop_brings_the_locked_coins_back() {
    for k in ["doge", "pep", "ltc"] {
        let b = bench("stop", k);
        let net = Fake::new(b.c);
        if k == "ltc" {
            // (The commit out, the reveal not yet.)
            b.go(&[want("a.png", 2_000)]);
            let r = b.jobs.runs()[0].clone();
            b.jobs.change(&r, |j| j.offered = 1).unwrap();
            assert_eq!(net.send("ltc", &b.jobs.raws(&r).unwrap()[0], false), Sent::Taken);
        } else {
            b.go(&[text("alice.doge"), want("a.png", 90_000), text("bob.doge")]);
            b.turn(&net, 2_000);
        }
        let id = b.jobs.list()[0].id.clone();
        let j = b.jobs.stop(&id, &b.w).unwrap();
        assert!(j.stopped && j.state == "sending" && j.offered == j.txids.len() - 1, "{k}");
        let mut now = 2_100;
        for _ in 0..4 {
            b.turn(&net, now);
            net.block();
            now += 60;
        }
        let j = b.turn(&net, now);
        assert_eq!(j.state, "confirmed", "{k}");
        let last = net.blocks.lock().unwrap()[j.txids.last().unwrap()].clone();
        let own = arcade_ledger::address::script_for_address(net.p, &j.from).unwrap();
        assert!(last.outputs.len() == 1 && last.outputs[0].script_pubkey == own, "{k}");
        assert!(b.jobs.stop(&id, &b.w).is_err());
        assert_eq!(b.turn(&net, now + SETTLE + 60).state, "stopped", "{k}");
    }
}

fn mark(n: usize) -> String {
    format!("{:056x}{n:08x}i0", 0xabcdefu64)
}
/// A name, two files and the deploy naming them, as the Website page makes it.
fn site(name: &str) -> Vec<Want> {
    let map = format!(r#"{{"p":"deploy","v":2,"name":"{name}","entry":"/index.html","map":{{"/index.html":"{}","/a.png":"{}"}}}}"#, mark(1), mark(2));
    vec![
        text(name),
        Want { name: "/index.html".into(), ctype: "text/html".into(), body: b"<h1>hi</h1>".to_vec(), kind: "file".into(), ..Default::default() },
        want("/a.png", 3_000),
        Want { name: "Deploy".into(), ctype: "application/json".into(), body: map.into_bytes(), kind: "site".into(), refs: vec![(mark(1), 1), (mark(2), 2)], hold: Some(name.into()), ..Default::default() },
    ]
}

/// On every chain: a website's deploy names its files by their real ids, and goes out only once its name is this wallet's.
#[test]
fn a_website_waits_for_its_name() {
    for c in wallet::CHAINS.iter().filter(|c| writable(c).is_some()) {
        let b = bench("site", c.key);
        let j = b.go(&site("alice.doge"));
        let d = &j.items[3];
        assert_eq!(d.after, j.items[0].end);
        let raws = b.jobs.raws(&b.jobs.runs()[0]).unwrap();
        let p = writable(c).unwrap();
        let txs: Vec<Tx> = raws.iter().map(|r| Tx::parse_with(r, &p.format).unwrap()).collect();
        let ids: Vec<Hash256> = txs[d.start + 1..d.end].iter().map(|t| t.txid).collect();
        let got = ord::read_from_txs(p, &d.id, &ids, &|h| txs.iter().find(|t| t.txid == *h).cloned()).unwrap();
        let v: Value = serde_json::from_slice(&got.body).unwrap();
        assert_eq!((v["map"]["/index.html"].as_str(), v["map"]["/a.png"].as_str()), (Some(&*j.items[1].id), Some(&*j.items[2].id)), "{}", c.key);
        let net = Fake::new(c);
        // Everything but the deploy goes; it waits for the claim's block, then for the names index.
        assert_eq!(b.turn(&net, 2_000).offered, d.start, "{}", c.key);
        net.block();
        let x = b.turn(&net, 2_060);
        assert!(x.offered == d.start && x.state == "sending" && x.why.contains("alice.doge"));
        *net.holder.lock().unwrap() = Some(j.from.clone());
        assert_eq!(b.turn(&net, 2_090).offered, j.txids.len());
        net.block();
        assert_eq!(b.turn(&net, 2_200).state, "confirmed");
    }
}

/// Someone else got the name: the deploy isn't paid for, and Stop ends the job with nothing locked.
#[test]
fn a_website_whose_name_was_lost_stops() {
    let b = bench("lost", "doge");
    let j = b.go(&site("alice.doge"));
    let net = Fake::new(b.c);
    *net.holder.lock().unwrap() = Some("DSomebodyElse".into());
    b.turn(&net, 2_000);
    net.block();
    let x = b.turn(&net, 2_060);
    assert!(x.state == "refused" && x.offered == j.items[3].start && x.why.contains("DSomebodyElse"), "{x:?}");
    let x = b.jobs.stop(&x.id, &b.w).unwrap();
    assert_eq!((x.txids.len(), x.items.len()), (j.items[3].start, 3));
    assert_eq!(b.turn(&net, 2_200).state, "confirmed");
    // And asked before signing, for a name not claimed in the job itself.
    let d = [Want { refs: vec![], body: b"{}".to_vec(), ..site("alice.doge")[3].clone() }];
    assert!(held_by(&net, "doge", &j.from, &d).unwrap_err().contains("DSomebodyElse"));
    assert!(held_by(&net, "doge", "DSomebodyElse", &d).is_ok());
    assert!(held_by(&net, "doge", &j.from, &site("alice.doge")).is_ok());
}

#[test]
fn what_a_job_may_name() {
    let b = bench("refs", "doge");
    let ok = site("alice.doge");
    let with = |f: &dyn Fn(&mut Vec<Want>)| {
        let mut w = ok.clone();
        f(&mut w);
        b.plan(&w, &[5_000_000_000])
    };
    assert!(with(&|_| ()).is_ok());
    assert!(with(&|w| w[3].refs[0].1 = 3).is_err(), "itself");
    assert!(with(&|w| w[3].refs[0].0 = "}".into()).is_err(), "not a stand-in");
    assert!(with(&|w| w[3].refs[0].0 = mark(9)).is_err(), "not in the body");
    assert!(with(&|w| w[3].body.resize(65_537, b' ')).is_err(), "a deploy nobody reads");
    let launch = |pay: &str| with(&|w| w.push(Want { name: "Launch".into(), ctype: "application/json".into(), body: format!(r#"{{"pay":"{pay}"}}"#).into_bytes(), kind: "launch".into(), after: vec![1], ..Default::default() }));
    assert!(launch("nowhere").is_err());
    let j = launch(&b.w.address("doge").unwrap()).unwrap().job;
    assert_eq!(j.items[4].after, j.items[1].end);
    // The same again, with other stand-ins, is known as the same.
    b.go(&ok);
    let mut again = ok.clone();
    let body = String::from_utf8(again[3].body.clone()).unwrap().replace("abcdef", "fedcba");
    again[3].body = body.into_bytes();
    again[3].refs.iter_mut().for_each(|r| r.0 = r.0.replace("abcdef", "fedcba"));
    assert!(b.jobs.start(&b.w, b.plan(&again, &[5_000_000_000]).unwrap(), false).unwrap_err().contains("on its way already"));
}

#[test]
fn the_same_again_and_coins_twice_are_refused() {
    let b = bench("twice", "doge");
    b.go(&[text("alice.doge")]);
    let again = |t: &str| b.jobs.start(&b.w, b.plan(&[text(t)], &[5_000_000_000]).unwrap(), false).unwrap_err();
    assert!(again("bob.doge").contains("another job took"));
    assert!(again("alice.doge").contains("on its way already"));
    assert!(b.plan(&[text("alice.doge")], &[2_000_000]).is_err(), "too little to pay for it");
    assert!(b.plan(&[want("x", 0)], &[5_000_000_000]).is_err());
    assert!(b.plan(&[Want { ctype: "a\nb".into(), ..want("x", 5) }], &[5_000_000_000]).is_err());
}

#[test]
fn answers_are_read() {
    let e = |s: &str| judge(Err(s.into()));
    assert_eq!(judge(Ok(json!({}))), Sent::Taken);
    assert_eq!(e("that transaction is already in a block"), Sent::Taken);
    assert!(matches!(e("input ab:0 spends a coin this arcade doesn't know (spent, or never existed)"), Sent::Orphan(_)));
    assert!(matches!(e("refused: spends an unknown coin"), Sent::Orphan(_)));
    assert!(matches!(e("refused: mandatory-script-verify-flag-failed"), Sent::Never(_)));
    assert!(matches!(e("refused: a waiting transaction already spends one of these coins"), Sent::No(_)));
    assert!(matches!(e("no answer from the mesh"), Sent::Unsure(_)));
}

/// Dune mints: the split first, every mint once a block has it; none past what the dune has left, and the coins set
/// aside for those are the wallet's again.
#[test]
fn dune_mints_go_after_their_split_and_stop_at_the_last_one() {
    let mut b = bench("dunes", "doge");
    let mut w = None;
    let plan = crate::dunewrite::five(&mut w);
    b.w = w.unwrap();
    b.jobs.start(&b.w, plan, true).unwrap();
    let net = Fake::new(b.c);
    *net.left.lock().unwrap() = Some(9);
    let j = b.turn(&net, 2_000);
    assert_eq!((j.offered, net.waiting()), (1, 1), "only the split");
    assert_eq!(b.jobs.held().0.len(), 1 + 5, "its coins are kept for the mints");
    net.block();
    // Two left: two go, the third waits until these are counted.
    *net.left.lock().unwrap() = Some(2);
    let j = b.turn(&net, 2_100);
    assert_eq!((j.offered, j.state.as_str()), (3, "sending"));
    net.block();
    *net.left.lock().unwrap() = Some(0);
    let j = b.turn(&net, 2_200);
    assert_eq!((j.mined, j.offered, j.state.as_str()), (3, 3, "refused"));
    b.jobs.stop(&j.id, &b.w).unwrap();
    assert_eq!(b.jobs.held().0.len(), 1 + 2, "the three coins left are the wallet's again");
    let j = b.turn(&net, 2_300);
    assert_eq!((j.state.as_str(), j.txids.len()), ("confirmed", 3));
}

/// The last look before sending: a slow or failing arcade isn't "taken", nor "free", and others are asked then.
#[test]
fn a_free_name_is_found_free_without_the_slow_question() {
    let free = json!({"name": "billy.bigballs", "claim": null, "holder": null});
    let slow = || Err("no answer from the mesh".to_string());
    // A free name: one quick answer, and never "explorer.name".
    let ask = |cmd: &str, _: Value, most: usize| { assert_eq!((cmd, most), ("explorer.site", 1)); vec![Ok(free.clone())] };
    assert_eq!(taken(&ask, true, "billy.bigballs"), Ok(false));
    let ask = |_: &str, _: Value, _: usize| vec![Ok(json!({"name": "a.doge", "claim": "x", "holder": "D"}))];
    assert_eq!(taken(&ask, true, "a.doge"), Ok(true));
    // The first says nothing: another does. Nobody does: no word either way.
    let ask = |_: &str, _: Value, most: usize| if most == 1 { vec![slow()] } else { vec![slow(), Ok(free.clone())] };
    assert_eq!(taken(&ask, true, "billy.bigballs"), Ok(false));
    assert!(taken(&|_, _, _| vec![slow()], true, "billy.bigballs").is_err());
    assert!(taken(&|_, _, _| vec![Ok(json!({"name": null, "claim": null}))], true, "billy.bigballs").is_err());
    // A ticker: the list of two arcades when the question itself isn't answered; one that has it is enough.
    let list = |t: &str| Ok(json!({"items": [{"tick": t}]}));
    let of = |rows: Vec<Result<Value, String>>| move |cmd: &str, _: Value, _: usize| if cmd == "explorer.token" { vec![slow()] } else { rows.clone() };
    assert_eq!(taken(&of(vec![list("billyx"), list("billyx")]), false, "Billy"), Ok(false));
    assert!(taken(&of(vec![list("billyx"), slow()]), false, "Billy").is_err());
    assert_eq!(taken(&of(vec![slow(), list("billy")]), false, "Billy"), Ok(true));
    assert_eq!(taken(&|_, _, _| vec![Err("no token zzzz (asked the mesh too: x)".into())], false, "zzzz"), Ok(false));
}

/// A priced mint (the Digi launch's shape on DigiByte testnet): the last reveal pays the item to this wallet (output 0)
/// and the price to the launch's payee (output 1), as arcade_ledger::ordlaunch counts it; the price is neither fee nor
/// postage, and the plan's total has it.
#[test]
fn a_priced_mint_pays_the_payee_in_its_last_reveal() {
    for chain in ["dgbtest", "dogetest"] {
        let b = bench("priced", chain);
        let p = writable(b.c).unwrap();
        let payee = if chain == "dgbtest" { "dgbt1qydp68flxsp3fly6d5mum40a5a6elmzjjkycez9".to_string() } else { b.w.address("dogetest").unwrap() };
        let body = br#"{"p":"mint","l":"3ddfab7c0dd4b1b793f92b16d69f73f7f19f09ba40bd50feb8ffa757b3c4b543i0","r":"0a1b2c3d"}"#.to_vec();
        let mint = Want { name: "mint".into(), ctype: "application/json".into(), body, kind: "file".into(), pay: Some((payee.clone(), 50_000_000)), ..Default::default() };
        let plan = b.plan(&[mint.clone()], &[5_000_000_000]).unwrap();
        let last = Tx::parse_with(plan.raws.last().unwrap(), &p.format).unwrap();
        assert_eq!(last.outputs.len(), 2, "{chain}");
        assert_eq!(last.outputs[1].value, 50_000_000);
        assert_eq!(last.outputs[1].script_pubkey, arcade_ledger::address::script_for_address(p, &payee).unwrap());
        assert_eq!(plan.total, plan.job.fee + plan.job.postage + 50_000_000, "{chain}");
        let free = b.plan(&[Want { pay: None, ..mint.clone() }], &[5_000_000_000]).unwrap();
        assert_eq!(Tx::parse_with(free.raws.last().unwrap(), &p.format).unwrap().outputs.len(), 1);
        // Under the dust limit: refused before anything is built.
        assert!(b.plan(&[Want { pay: Some((payee.clone(), 1)), ..mint }], &[5_000_000_000]).is_err());
    }
}

fn page(n: usize) -> Want {
    Want {
        name: format!("page-{n:05}.html"),
        ctype: "text/html;charset=utf-8".into(),
        body: format!("<!doctype html><html><body><h1>Page {n}</h1><p>{}</p></body></html>", "x".repeat(n % 300)).into_bytes(),
        kind: "file".into(),
        ..Default::default()
    }
}

/// Signs 10,000 small pages as one job and runs it `blocks` blocks (all of them: None), 24 at most waiting at once.
fn ten_thousand(tag: &str, blocks: Option<usize>) {
    let wants: Vec<Want> = (1..=ITEMS).map(page).collect();
    let b = bench(tag, "doge");
    // One more is refused, before anything is signed.
    let mut more = wants.clone();
    more.push(page(ITEMS + 1));
    let e = b.plan(&more, &[20_000_000_000_000]).err().unwrap();
    assert!(e.contains("10000"), "{e}");
    let t = std::time::Instant::now();
    let plan = b.plan(&wants, &[20_000_000_000_000]).unwrap();
    println!("signed {} files, {} transactions in {:?}", plan.job.items.len(), plan.job.txids.len(), t.elapsed());
    assert_eq!(plan.job.items.len(), ITEMS);
    assert!(plan.job.txids.len() <= TXS);
    let ids: Vec<String> = plan.job.items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ITEMS, "every file has its own id");
    assert_eq!(plan.job.items[41].name, "page-00042.html", "in the order given");
    b.jobs.start(&b.w, plan, false).unwrap();
    // (What each change of the job costs on disk, as every round makes one or two.)
    let j = b.jobs.runs()[0].job();
    let t = std::time::Instant::now();
    b.jobs.save(&j).unwrap();
    println!("the job saved in {:?}", t.elapsed());
    let net = Fake::new(b.c);
    let mut now = 2_000;
    let mut n = 0;
    let t = std::time::Instant::now();
    loop {
        let j = b.turn(&net, now);
        if j.state == "confirmed" || blocks.is_some_and(|m| n >= m) {
            break;
        }
        assert!(j.why.is_empty(), "{}", j.why);
        assert!(net.waiting() <= ROW);
        net.block();
        n += 1;
        now += 60;
        assert!(n < 2_000, "still going after {n} blocks: {} of {} in", j.mined, j.txids.len());
    }
    let j = b.turn(&net, now);
    println!("{} of {} transactions in {n} blocks, at most {} waiting at once, {:?}", j.mined, j.txids.len(), net.most.lock().unwrap(), t.elapsed());
    assert!(*net.most.lock().unwrap() <= ROW);
    assert_eq!(j.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>(), ids, "the ids are the ones known when it was signed");
    match blocks {
        None => assert_eq!((j.state.as_str(), j.mined), ("confirmed", j.txids.len())),
        Some(m) => assert!(j.mined >= (m - 1) * ROW, "{} in {m} blocks", j.mined),
    }
}

/// 10,000 small pages in one job: signed in one go, refused at one more, and sent 24 at a time as blocks take them,
/// each file's id known from the start (what Download ids gives).
#[test]
fn ten_thousand_small_pages_go_out_in_one_job() {
    ten_thousand("tenk", Some(20));
}

/// The same job run to its end: 834 blocks (about 40 minutes here; run with --ignored).
#[test]
#[ignore]
fn ten_thousand_small_pages_run_to_their_end() {
    ten_thousand("tenkall", None);
}
