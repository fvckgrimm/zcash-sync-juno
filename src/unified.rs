use crate::{AccountData, Connection, DbAdapter};
use anyhow::anyhow;
use jaddr::unified::Container as JContainer;
use junocash_address as jaddr;
use orchard::keys::{FullViewingKey, Scope};
use orchard::Address;
use rusqlite::OptionalExtension;
use zcash_address::unified::{Container, Encoding, Receiver};
use zcash_address::{unified, ToAddress, ZcashAddress};
use zcash_client_backend::address::UnifiedAddress;
use zcash_client_backend::encoding::{
    decode_payment_address, encode_payment_address, AddressCodec,
};
use zcash_primitives::consensus::{Network, Parameters};
use zcash_primitives::legacy::TransparentAddress;
use zcash_primitives::sapling::PaymentAddress;

#[derive(Debug)]
pub struct UnifiedAddressType {
    pub transparent: bool,
    pub sapling: bool,
    pub orchard: bool,
}

pub struct DecodedUA {
    pub network: Network,
    pub transparent: Option<TransparentAddress>,
    pub sapling: Option<PaymentAddress>,
    pub orchard: Option<Address>,
}

impl std::fmt::Display for DecodedUA {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DecodedUA: {:?} {:?} {:?}",
            self.transparent.as_ref().map(|a| a.encode(&self.network)),
            self.sapling
                .as_ref()
                .map(|a| { encode_payment_address(self.network.hrp_sapling_payment_address(), a) }),
            self.orchard.as_ref().map(|a| {
                if matches!(self.network, Network::JunoMainNetwork) {
                    let jua = jaddr::unified::Address::try_from_items(vec![
                        jaddr::unified::Receiver::Orchard(a.to_raw_address_bytes()),
                    ])
                    .expect("orchard-only UA is valid");
                    jua.encode(&jaddr::unified::Network::Main)
                } else {
                    let ua = unified::Address(vec![Receiver::Orchard(a.to_raw_address_bytes())]);
                    ua.encode(&self.network.address_network().unwrap())
                }
            })
        )
    }
}

