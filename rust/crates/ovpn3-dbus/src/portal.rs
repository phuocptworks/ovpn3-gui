use crate::{
    client::signal_stream,
    error::{DbusError, Result},
};
use futures_util::{Stream, StreamExt};
use ovpn3_core::auth::ValidatedWebUrl;
use std::{collections::HashMap, path::PathBuf};
use zbus::{Connection, OwnedObjectPath, OwnedVariant as OwnedValue, Proxy, Variant as Value};
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    System,
    Dark,
    Light,
}
fn scheme(value: OwnedValue) -> Result<ColorScheme> {
    let mut current: &Value<'_> = &value;
    for _ in 0..2 {
        if let Value::Variant(inner) = current {
            current = inner;
        } else {
            break;
        }
    }
    Ok(
        match u32::try_from(current).map_err(|_| DbusError::InvalidInput)? {
            1 => ColorScheme::Dark,
            2 => ColorScheme::Light,
            _ => ColorScheme::System,
        },
    )
}
pub async fn read_color_scheme(bus: &Connection) -> Result<ColorScheme> {
    let p = Proxy::new(bus, PORTAL, PATH, "org.freedesktop.portal.Settings").await?;
    let value: OwnedValue = p
        .call("Read", &("org.freedesktop.appearance", "color-scheme"))
        .await?;
    scheme(value)
}
pub async fn watch_color_scheme(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<ColorScheme>> + use<>> {
    let stream = signal_stream(
        bus,
        PORTAL,
        "org.freedesktop.portal.Settings",
        "SettingChanged",
        Some(PATH),
    )
    .await?;
    Ok(stream.filter_map(|msg| async move {
        match msg {
            Err(e) => Some(Err(e.into())),
            Ok(msg) => match msg.body().deserialize::<(String, String, OwnedValue)>() {
                Ok((namespace, key, value))
                    if namespace == "org.freedesktop.appearance" && key == "color-scheme" =>
                {
                    Some(scheme(value))
                }
                Ok(_) => None,
                Err(_) => Some(Err(DbusError::InvalidInput)),
            },
        }
    }))
}
/// UNVERIFIED: transport Portal kiểm tra bằng mock; OPEN_URL OpenVPN chưa được live capture.
pub async fn open_https_uri(
    bus: &Connection,
    parent_window: &str,
    validated: &ValidatedWebUrl,
) -> Result<()> {
    let p = Proxy::new(bus, PORTAL, PATH, "org.freedesktop.portal.OpenURI").await?;
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    let _: OwnedObjectPath = p
        .call("OpenURI", &(parent_window, validated.as_str(), options))
        .await?;
    Ok(())
}
pub fn decode_file_uri(uri: &str) -> Result<PathBuf> {
    let url = url::Url::parse(uri).map_err(|_| DbusError::InvalidInput)?;
    if url.scheme() != "file"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(DbusError::InvalidInput);
    }
    let path = url.to_file_path().map_err(|_| DbusError::InvalidInput)?;
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(DbusError::InvalidInput);
    }
    Ok(path)
}
pub async fn open_ovpn_file_chooser(
    bus: &Connection,
    parent_window: &str,
) -> Result<Option<PathBuf>> {
    let token = zeroize::Zeroizing::new(format!("ovpn3_{}", uuid::Uuid::new_v4().simple()));
    let sender = bus
        .unique_name()
        .ok_or(DbusError::Unavailable)?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let request_path = format!(
        "/org/freedesktop/portal/desktop/request/{sender}/{}",
        token.as_str()
    );
    let mut responses = signal_stream(
        bus,
        PORTAL,
        "org.freedesktop.portal.Request",
        "Response",
        Some(&request_path),
    )
    .await?;
    let p = Proxy::new(bus, PORTAL, PATH, "org.freedesktop.portal.FileChooser").await?;
    let filters = vec![("OpenVPN", vec![(0u32, "*.ovpn"), (0, "*.conf")])];
    let mut options = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("filters", Value::from(filters));
    options.insert("multiple", Value::from(false));
    let returned: OwnedObjectPath = p
        .call(
            "OpenFile",
            &(parent_window, "Chọn cấu hình OpenVPN", options),
        )
        .await?;
    if returned.as_str() != request_path {
        return Err(DbusError::InvalidInput);
    }
    let msg = responses.next().await.ok_or(DbusError::Unavailable)??;
    let (code, mut results): (u32, HashMap<String, OwnedValue>) = msg
        .body()
        .deserialize()
        .map_err(|_| DbusError::InvalidInput)?;
    match code {
        1 => Ok(None),
        0 => {
            let uris =
                Vec::<String>::try_from(results.remove("uris").ok_or(DbusError::InvalidInput)?)
                    .map_err(|_| DbusError::InvalidInput)?;
            if uris.len() != 1 {
                return Err(DbusError::InvalidInput);
            }
            Ok(Some(decode_file_uri(&uris[0])?))
        }
        _ => Err(DbusError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested_u32(level: usize, code: u32) -> OwnedValue {
        let mut v = Value::U32(code);
        for _ in 0..level {
            v = Value::Variant(Box::new(v));
        }
        OwnedValue::try_from(v).unwrap()
    }

    #[test]
    fn scheme_unwraps_single_and_nested_variants() {
        for (code, expected) in [
            (0u32, ColorScheme::System),
            (1u32, ColorScheme::Dark),
            (2u32, ColorScheme::Light),
        ] {
            let single = OwnedValue::from(code);
            assert_eq!(single.value_signature().to_string(), "u");
            assert_eq!(scheme(single).unwrap(), expected);

            let nested = nested_u32(1, code);
            assert_eq!(nested.value_signature().to_string(), "v");
            assert_eq!(scheme(nested).unwrap(), expected);

            let double_nested = nested_u32(2, code);
            assert_eq!(double_nested.value_signature().to_string(), "v");
            assert_eq!(scheme(double_nested).unwrap(), expected);
        }

        assert_eq!(scheme(nested_u32(3, 1)), Err(DbusError::InvalidInput));
        let wrong_type = OwnedValue::try_from(Value::from("dark")).unwrap();
        assert_eq!(scheme(wrong_type), Err(DbusError::InvalidInput));
    }
}
