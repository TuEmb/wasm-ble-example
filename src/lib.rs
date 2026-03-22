use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    window, BluetoothDevice, BluetoothRemoteGattCharacteristic, BluetoothRemoteGattServer,
    BluetoothRemoteGattService, RequestDeviceOptions,
};
use js_sys::{Array, Function, JsString, Object, Reflect, Uint8Array};
use std::cell::RefCell;

const IMU_STEP_SERVICE_UUID: &str = "324037a0-0000-1000-7450-bf445e5829a2";
const IMU_STEP_COUNT_CHAR_UUID: &str = "324037a1-0000-1000-7450-bf445e5829a2";
const IMU_STEP_RESET_CHAR_UUID: &str = "324037a2-0000-1000-7450-bf445e5829a2";
const OMI_NAME_PREFIX: &str = "Omi";

thread_local! {
    static STEP_COUNT_CHAR: RefCell<Option<BluetoothRemoteGattCharacteristic>> = RefCell::new(None);
    static STEP_RESET_CHAR: RefCell<Option<BluetoothRemoteGattCharacteristic>> = RefCell::new(None);
    static METRICS_CALLBACK: RefCell<Option<Function>> = RefCell::new(None);
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub fn set_metrics_callback(cb: &Function) {
    METRICS_CALLBACK.with(|f| *f.borrow_mut() = Some(cb.clone()));
}

#[wasm_bindgen]
pub async fn scan_ble_devices() -> Result<(), JsValue> {
    let navigator = window()
        .ok_or_else(|| JsValue::from_str("No browser window"))?
        .navigator();
    let bluetooth = navigator
        .bluetooth()
        .ok_or_else(|| JsValue::from_str("Bluetooth API not support for this browser"))?;

    let options = RequestDeviceOptions::new();
    options.set_accept_all_devices(false);

    let filters = Array::new();
    let filter = Object::new();
    Reflect::set(
        &filter,
        &JsValue::from_str("namePrefix"),
        &JsValue::from_str(OMI_NAME_PREFIX),
    )?;
    filters.push(&filter);
    Reflect::set(options.as_ref(), &JsValue::from_str("filters"), &filters)?;

    let optional_services = vec![JsString::from(IMU_STEP_SERVICE_UUID)];
    options.set_optional_services(&optional_services);

    let device_promise = bluetooth.request_device(&options);
    let device = JsFuture::from(device_promise).await?;
    let device: BluetoothDevice = device.dyn_into()?;

    let gatt = device.gatt().ok_or_else(|| JsValue::from_str("No GATT"))?;
    let server = JsFuture::from(gatt.connect()).await?;
    let server = server.dyn_into::<BluetoothRemoteGattServer>()?;

    let service = JsFuture::from(server.get_primary_service_with_str(IMU_STEP_SERVICE_UUID)).await?;
    let service: BluetoothRemoteGattService = service.dyn_into()?;

    let step_count_char = JsFuture::from(service.get_characteristic_with_str(IMU_STEP_COUNT_CHAR_UUID)).await?;
    let step_count_char: BluetoothRemoteGattCharacteristic = step_count_char.dyn_into()?;
    let step_reset_char = JsFuture::from(service.get_characteristic_with_str(IMU_STEP_RESET_CHAR_UUID)).await?;
    let step_reset_char: BluetoothRemoteGattCharacteristic = step_reset_char.dyn_into()?;

    STEP_COUNT_CHAR.with(|c| *c.borrow_mut() = Some(step_count_char));
    STEP_RESET_CHAR.with(|c| *c.borrow_mut() = Some(step_reset_char));

    let step_count = read_step_count().await?;
    publish_step_count(step_count)?;
    Ok(())
}

#[wasm_bindgen]
pub async fn read_step_count() -> Result<u32, JsValue> {
    let step_count_char = STEP_COUNT_CHAR
        .with(|c| c.borrow().clone())
        .ok_or_else(|| JsValue::from_str("No step count characteristic. Connect first."))?;

    let value = JsFuture::from(step_count_char.read_value()).await?;
    let data_view: js_sys::DataView = value.dyn_into()?;
    if data_view.byte_length() < 4 {
        return Err(JsValue::from_str("Invalid step count payload length"));
    }

    let buffer = data_view.buffer();
    let start = data_view.byte_offset() as u32;
    let byte_slice = Uint8Array::new(&buffer).subarray(start, start + 4);
    let mut payload = [0u8; 4];
    byte_slice.copy_to(&mut payload);

    let step_count = u32::from_le_bytes(payload);
    publish_step_count(step_count)?;
    Ok(step_count)
}

#[wasm_bindgen]
pub async fn reset_step_count() -> Result<(), JsValue> {
    let step_reset_char = STEP_RESET_CHAR
        .with(|c| c.borrow().clone())
        .ok_or_else(|| JsValue::from_str("No reset characteristic. Connect first."))?;

    let payload = Uint8Array::from([1u8].as_ref());
    JsFuture::from(step_reset_char.write_value_with_u8_array(&payload)?).await?;

    let _ = read_step_count().await?;
    Ok(())
}

fn publish_step_count(step_count: u32) -> Result<(), JsValue> {
    let metrics = Object::new();
    Reflect::set(
        &metrics,
        &JsValue::from_str("step-count"),
        &JsValue::from_f64(step_count as f64),
    )?;

    METRICS_CALLBACK.with(|cb| {
        if let Some(cb) = &*cb.borrow() {
            let _ = cb.call1(&JsValue::NULL, &metrics);
        }
    });

    Ok(())
}