pub fn get_ua_of(
    network: &Network,
    connection: &Connection,
    account: u32,
    ua: u8,
) -> anyhow::Result<String> {
    let t_addr = connection
        .query_row(
            "SELECT address FROM taddrs WHERE account = ?1",
            [account],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let (z_addr, aindex) = connection.query_row(
        "SELECT address, aindex FROM accounts WHERE id_account = ?1",
        [account],
        |r| {
            let address = r.get::<_, String>(0)?;
            let aindex = r.get::<_, u32>(1)?;
            Ok((address, aindex))
        },
    )?;
    let o_fvk = connection
        .query_row(
            "SELECT fvk FROM orchard_addrs WHERE account = ?1",
            [account],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?;

    if ua == 1 {
        return t_addr.ok_or(anyhow!("No receiver"));
    } else if ua == 2 {
        return Ok(z_addr);
    }

    let t_addr = t_addr.map(|a| TransparentAddress::decode(network, &a).unwrap());
    let z_addr = decode_payment_address(network.hrp_sapling_payment_address(), &z_addr).unwrap();
    let o_addr = o_fvk.map(|fvk| {
        let fvk = FullViewingKey::from_bytes(&fvk.try_into().unwrap()).unwrap();
        fvk.address_at(aindex as usize, Scope::External)
    });
    let t_recv = if ua & 1 != 0 { t_addr } else { None };
    let z_recv = if ua & 2 != 0 { Some(z_addr) } else { None };
    let o_recv = if ua & 4 != 0 { o_addr } else { None };

    if matches!(network, Network::JunoMainNetwork) {
        eprintln!("JUNO UA encode path hit");
        // Encode with Juno HRP (j...)
        let mut rcvs = vec![];

        if let Some(o) = o_recv {
            rcvs.push(jaddr::unified::Receiver::Orchard(o.to_raw_address_bytes()));
        }
        if let Some(s) = z_recv {
            rcvs.push(jaddr::unified::Receiver::Sapling(s.to_bytes()));
        }
        if let Some(t) = t_recv {
            match t {
                TransparentAddress::PublicKey(pkh) => {
                    rcvs.push(jaddr::unified::Receiver::P2pkh(pkh))
                }
                TransparentAddress::Script(sh) => rcvs.push(jaddr::unified::Receiver::P2sh(sh)),
            }
        }

        let jua = jaddr::unified::Address::try_from_items(rcvs).map_err(|e| anyhow!("{e}"))?;
        return Ok(jua.encode(&jaddr::unified::Network::Main));
    }

    let address =
        zcash_client_backend::address::UnifiedAddress::from_receivers(o_recv, z_recv, t_recv)
            .ok_or(anyhow!("Invalid UA"))?;
    Ok(address.encode(network))
}

/*
 * It can also return a t-addr if there is no other selection
 */
pub fn get_unified_address(
    network: &Network,
    db: &DbAdapter,
    account: u32,
    tpe: Option<UnifiedAddressType>,
) -> anyhow::Result<String> {
    let mut tpe = tpe
        .ok_or(anyhow!(""))
        .or_else(|_| db.get_ua_settings(account))?;
    if db.get_taddr(account)?.is_none() {
        tpe.transparent = false;
    }
    if db.get_orchard(account)?.is_none() {
        tpe.orchard = false;
    }
    if !tpe.sapling && !tpe.orchard {
        // UA cannot be t-only
        let address = db.get_taddr(account)?.ok_or(anyhow!("No taddr"))?;
        return Ok(address);
    }

    let encoded = match (tpe.transparent, tpe.sapling, tpe.orchard) {
        (false, true, false) => {
            let AccountData { address, .. } = db.get_account_info(account)?;
            return Ok(address);
        }
        _ => {
            let mut rcvs = vec![];

            if tpe.transparent {
                let address = db.get_taddr(account)?;
                if let Some(address) = address {
                    let address = TransparentAddress::decode(network, &address)?;
                    match address {
                        TransparentAddress::PublicKey(pkh) => rcvs.push(Receiver::P2pkh(pkh)),
                        TransparentAddress::Script(sh) => rcvs.push(Receiver::P2sh(sh)),
                    }
                }
            }

            if tpe.sapling {
                let AccountData { address, .. } = db.get_account_info(account)?;
                let pa = decode_payment_address(network.hrp_sapling_payment_address(), &address)
                    .unwrap();
                rcvs.push(Receiver::Sapling(pa.to_bytes()));
            }

            if tpe.orchard {
                let okey = db.get_orchard(account)?;
                if let Some(okey) = okey {
                    let fvk = FullViewingKey::from_bytes(&okey.fvk).unwrap();
                    let address = fvk.address_at(0usize, Scope::External);
                    rcvs.push(Receiver::Orchard(address.to_raw_address_bytes()));
                }
            }

            assert!(!rcvs.is_empty());

            // Juno HRP (j...)
            if matches!(network, Network::JunoMainNetwork) {
                let mut j_rcvs = vec![];

                for r in rcvs.iter() {
                    match r {
                        Receiver::Orchard(d) => j_rcvs.push(jaddr::unified::Receiver::Orchard(*d)),
                        Receiver::Sapling(d) => j_rcvs.push(jaddr::unified::Receiver::Sapling(*d)),
                        Receiver::P2pkh(d) => j_rcvs.push(jaddr::unified::Receiver::P2pkh(*d)),
                        Receiver::P2sh(d) => j_rcvs.push(jaddr::unified::Receiver::P2sh(*d)),
                        Receiver::Unknown { typecode, data } => {
                            j_rcvs.push(jaddr::unified::Receiver::Unknown {
                                typecode: *typecode,
                                data: data.clone(),
                            })
                        }
                    }
                }

                let jua =
                    jaddr::unified::Address::try_from_items(j_rcvs).map_err(|e| anyhow!("{e}"))?;
                return Ok(jua.encode(&jaddr::unified::Network::Main));
            }

            // Normal ZEC UA encode
            let ua = unified::Address(rcvs);
            let zaddr = ZcashAddress::from_unified(network.address_network().unwrap(), ua);
            zaddr.encode()
        }
    };

    Ok(encoded)
}

pub fn decode_unified_address(network: &Network, ua: &str) -> anyhow::Result<DecodedUA> {
    let mut decoded_ua = DecodedUA {
        network: network.clone(),
        transparent: None,
        sapling: None,
        orchard: None,
    };
    if matches!(network, Network::JunoMainNetwork) {
        let (net, ua) = jaddr::unified::Address::decode(ua).map_err(|e| anyhow!("{e}"))?;
        if net != jaddr::unified::Network::Main {
            anyhow::bail!("Invalid network");
        }

        for recv in JContainer::items(&ua) {
            match recv {
                jaddr::unified::Receiver::Orchard(addr) => {
                    decoded_ua.orchard = Address::from_raw_address_bytes(&addr).into();
                }
                jaddr::unified::Receiver::Sapling(addr) => {
                    decoded_ua.sapling = PaymentAddress::from_bytes(&addr);
                }
                jaddr::unified::Receiver::P2pkh(addr) => {
                    decoded_ua.transparent = Some(TransparentAddress::PublicKey(addr));
                }
                jaddr::unified::Receiver::P2sh(addr) => {
                    decoded_ua.transparent = Some(TransparentAddress::Script(addr));
                }
                jaddr::unified::Receiver::Unknown { .. } => {}
            }
        }

        return Ok(decoded_ua);
    }

    // normal ZEC UA path
    let expected = network.address_network().unwrap();
    let (a_network, ua) = unified::Address::decode(ua)?;
    if expected != a_network {
        anyhow::bail!("Invalid network");
    }

    for recv in ua.items_as_parsed() {
        match recv {
            Receiver::Orchard(addr) => {
                decoded_ua.orchard = Address::from_raw_address_bytes(addr).into();
            }
            Receiver::Sapling(addr) => {
                decoded_ua.sapling = PaymentAddress::from_bytes(addr);
            }
            Receiver::P2pkh(addr) => {
                decoded_ua.transparent = Some(TransparentAddress::PublicKey(*addr));
            }
            Receiver::P2sh(_) => {}
            Receiver::Unknown { .. } => {}
        }
    }
    Ok(decoded_ua)
}

pub fn orchard_as_unified(network: &Network, address: &Address) -> String {
    if matches!(network, Network::JunoMainNetwork) {
        let jua = jaddr::unified::Address::try_from_items(vec![jaddr::unified::Receiver::Orchard(
            address.to_raw_address_bytes(),
        )])
        .expect("orchard-only UA is valid");
        return jua.encode(&jaddr::unified::Network::Main);
    }

    let ua = UnifiedAddress::from_receivers(Some(address.clone()), None, None).unwrap();
    ua.encode(network)
}
