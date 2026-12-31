use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use n0_error::{e, stack_error};
use serde::Deserialize;
use tracing::warn;
use windows::Win32::{
    Foundation::NO_ERROR,
    NetworkManagement::IpHelper::{GetBestRoute2, MIB_IPFORWARD_ROW2},
    Networking::WinSock::{AF_INET, AF_INET6, SOCKADDR_INET},
};
use wmi::{FilterValue, WMIConnection};

pub(super) use super::netdev_impl::get_state;
use super::{DefaultRouteDetails, HomeRouter};

/// NectarLink patch: the router and own address Windows would send through, from its routing
/// table. `netdev` finds the same, but asks every adapter's router for its hardware address
/// first, and a VPN's or proxy's never answers: that took up to 3 s each time, on a thread of
/// the runtime. The addresses it's looked up for are the ones `netdev` uses.
pub(super) fn home_router() -> Option<HomeRouter> {
    let v4 = IpAddr::V4(Ipv4Addr::new(10, 254, 254, 254));
    let v6 = IpAddr::V6(Ipv6Addr::new(
        0xfdff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
    ));
    router_towards(v4).or_else(|| router_towards(v6))
}

fn router_towards(ip: IpAddr) -> Option<HomeRouter> {
    let destination = SOCKADDR_INET::from(SocketAddr::new(ip, 1));
    let mut route = MIB_IPFORWARD_ROW2::default();
    let mut source = SOCKADDR_INET::default();
    // SAFETY: the pointers are to locals that outlive the call, which only reads the first
    // and writes the others.
    let result =
        unsafe { GetBestRoute2(None, 0, None, &destination, 0, &mut route, &mut source) };
    if result != NO_ERROR {
        return None;
    }
    let gateway = to_ip(&route.NextHop).filter(|ip| !ip.is_unspecified())?;
    Some(HomeRouter {
        gateway,
        my_ip: to_ip(&source),
    })
}

fn to_ip(addr: &SOCKADDR_INET) -> Option<IpAddr> {
    // SAFETY: the family says which of the union's fields Windows wrote, and every bit
    // pattern is a valid address.
    unsafe {
        match addr.si_family {
            AF_INET => Some(IpAddr::V4(Ipv4Addr::from(
                addr.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes(),
            ))),
            AF_INET6 => Some(IpAddr::V6(Ipv6Addr::from(addr.Ipv6.sin6_addr.u.Byte))),
            _ => None,
        }
    }
}

/// API Docs: <https://learn.microsoft.com/en-us/previous-versions/windows/desktop/wmiiprouteprov/win32-ip4routetable>
#[derive(Deserialize, Debug)]
#[allow(non_camel_case_types, non_snake_case)]
struct Win32_IP4RouteTable {
    Name: String,
}

#[stack_error(derive, add_meta, std_sources, from_sources)]
#[non_exhaustive]
pub enum Error {
    #[allow(dead_code)] // not sure why we have this here?
    #[error("IO")]
    Io { source: std::io::Error },
    #[error("not route found")]
    NoRoute {},
    #[error("WMI")]
    Wmi { source: wmi::WMIError },
}

fn get_default_route() -> Result<DefaultRouteDetails, Error> {
    let wmi_con = WMIConnection::new()?;

    let query: HashMap<_, _> = [("Destination".into(), FilterValue::Str("0.0.0.0"))].into();
    let route: Win32_IP4RouteTable = wmi_con
        .filtered_query(&query)?
        .drain(..)
        .next()
        .ok_or_else(|| e!(Error::NoRoute))?;

    Ok(DefaultRouteDetails {
        interface_name: route.Name,
    })
}

pub async fn default_route() -> Option<DefaultRouteDetails> {
    // WMI uses COM which can deadlock on a tokio worker thread.
    match tokio::task::spawn_blocking(get_default_route).await {
        Ok(Ok(route)) => Some(route),
        Ok(Err(err)) => {
            warn!("failed to retrieve default route: {:#?}", err);
            None
        }
        Err(err) => {
            warn!("default route task panicked: {:#?}", err);
            None
        }
    }
}
