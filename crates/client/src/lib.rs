//! Browser client entry point.
//!
//! Phase 3 replaces this skeleton with the Bevy application. For now it proves
//! that the crate builds for `wasm32-unknown-unknown` and can start in a page.

/// Returns the protocol version the client skeleton was built against.
#[must_use]
pub fn protocol_version() -> u16 {
    protocol::PROTOCOL_VERSION
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("window is unavailable"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("document is unavailable"))?;

    if let Some(element) = document.get_element_by_id("status") {
        element.set_text_content(Some(
            "Client skeleton loaded. The Bevy client arrives in Phase 3.",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::protocol_version;

    #[test]
    fn reports_protocol_version() {
        assert_eq!(protocol_version(), 1);
    }
}
