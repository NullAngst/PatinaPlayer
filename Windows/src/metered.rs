//! Whether Windows has the connection down as metered: a phone's hotspot,
//! or one somebody marked that way in Settings.

use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};

pub fn is_metered() -> bool {
    match cost() {
        Ok(c) => c == NetworkCostType::Fixed || c == NetworkCostType::Variable,
        Err(e) => {
            log::debug!("can't ask Windows whether the connection is metered: {e}");
            false
        }
    }
}

fn cost() -> windows::core::Result<NetworkCostType> {
    NetworkInformation::GetInternetConnectionProfile()?
        .GetConnectionCost()?
        .NetworkCostType()
}
