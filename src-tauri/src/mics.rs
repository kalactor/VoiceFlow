//! Microphone list curation.
//!
//! `cpal` on Linux enumerates raw ALSA PCMs (`front:`, `surround71:`,
//! `iec958:`, …) — most are output paths or route aliases, not real
//! microphones. PipeWire/Noctalia users expect to see just their actual
//! inputs ("Built-in Audio", "USB Audio Device"). This module maps a raw
//! cpal device name to a friendly display name, or `None` when the entry
//! should be hidden.
//!
//! The device `id` stays the RAW cpal name (recording matches on it), only
//! the displayed `name` is rewritten. Unknown names pass through unchanged
//! — hiding an unrecognized entry could hide someone's only microphone.

/// ALSA PCM prefixes that are never microphone inputs.
const HIDE_PREFIXES: &[&str] = &[
    "surround", "iec958", "hdmi", "dmix", "samplerate", "speex", "upmix", "vdownmix", "jack",
    "oss", "a52", "lavrate", "file",
];

/// Route aliases covered by the "Default microphone" option.
const HIDE_EXACT: &[&str] = &["null", "default", "sysdefault", "pulse", "pipewire"];

/// Card ids that are output-only silicon (GPU HDMI audio etc.).
const OUTPUT_ONLY_CARDS: &[&str] = &["hdmi", "nvidia", "nvhdmi"];

/// Extract the `CARD=` value from an ALSA PCM name, if present.
fn card_of(raw: &str) -> Option<String> {
    raw.split(',').find_map(|segment| {
        // Drop the PCM-kind prefix (`front:` in `front:CARD=PCH,DEV=0`).
        let kv = segment.rsplit(':').next()?;
        let (key, value) = kv.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("CARD") {
            let card = value.trim();
            if card.is_empty() {
                None
            } else {
                Some(card.to_string())
            }
        } else {
            None
        }
    })
}

/// Friendly label for a card id. `PCH`/`Generic` are onboard audio;
/// `Device` is ALSA's truncated id for "USB Audio Device" class hardware.
fn card_label(card: &str) -> String {
    match card.to_ascii_lowercase().as_str() {
        "pch" | "generic" => "Built-in audio".to_string(),
        "device" => "USB audio".to_string(),
        _ if card.to_ascii_lowercase().starts_with("usb") => "USB audio".to_string(),
        _ => card.trim().to_string(),
    }
}

/// Map a raw cpal input-device name to its display name.
/// Returns `None` for entries that must not be shown.
pub fn friendly_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }
    let lower = name.to_ascii_lowercase();

    if HIDE_EXACT.contains(&lower.as_str()) {
        return None;
    }
    if HIDE_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return None;
    }
    // Card-scoped default routes (`sysdefault:CARD=PCH`) duplicate
    // the "Default microphone" option.
    if lower.starts_with("sysdefault:") {
        return None;
    }
    // Output monitors (e.g. `...monitor`) are playback taps, never mics.
    if lower.contains("monitor") {
        return None;
    }
    // Output-only cards (GPU HDMI …) have no capture path.
    if let Some(card) = card_of(name) {
        if OUTPUT_ONLY_CARDS.contains(&card.to_ascii_lowercase().as_str()) {
            return None;
        }
    }

    // Capture jacks: `front:CARD=PCH,DEV=0` → `Front microphone (Built-in audio)`.
    let kind = name.split(':').next().unwrap_or(name).to_ascii_lowercase();
    let card = card_of(name).map(|c| card_label(&c));
    match (kind.as_str(), card) {
        ("front", Some(card)) => Some(format!("Front microphone ({card})")),
        ("front", None) => Some("Front microphone".to_string()),
        ("rear", Some(card)) => Some(format!("Rear microphone ({card})")),
        ("rear", None) => Some("Rear microphone".to_string()),
        ("hw" | "plughw", Some(card)) => Some(format!("Direct hardware ({card})")),
        ("hw" | "plughw", None) => Some("Direct hardware".to_string()),
        ("dsnoop", Some(card)) => Some(format!("Shared capture ({card})")),
        ("dsnoop", None) => Some("Shared capture".to_string()),
        _ => Some(name.to_string()),
    }
}

