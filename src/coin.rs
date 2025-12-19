use serde::{Deserialize, Serialize};
use zcash_primitives::consensus::{BlockHeight, BranchId, Network};

#[derive(Copy, Clone, Serialize, Deserialize, Debug)]
pub enum CoinType {
    Ycash,
    Zcash,
    PirateChain,
    Juno,
}

impl Default for CoinType {
    fn default() -> Self {
        CoinType::Ycash
    }
}

pub fn get_coin_type(coin: u8) -> CoinType {
    match coin {
        0 => CoinType::Zcash,
        1 => CoinType::Ycash,
        2 => CoinType::PirateChain,
        3 => CoinType::Juno,
        _ => CoinType::Juno,
    }
}

pub fn get_coin_id(coin: CoinType) -> u8 {
    match coin {
        CoinType::Zcash => 0,
        CoinType::Ycash => 1,
        CoinType::PirateChain => 2,
        CoinType::Juno => 3,
    }
}

struct YCASH;
struct ZCASH;
struct PIRATECHAIN;
struct JUNO;

pub fn get_coin_chain(c: CoinType) -> &'static (dyn CoinChain + Send) {
    match c {
        CoinType::Ycash => &YCASH,
        CoinType::Zcash => &ZCASH,
        CoinType::PirateChain => &PIRATECHAIN,
        CoinType::Juno => &JUNO,
    }
}

pub trait CoinChain: Send + Sync {
    fn network(&self) -> &'static Network;
    fn ticker(&self) -> &'static str;
    fn has_transparent(&self) -> bool;
    fn has_unified(&self) -> bool;
}

impl CoinChain for JUNO {
    fn network(&self) -> &'static Network {
        &Network::JunoMainNetwork
    }

    fn ticker(&self) -> &'static str {
        "juno"
    }

    fn has_transparent(&self) -> bool {
        true // Juno supports transparent addresses (t1, t3)
    }

    fn has_unified(&self) -> bool {
        true // Juno has NU5/NU6 active, so UA should work
    }
}

impl CoinChain for YCASH {
    fn network(&self) -> &'static Network {
        &Network::YCashMainNetwork
    }

    fn ticker(&self) -> &'static str {
        "ycash"
    }

    fn has_transparent(&self) -> bool {
        true
    }

    fn has_unified(&self) -> bool {
        false
    }
}

impl CoinChain for ZCASH {
    fn network(&self) -> &'static Network {
        &Network::MainNetwork
    }

    fn ticker(&self) -> &'static str {
        "zcash"
    }

    fn has_transparent(&self) -> bool {
        true
    }

    fn has_unified(&self) -> bool {
        true
    }
}

impl CoinChain for PIRATECHAIN {
    fn network(&self) -> &'static Network {
        &Network::PirateChainMainNetwork
    }

    fn ticker(&self) -> &'static str {
        "pirate-chain"
    }

    fn has_transparent(&self) -> bool {
        false
    }

    fn has_unified(&self) -> bool {
        false
    }
}

pub fn get_branch(network: &Network, height: u32) -> BranchId {
    BranchId::for_height(network, BlockHeight::from_u32(height))
}
