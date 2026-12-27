use serde::{Deserialize, Serialize};
use zdd_net::wifi::{self, WifiError};

use crate::{AppError, AppResult, ErrorCode};

const SHORTEST: usize = 8;
const LONGEST: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct WifiPlace {
    pub name: String,
    pub strength: u8,
    pub locked: bool,
    pub needs_account: bool,
    pub saved: bool,
    pub joined: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct WifiView {
    pub has_adapter: bool,
    pub is_on: bool,
    pub places: Vec<WifiPlace>,
}

fn told(error: &WifiError) -> AppError {
    let code = match error {
        WifiError::WrongPassword => ErrorCode::Input,
        WifiError::NoAdapter | WifiError::OutOfReach => ErrorCode::NotFound,
        _ => ErrorCode::Network,
    };
    AppError::new(code, error.to_string())
}

pub async fn look(scan: bool) -> AppResult<WifiView> {
    let found = match wifi::look(scan).await {
        Err(WifiError::NoService) => return Ok(WifiView::default()),
        other => other.map_err(|error| told(&error))?,
    };
    let places = found.places.into_iter().map(|place| WifiPlace {
        name: place.name,
        strength: place.strength,
        locked: place.locked,
        needs_account: place.needs_account,
        saved: place.saved,
        joined: place.joined,
    });
    Ok(WifiView { has_adapter: found.has_adapter, is_on: found.is_on, places: places.collect() })
}

pub async fn join(name: &str, password: Option<&str>) -> AppResult<()> {
    if password.is_some_and(|password| !(SHORTEST..=LONGEST).contains(&password.len())) {
        return Err(AppError::new(ErrorCode::Input, "A Wi-Fi password has at least 8 characters."));
    }
    wifi::join(name, password).await.map_err(|error| told(&error))
}

pub async fn leave() -> AppResult<()> {
    wifi::leave().await.map_err(|error| told(&error))
}
