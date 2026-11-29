//! The SDK token in the login Keychain (generic password). The value is read
//! only to hand it to the gadget's stdin; it is never logged or sent to the webview.

use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

const ACCOUNT: &str = "sdk-token";

pub fn get(service: &str) -> Option<String> {
    let bytes = get_generic_password(service, ACCOUNT).ok()?;
    let token = String::from_utf8(bytes).ok()?;
    (!token.is_empty()).then_some(token)
}

pub fn set(service: &str, token: &str) -> Result<(), ()> {
    let _ = delete_generic_password(service, ACCOUNT);
    set_generic_password(service, ACCOUNT, token.as_bytes()).map_err(|_| ())
}
