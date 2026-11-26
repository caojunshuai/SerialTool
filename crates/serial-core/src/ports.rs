use serde::Serialize;

use crate::demo::DEMO_PORT;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortInfo {
    pub port_name: String,
    pub label: String,
    pub kind: String,
    pub detail: Option<String>,
}

/// 枚举串口，第一项固定是内置演示设备
pub fn list_ports() -> Vec<PortInfo> {
    let mut ports = vec![PortInfo {
        port_name: DEMO_PORT.into(),
        label: "演示设备（模拟 Linux 终端）".into(),
        kind: "demo".into(),
        detail: Some("无需硬件".into()),
    }];

    match serialport::available_ports() {
        Ok(found) => {
            let mut real: Vec<PortInfo> = found
                .into_iter()
                .map(|info| {
                    let (kind, detail, vid_pid) = match &info.port_type {
                        serialport::SerialPortType::UsbPort(usb) => {
                            let detail = usb
                                .product
                                .clone()
                                .or_else(|| usb.manufacturer.clone())
                                .or_else(|| usb.serial_number.clone());
                            (
                                "usb".to_string(),
                                detail,
                                Some(format!("{:04X}:{:04X}", usb.vid, usb.pid)),
                            )
                        }
                        serialport::SerialPortType::BluetoothPort => {
                            ("bluetooth".to_string(), Some("蓝牙串口".to_string()), None)
                        }
                        _ => ("port".to_string(), None, None),
                    };
                    let label = match (&detail, &vid_pid) {
                        (Some(d), Some(v)) => format!("{} — {} ({})", info.port_name, d, v),
                        (Some(d), None) => format!("{} — {}", info.port_name, d),
                        _ => info.port_name.clone(),
                    };
                    PortInfo {
                        port_name: info.port_name,
                        label,
                        kind,
                        detail,
                    }
                })
                .collect();
            real.sort_by(|a, b| a.port_name.cmp(&b.port_name));
            ports.extend(real);
        }
        Err(err) => eprintln!("枚举串口失败: {err}"),
    }
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_port_is_listed_first() {
        let ports = list_ports();
        assert_eq!(ports[0].port_name, DEMO_PORT);
        assert_eq!(ports[0].kind, "demo");
    }
}
