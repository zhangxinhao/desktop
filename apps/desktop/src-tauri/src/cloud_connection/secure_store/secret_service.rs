//! The Linux Secret Service, through `keyring`: one item per service and base address.

use super::StoreError;

/// Opens the item for one base address.
fn entry(service: &str, address: &str) -> Result<keyring::Entry, StoreError> {
    keyring::Entry::new(service, address).map_err(store_error)
}

/// Keeps the platform's explanation without anything that could be the secret.
fn store_error(error: keyring::Error) -> StoreError {
    StoreError(error.to_string())
}

/// Reads the stored value, or `None` when there is no item.
pub(super) fn read(service: &str, address: &str) -> Result<Option<String>, StoreError> {
    match entry(service, address)?.get_password() {
        Ok(raw) => Ok(Some(raw)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(store_error(error)),
    }
}

/// Replaces the stored value.
pub(super) fn write(service: &str, address: &str, value: &str) -> Result<(), StoreError> {
    entry(service, address)?
        .set_password(value)
        .map_err(store_error)
}

/// Removes the item; removing nothing is not an error.
pub(super) fn delete(service: &str, address: &str) -> Result<(), StoreError> {
    match entry(service, address)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(store_error(error)),
    }
}
