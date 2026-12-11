use super::hardware::{Hardware, Sample};
use crate::windows_probe::{powershell, Probe};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Collector {
    pending: Option<Receiver<Option<Value>>>,
    last_started: Option<Instant>,
    reading: Option<Value>,
    cancelled: Arc<AtomicBool>,
}

impl Collector {
    pub fn fill(&mut self, info: &Hardware, sample: &mut Sample) {
        if let Some(result) = self.pending.as_ref().and_then(|job| match job.try_recv() {
            Ok(data) => Some(data),
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
            Err(mpsc::TryRecvError::Empty) => None,
        }) {
            self.pending = None;
            self.reading = result;
        }
        let interval = if self.reading.is_some() { 15 } else { 60 };
        if self.pending.is_none()
            && self
                .last_started
                .is_none_or(|last| last.elapsed().as_secs() >= interval)
        {
            let (send, receive) = mpsc::sync_channel(1);
            let stop = self.cancelled.clone();
            self.pending = Some(receive);
            self.last_started = Some(Instant::now());
            std::thread::spawn(move || {
                let _ = send.send(powershell(Probe::ExternalSensors, &stop).ok());
            });
        }
        if self
            .last_started
            .is_some_and(|last| last.elapsed() < Duration::from_secs(30))
        {
            if let Some(data) = &self.reading {
                merge(data, info, sample);
            }
        }
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn one<'a>(mut values: impl Iterator<Item = &'a Value>) -> Option<&'a Value> {
    let found = values.next()?;
    values.next().is_none().then_some(found)
}

fn key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn merge(data: &Value, info: &Hardware, sample: &mut Sample) {
    let Some(hardware) = data["hardware"].as_array() else {
        return;
    };
    let Some(readings) = data["readings"].as_array() else {
        return;
    };
    let query = |item: &Value, kind: &str, names: &[&str], min: f64, max: f64| {
        let id = item["Identifier"].as_str().filter(|s| !s.is_empty())?;
        for name in names {
            let value = one(readings.iter().filter(|reading| {
                reading["Parent"] == id && reading["SensorType"] == kind && reading["Name"] == *name
            }))
            .and_then(|r| r["Value"].as_f64())
            .filter(|v| (min..=max).contains(v));
            if value.is_some() {
                return value;
            }
        }
        None
    };

    if let Some(cpu) = one(hardware.iter().filter(|item| item["HardwareType"] == "Cpu")) {
        sample.cpu_temp = query(
            cpu,
            "Temperature",
            &["CPU Package", "Core (Tctl/Tdie)", "CPU (Tctl/Tdie)"],
            5.,
            135.,
        );
        sample.cpu_watts = query(cpu, "Power", &["CPU Package", "Package"], 0.1, 2000.);
    }
    for gpu in &mut sample.gpus {
        let Some(adapter) = info.gpus.iter().find(|item| item.key == gpu.key) else {
            continue;
        };
        let name = key(&adapter.name);
        if info
            .gpus
            .iter()
            .filter(|item| key(&item.name) == name)
            .count()
            != 1
        {
            continue;
        }
        let Some(device) = one(hardware.iter().filter(|item| {
            let kind = item["HardwareType"].as_str();
            let vendor = match adapter.vendor {
                0x1002 => Some("GpuAmd"),
                0x10de => Some("GpuNvidia"),
                0x8086 => Some("GpuIntel"),
                _ => None,
            };
            vendor.is_some()
                && kind == vendor
                && !name.is_empty()
                && item["Name"]
                    .as_str()
                    .is_some_and(|value| key(value) == name)
        })) else {
            continue;
        };
        if gpu.temp.is_none() {
            gpu.temp = query(device, "Temperature", &["GPU Core"], 5., 150.);
            // A WDDM warning threshold is only compared with a WDDM reading.
            gpu.warning_temp = None;
        }
        gpu.hotspot = query(
            device,
            "Temperature",
            &["GPU Hot Spot", "GPU Hotspot"],
            5.,
            150.,
        );
        gpu.watts = query(
            device,
            "Power",
            &["GPU Total Board Power", "GPU Board Power", "GPU Power"],
            0.1,
            2000.,
        );
        gpu.mhz = gpu
            .mhz
            .or_else(|| query(device, "Clock", &["GPU Core"], 1., 15_000.));
        gpu.fan_rpm = gpu
            .fan_rpm
            .or_else(|| query(device, "Fan", &["GPU Fan"], 0., 25_000.).map(|v| v.round() as u32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::performance::hardware::{Gpu, GpuSample};
    use serde_json::json;

    #[test]
    fn ambiguous_gpus_do_not_receive_optional_hotspot_readings() {
        let gpu = |key| Gpu {
            key,
            name: "Radeon RX Example".into(),
            vendor: 0x1002,
            ..Gpu::default()
        };
        let mut info = Hardware {
            gpus: vec![gpu("a".into()), gpu("b".into())],
            ..Hardware::default()
        };
        let data = json!({
            "hardware":[{"HardwareType":"GpuAmd","Identifier":"sample/1","Name":"Radeon RX Example"},
                {"HardwareType":"Cpu","Identifier":"sample/2","Name":"CPU"}],
            "readings":[{"Parent":"sample/1","Name":"GPU Hot Spot","SensorType":"Temperature","Value":64.0},
                {"Parent":"sample/2","Name":"CPU Package","SensorType":"Temperature","Value":42.0}]
        });
        let mut sample = Sample {
            gpus: vec![GpuSample {
                key: "a".into(),
                ..GpuSample::default()
            }],
            ..Sample::default()
        };
        merge(&data, &info, &mut sample);
        assert_eq!(sample.cpu_temp, Some(42.));
        assert_eq!(sample.gpus[0].hotspot, None);
        info.gpus.pop();
        merge(&data, &info, &mut sample);
        assert_eq!(sample.gpus[0].hotspot, Some(64.));
    }
}
