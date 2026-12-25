//! A browser user's first ARCADE: Arcade V1's browser faucet (lightsvc.rs `faucet`, arcfaucet.rs `light`). Once the
//! wallet is set up, the user presses "Get my first ARCADE" and the browser asks the arcade it is linked to, for this
//! wallet's ARCADE address. That arcade spreads the ask; any arcade whose welcomes are on pays it: 1 ARCADE, once per
//! address, to an address that never had any. Enough for the @name claim and a profile with its picture.
//!
//! The arcade answers where it stands each time it's asked (the browser asks again every few seconds while the user
//! waits): "asked" (spread on the mesh), "sending" (an arcade said it paid: txid), "arrived" (it holds it), or "used"
//! (this address had ARCADE before: no gift). Asked again within 5 minutes, the arcade doesn't spread it again.

use crate::mesh::Mesh;
use serde_json::{json, Value};

/// The chain the first ARCADE comes on: the live ARCADE network (the ARCADE testnet until mainnet's genesis,
/// 2027-01-01), where @names are claimed (lib.rs TAG_CHAINS).
pub const CHAIN: &str = "arctest";

/// What the user is told when the linked arcade is older than the browser faucet.
const OLD: &str = "the arcade you're linked to can't give first ARCADE yet (it needs a newer Arcade): try again later";

/// Ask the linked arcade for `address`'s first ARCADE: where it stands ({state, address, gift, balance, txid?, why?}).
pub fn ask(mesh: &Mesh, address: &str) -> Result<Value, String> {
    match mesh.ask(json!({"do": "faucet", "address": address}), Vec::new()).and_then(|r| r.json()) {
        Ok(v) if v["state"].is_string() => Ok(v),
        Ok(_) => Err(OLD.into()),
        Err(e) if e.contains("unknown question") => Err(OLD.into()),
        Err(e) => Err(e),
    }
}