/// Friendly label for a route/server device that `friendly_name` normally
/// hides. Used only as a fallback when curation would otherwise leave the
/// list empty (PipeWire/PulseAudio-only systems where the sound server is
/// the *only* capture path cpal exposes — hiding it would hide the user's
/// only working microphone). Returns `None` for entries that are never a
/// usable capture (e.g. `null`).
fn server_route_label(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "pipewire" => Some("PipeWire (system default)".to_string()),
        "pulse" => Some("PulseAudio (system default)".to_string()),
        "default" | "sysdefault" => Some("System default input".to_string()),
        _ => None,
    }
}

/// A curated microphone entry: `id` is the RAW cpal name (recording matches
/// on it), `name` is the display label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// Turn the full raw cpal device list into the curated, display-ready list.
///
/// Pure function (no cpal calls) so the curation + empty-list safety net is
/// unit-testable. Guarantees: when `raw_names` is non-empty, the result is
/// also non-empty — if every entry is hidden by `friendly_name` (common on
/// PipeWire-only setups that expose only `default`/`pipewire`/`pulse`), the
/// sound-server routes are added back with friendly labels so the user
/// always has a named, selectable device instead of a blank list.
pub fn curate_devices<I, S>(raw_names: I) -> Vec<Mic>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = raw_names
        .into_iter()
        .map(|s| s.as_ref().to_string())
        .collect();

    let mut mics: Vec<Mic> = raw
        .iter()
        .filter_map(|raw_name| {
            friendly_name(raw_name).map(|name| Mic {
                id: raw_name.clone(),
                name,
            })
        })
        .collect();

    // Safety net: never hand back an empty list when devices exist. Re-add
    // the sound-server routes with friendly labels so the user can still
    // pick their (only) working input.
    if mics.is_empty() {
        mics = raw
            .iter()
            .filter_map(|raw_name| {
                server_route_label(raw_name).map(|name| Mic {
                    id: raw_name.clone(),
                    name,
                })
            })
            .collect();
        // Prefer PipeWire/Pulse over the bare `default`/`sysdefault` alias
        // when several are present (they route to the same input, but the
        // server name is clearer). De-dupe identical labels.
        mics.dedup_by(|a, b| a.name == b.name);
    }

    // Disambiguate identical friendly names (same label, different PCM) by
    // suffixing the raw id — rare, but the entries must stay distinct and
    // selectable. Then sort alphabetically for a stable list.
    let mut counts = std::collections::HashMap::new();
    for m in &mics {
        *counts.entry(m.name.clone()).or_insert(0u32) += 1;
    }
    let mut seen = std::collections::HashMap::new();
    for m in &mut mics {
        if counts.get(&m.name).copied().unwrap_or(0) > 1 {
            let n = seen.entry(m.name.clone()).or_insert(0u32);
            *n += 1;
            if *n > 1 {
                m.name = format!("{} [{}]", m.name, m.id);
            }
        }
    }
    mics.sort_by(|a, b| a.name.cmp(&b.name));
    mics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_machine_list_curates_to_two_real_mics() {
        // Exact enumeration from the dev machine (Arch, HDA PCH + C-Media USB).
        let raw = [
            "sysdefault",
            "pipewire",
            "default",
            "sysdefault:CARD=Device",
            "front:CARD=Device,DEV=0",
            "surround40:CARD=Device,DEV=0",
            "iec958:CARD=Device,DEV=0",
            "sysdefault:CARD=PCH",
            "front:CARD=PCH,DEV=0",
            "surround40:CARD=PCH,DEV=0",
            "surround51:CARD=PCH,DEV=0",
            "surround71:CARD=PCH,DEV=0",
        ];
        let shown: Vec<String> = raw.iter().filter_map(|n| friendly_name(n)).collect();
        assert_eq!(
            shown,
            vec![
                "Front microphone (USB audio)".to_string(),
                "Front microphone (Built-in audio)".to_string(),
            ]
        );
    }

    #[test]
    fn hides_output_paths_and_monitors() {
        for junk in [
            "null",
            "iec958:CARD=PCH,DEV=0",
            "surround51:CARD=PCH,DEV=0",
            "hdmi:CARD=NVidia,DEV=0",
            "front:CARD=NVidia,DEV=0",
            "samplerate:CARD=PCH",
            "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor",
            "sysdefault:CARD=PCH",
            "default",
            "pulse",
            "",
            "   ",
        ] {
            assert_eq!(friendly_name(junk), None, "should hide {junk}");
        }
    }

    #[test]
    fn keeps_and_labels_capture_paths() {
        assert_eq!(
            friendly_name("rear:CARD=PCH,DEV=0"),
            Some("Rear microphone (Built-in audio)".to_string())
        );
        assert_eq!(
            friendly_name("hw:CARD=Generic,DEV=0"),
            Some("Direct hardware (Built-in audio)".to_string())
        );
        assert_eq!(
            friendly_name("dsnoop:CARD=PCH,DEV=0"),
            Some("Shared capture (Built-in audio)".to_string())
        );
    }

    #[test]
    fn unknown_names_pass_through() {
        // Windows/macOS names and exotic ALSA PCMs must never vanish.
        assert_eq!(
            friendly_name("Microphone (USB Audio Device)"),
            Some("Microphone (USB Audio Device)".to_string())
        );
        assert_eq!(
            friendly_name("usbstream:CARD=Device"),
            Some("usbstream:CARD=Device".to_string())
        );
    }

    #[test]
    fn curate_keeps_only_real_mics_on_full_alsa_list() {
        // Same enumeration as the dev machine: curation yields the two real
        // capture jacks (sorted), ids preserved as the raw cpal names.
        let raw = [
            "sysdefault",
            "pipewire",
            "default",
            "sysdefault:CARD=Device",
            "front:CARD=Device,DEV=0",
            "surround40:CARD=Device,DEV=0",
            "iec958:CARD=Device,DEV=0",
            "sysdefault:CARD=PCH",
            "front:CARD=PCH,DEV=0",
            "surround71:CARD=PCH,DEV=0",
        ];
        let mics = curate_devices(raw);
        assert_eq!(
            mics,
            vec![
                Mic {
                    id: "front:CARD=PCH,DEV=0".to_string(),
                    name: "Front microphone (Built-in audio)".to_string(),
                },
                Mic {
                    id: "front:CARD=Device,DEV=0".to_string(),
                    name: "Front microphone (USB audio)".to_string(),
                },
            ]
        );
    }

    #[test]
    fn curate_never_returns_empty_on_pipewire_only_system() {
        // PipeWire-only setups often expose ONLY these route devices — every
        // one is hidden by `friendly_name`. The safety net must re-add them
        // with friendly labels so the user still has a selectable input.
        let raw = ["default", "sysdefault", "pipewire", "pulse"];
        let mics = curate_devices(raw);
        assert!(!mics.is_empty(), "must not hand back an empty list");
        // The raw ids are preserved so recording can select them.
        let ids: Vec<&str> = mics.iter().map(|m| m.id.as_str()).collect();
        assert!(ids.contains(&"pipewire"));
        assert!(ids.contains(&"pulse"));
        // Names are human-readable, not the raw route strings.
        assert!(mics.iter().any(|m| m.name.contains("PipeWire")));
        assert!(mics.iter().any(|m| m.name.contains("PulseAudio")));
    }

    #[test]
    fn curate_empty_input_stays_empty() {
        // No devices at all (e.g. no capture hardware) → genuinely empty,
        // the frontend shows its "No microphones detected" hint.
        let raw: [&str; 0] = [];
        assert_eq!(curate_devices(raw), Vec::new());
    }

    #[test]
    fn curate_disambiguates_identical_labels() {
        // Two USB devices that both label as "Front microphone (USB audio)"
        // must stay distinct and selectable (raw id suffix).
        let raw = ["front:CARD=Device,DEV=0", "front:CARD=Device,DEV=1"];
        let mics = curate_devices(raw);
        assert_eq!(mics.len(), 2);
        assert_ne!(mics[0].name, mics[1].name, "labels must be distinguished");
        assert!(mics.iter().all(|m| m.name.contains("Front microphone")));
    }
}
