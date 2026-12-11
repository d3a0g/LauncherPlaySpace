use super::Finding;
use regex::Regex;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    LazyLock,
};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS},
    System::EventLog::*,
};

struct EventHandle(isize);

impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe { EvtClose(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn log(
    channel: &str,
    xpath: &str,
    limit: usize,
    cancelled: &AtomicBool,
    mut process: impl FnMut(&str),
) -> std::result::Result<usize, &'static str> {
    let channel = wide(channel);
    let query = wide(xpath);
    let handle = unsafe {
        EvtQuery(
            0,
            channel.as_ptr(),
            query.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    };
    if handle == 0 {
        return Err(if unsafe { GetLastError() } == 5 {
            "permission"
        } else {
            "unavailable"
        });
    }
    let query = EventHandle(handle);
    let start = Instant::now();
    let mut read = 0;
    for _ in 0..limit {
        if cancelled.load(Ordering::Relaxed) {
            return Err("cancelled");
        }
        if start.elapsed() > Duration::from_secs(3) {
            return Err("timeout");
        }
        let mut event = 0;
        let mut count = 0;
        if unsafe { EvtNext(query.0, 1, &mut event, 200, 0, &mut count) } == 0 {
            return match unsafe { GetLastError() } {
                ERROR_NO_MORE_ITEMS => Ok(read),
                5 => Err("permission"),
                _ => Err("unavailable"),
            };
        }
        if count == 0 || event == 0 {
            continue;
        }
        let event = EventHandle(event);
        let mut bytes = 0;
        let mut properties = 0;
        let result = unsafe {
            EvtRender(
                0,
                event.0,
                EvtRenderEventXml,
                0,
                null_mut(),
                &mut bytes,
                &mut properties,
            )
        };
        if result != 0
            || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER
            || bytes > 64 * 1024
        {
            continue;
        }
        let mut xml = vec![0u16; (bytes as usize).div_ceil(2)];
        if unsafe {
            EvtRender(
                0,
                event.0,
                EvtRenderEventXml,
                bytes,
                xml.as_mut_ptr().cast(),
                &mut bytes,
                &mut properties,
            )
        } != 0
        {
            let xml = String::from_utf16_lossy(&xml);
            process(xml.trim_end_matches('\0'));
            read += 1;
        }
    }
    Ok(read)
}

static EVENT_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<EventID[^>]*>(\d+)</EventID>").unwrap());
static PROVIDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<Provider\s+Name=['"]([^'"]+)['"]"#).unwrap());
static DATA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<Data\s+Name=['"]([^'"]+)['"]>([^<]*)</Data>"#).unwrap());

fn normalized(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches("//?/")
        .to_lowercase()
}

fn application(xml: &str, path: &Path) -> Option<(u32, &'static str)> {
    let number = EVENT_ID
        .captures(xml)?
        .get(1)?
        .as_str()
        .parse::<u32>()
        .ok()?;
    let source = PROVIDER.captures(xml)?.get(1)?.as_str();
    if !matches!(
        (number, source),
        (1000, "Application Error")
            | (1002, "Application Hang")
            | (1001, "Windows Error Reporting")
    ) {
        return None;
    }
    let mut advisory_match = false;
    let mut exact = false;
    let mut exception = String::new();
    let expected = normalized(path.to_str()?);
    let file = path.file_name()?.to_str()?;
    for capture in DATA.captures_iter(xml) {
        let name = &capture[1];
        let value = html_escape::decode_html_entities(&capture[2]);
        if matches!(name, "AppPath" | "ExeFilePath" | "FullPath" | "Path") {
            exact |= normalized(&value) == expected;
        } else if matches!(name, "AppName" | "ExeFileName" | "P1") {
            advisory_match |= value.eq_ignore_ascii_case(file);
        } else if name == "ExceptionCode" {
            exception = value.to_ascii_lowercase();
        }
    }
    if exact {
        Some((
            number,
            super::exception_key(exception.trim_start_matches("0x")),
        ))
    } else if advisory_match {
        Some((number, "possibleGameEvent"))
    } else {
        None
    }
}

pub fn application_log(path: &Path, cancelled: &AtomicBool) -> Finding {
    let mut found = None;
    let outcome = log(
        "Application",
        "*[System[(EventID=1000 or EventID=1001 or EventID=1002) and TimeCreated[timediff(@SystemTime) <= 604800000]]]",
        160, cancelled, |xml| {
            if let Some(event) = application(xml, path) {
                if found.is_none() || found.is_some_and(|(_, key)| key == "possibleGameEvent" && event.1 != key) {
                    found = Some(event);
                }
            }
        },
    );
    match (found, outcome) {
        (Some((id, "possibleGameEvent")), _) => Finding::new(
            "possibleGameEvent",
            "warning",
            "eventLog",
            "low",
            "reliability",
        )
        .number(id as f64, "event"),
        (Some((id, key)), _) => Finding::new(key, "warning", "eventLog", "high", "reliability")
            .number(id as f64, "event"),
        (_, Err(reason)) => Finding::new(
            "applicationLog",
            reason,
            "eventLog",
            "unknown",
            "reliability",
        ),
        (_, _) => Finding::new("applicationLogSample", "checked", "eventLog", "medium", ""),
    }
}

pub fn disk_log(cancelled: &AtomicBool) -> Finding {
    let mut evidence = 0;
    let outcome = log(
        "System",
        "*[System[(EventID=7 or EventID=51 or EventID=55 or EventID=129 or EventID=153) and TimeCreated[timediff(@SystemTime) <= 604800000]]]",
        160, cancelled, |xml| {
            let provider = PROVIDER.captures(xml).map(|p| p[1].to_ascii_lowercase());
            if provider.as_deref().is_some_and(|p| matches!(p, "disk" | "ntfs" | "microsoft-windows-ntfs"
                | "storahci" | "stornvme" | "storport" | "microsoft-windows-storport" | "iastorac" | "iastorvd"))
            {
                evidence += 1;
            }
        },
    );
    match (evidence, outcome) {
        (n, _) if n > 0 => Finding::new(
            "storageEvents",
            "warning",
            "eventLog",
            "medium",
            "reliability",
        )
        .number(n as f64, "events"),
        (_, Err(reason)) => {
            Finding::new("storageLog", reason, "eventLog", "unknown", "reliability")
        }
        _ => Finding::new("storageLogSample", "checked", "eventLog", "medium", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_error_needs_the_registered_path_for_high_confidence() {
        let xml = r#"<Event><System><Provider Name='Application Error'/><EventID>1000</EventID></System>
            <Data Name='AppName'>example.exe</Data><Data Name='AppPath'>C:\Games\example.exe</Data>
            <Data Name='ExceptionCode'>0xc0000005</Data></Event>"#;
        assert_eq!(
            application(xml, Path::new(r"C:\Games\example.exe")),
            Some((1000, "accessViolation"))
        );
        assert_eq!(
            application(xml, Path::new(r"C:\Other\example.exe")),
            Some((1000, "possibleGameEvent"))
        );
        assert_eq!(application(xml, Path::new(r"C:\Games\other.exe")), None);
    }
}
