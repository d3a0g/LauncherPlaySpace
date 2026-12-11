use super::sessions::Session;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub key: &'static str,
    pub confidence: &'static str,
    pub observed: f64,
    pub reference: Option<f64>,
    pub unit: &'static str,
    pub action: &'static str,
}

pub fn rules(session: &Session) -> Vec<Recommendation> {
    let mut result = Vec::new();
    if session.totals.samples < 5 {
        return result;
    }
    let add =
        |result: &mut Vec<Recommendation>, key, confidence, observed, reference, unit, action| {
            result.push(Recommendation {
                key,
                confidence,
                observed,
                reference,
                unit,
                action,
            });
        };

    let frame = session.frame.as_ref();
    let launch_target = session.target_fps();
    let struggling = frame
        .zip(launch_target)
        .is_some_and(|(f, target)| f.average_fps < f64::from(target) * 0.9);
    if let Some(frame) = frame {
        if frame.count >= 100 && frame.p99_ms > (frame.mean_ms * 2.).max(40.) {
            add(
                &mut result,
                "framePacing",
                "medium",
                frame.p99_ms,
                Some(frame.mean_ms),
                "ms",
                "repeatScene",
            );
        }
        let primary = session
            .hardware()
            .displays
            .iter()
            .find(|display| display.primary);
        let reference = launch_target.or_else(|| primary.and_then(|display| display.hertz));
        if let Some(target) =
            reference.filter(|_| frame.count >= 100 && frame.sync_interval.unwrap_or(0) > 0)
        {
            let target = f64::from(target);
            if (frame.average_fps - target).abs() <= target * 0.05 {
                add(
                    &mut result,
                    "syncLimit",
                    "low",
                    frame.average_fps,
                    Some(target),
                    "fps",
                    "reviewSync",
                );
            }
        }
    }

    if let Some(gpu) = super::sessions::main_gpu(session) {
        let adapter = &session.hardware().gpus[0];
        let busy = gpu.busy.average;
        if let Some(load) = busy.filter(|v| struggling && *v >= 93. && gpu.busy.count >= 5) {
            add(
                &mut result,
                "gpuPressure",
                "medium",
                load,
                Some(93.),
                "%",
                "reviewGraphics",
            );
        }
        if let Some(core) = session
            .totals
            .busiest_core
            .average
            .filter(|core| struggling && busy.is_some_and(|load| load < 80.) && *core >= 90.)
        {
            add(
                &mut result,
                "cpuPressure",
                "low",
                core,
                busy,
                "%",
                "reviewCpuSettings",
            );
        }
        if adapter.dedicated_bytes >= 512 * 1024 * 1024 && gpu.dedicated.count >= 5 {
            if let Some(bytes) = gpu.dedicated.average {
                let ratio = 100. * bytes / adapter.dedicated_bytes as f64;
                if ratio >= 92. {
                    add(
                        &mut result,
                        "vramPressure",
                        "low",
                        ratio,
                        Some(92.),
                        "%",
                        "reviewTextures",
                    );
                }
            }
        }
        if let Some((peak, warning)) = gpu
            .temp
            .max
            .zip(gpu.warning_temp)
            .filter(|_| gpu.hot_count >= 5)
        {
            add(
                &mut result,
                "thermalPressure",
                "medium",
                peak,
                Some(warning),
                "°C",
                "reviewCooling",
            );
        }
    }

    if let Some(free) = session
        .totals
        .ram_free
        .average
        .filter(|free| *free < 1024. * 1024. * 1024.)
    {
        add(
            &mut result,
            "ramPressure",
            "medium",
            free / (1024. * 1024. * 1024.),
            Some(1.),
            "GiB",
            "reviewMemory",
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn memory_evidence_requires_a_sample_window_and_cpu_is_not_inferred_from_average() {
        let session = serde_json::from_value::<Session>(json!({
            "totals":{"samples":6,"ramFree":{"average":536870912.0,"count":6},
            "cpu":{"average":100.0,"count":6}}
        }))
        .unwrap();
        let recommendations = rules(&session);
        assert_eq!(recommendations.len(), 1);
        assert_eq!(recommendations[0].key, "ramPressure");
        assert_eq!(recommendations[0].observed, 0.5);
    }
}
