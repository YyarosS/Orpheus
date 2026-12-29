use std::collections::BTreeMap;
use std::env;
use std::path::Path;
use std::process::Command;

use orpheus_core::{
    AudioBackend, AudioBuffer, AudioDevice, AudioDeviceId, AudioDeviceKind, AudioDirection,
    CommandAction, CoreError, SystemActionExecutor, SystemActionKind,
};
use tracing::{debug, info};

/// Интеграция с системным треем Linux (`ksni` / `zbus`).
#[derive(Debug, Default)]
pub struct TrayService {
    pub tooltip: String,
    pub listening_paused: bool,
}

impl TrayService {
    #[must_use]
    pub fn new() -> Self {
        Self {
            tooltip: "Orpheus — ожидание".to_owned(),
            listening_paused: false,
        }
    }

    pub fn update_status(&mut self, tooltip: impl Into<String>, listening_paused: bool) {
        self.tooltip = tooltip.into();
        self.listening_paused = listening_paused;
    }
}

/// Описание установленного приложения в ОС для редактора команд.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledDesktopApp {
    pub identifier: String,
    pub display_name: String,
    pub category: String,
}

/// Возвращает список установленных десктопных приложений Linux (`.desktop`).
/// Если окружение не содержит `.desktop`-файлов (например, в минимальном контейнере),
/// возвращает базовый ознакомительный список, проходящий через `ProtectedAppRegistry`.
#[must_use]
pub fn discover_desktop_apps() -> Vec<InstalledDesktopApp> {
    #[cfg(target_os = "linux")]
    {
        use freedesktop_desktop_entry::{Iter, default_paths, get_languages_from_env};

        let locales = get_languages_from_env();
        let mut by_id: BTreeMap<String, InstalledDesktopApp> = BTreeMap::new();

        for entry in Iter::new(default_paths()).entries(Some(&locales)) {
            if entry.no_display() || entry.hidden() {
                continue;
            }
            let Some(name) = entry.name(&locales) else {
                continue;
            };
            let display_name = name.trim().to_owned();
            if display_name.is_empty() {
                continue;
            }
            let id = format!("{}.desktop", entry.appid);
            let category = entry
                .generic_name(&locales)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    entry
                        .categories()
                        .and_then(|cats| cats.first().map(|c| translate_category(c).to_owned()))
                })
                .unwrap_or_else(|| "Приложение".to_owned());

            by_id.entry(id.clone()).or_insert(InstalledDesktopApp {
                identifier: id,
                display_name,
                category,
            });
        }

        if !by_id.is_empty() {
            let mut apps: Vec<_> = by_id.into_values().collect();
            apps.sort_by(|a, b| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            });
            return apps;
        }
    }

    vec![
        InstalledDesktopApp {
            identifier: "firefox.desktop".to_owned(),
            display_name: "Firefox".to_owned(),
            category: "Веб-браузер".to_owned(),
        },
        InstalledDesktopApp {
            identifier: "spotify.desktop".to_owned(),
            display_name: "Spotify".to_owned(),
            category: "Музыкальный плеер".to_owned(),
        },
        InstalledDesktopApp {
            identifier: "org.telegram.desktop.desktop".to_owned(),
            display_name: "Telegram".to_owned(),
            category: "Мессенджер".to_owned(),
        },
        InstalledDesktopApp {
            identifier: "kitty.desktop".to_owned(),
            display_name: "Терминал Kitty".to_owned(),
            category: "Эмулятор терминала".to_owned(),
        },
        InstalledDesktopApp {
            identifier: "org.keepassxc.KeePassXC.desktop".to_owned(),
            display_name: "KeePassXC".to_owned(),
            category: "Менеджер паролей".to_owned(),
        },
    ]
}

#[cfg(target_os = "linux")]
fn translate_category(cat: &str) -> &'static str {
    match cat {
        "Network" | "WebBrowser" => "Интернет и браузер",
        "AudioVideo" | "Audio" | "Video" => "Мультимедиа",
        "Development" => "Разработка",
        "Office" => "Офис",
        "Graphics" => "Графика",
        "System" | "TerminalEmulator" => "Система и терминал",
        "Utility" => "Утилита",
        "Game" => "Игры",
        "Settings" => "Настройки",
        _ => "Приложение",
    }
}

/// Обнаруженная аудиосистема ОС Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxAudioSystem {
    PipeWire,
    PulseAudio,
    Jack,
    Alsa,
}

/// Определяет активную аудиосистему ОС по глобальным переменным окружения
/// (`PIPEWIRE_RUNTIME_DIR`, `PIPEWIRE_REMOTE`, `PULSE_SERVER`, `PULSE_RUNTIME_PATH`,
/// `JACK_DEFAULT_SERVER`, `XDG_RUNTIME_DIR`, `ALSA_CARD`, `ALSA_PCM_CARD`, `AUDIODEV`).
#[must_use]
pub fn detect_audio_system() -> LinuxAudioSystem {
    detect_audio_system_from_env(|key| env::var(key).ok())
}

fn detect_audio_system_from_env<F>(get_env: F) -> LinuxAudioSystem
where
    F: Fn(&str) -> Option<String>,
{
    let non_empty = |key: &str| get_env(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());

    // 1. Явные переменные PipeWire
    if non_empty("PIPEWIRE_REMOTE").is_some() || non_empty("PIPEWIRE_RUNTIME_DIR").is_some() {
        return LinuxAudioSystem::PipeWire;
    }

    // 2. Явные переменные PulseAudio
    if non_empty("PULSE_SERVER").is_some() || non_empty("PULSE_RUNTIME_PATH").is_some() {
        return LinuxAudioSystem::PulseAudio;
    }

    // 3. Явные переменные JACK
    if non_empty("JACK_DEFAULT_SERVER").is_some() || non_empty("JACK_PROMISCUOUS_SERVER").is_some()
    {
        return LinuxAudioSystem::Jack;
    }

    // 4. Определение активного звукового сервера через XDG_RUNTIME_DIR
    if let Some(runtime_dir) = non_empty("XDG_RUNTIME_DIR") {
        let runtime_path = Path::new(&runtime_dir);
        if runtime_path.join("pipewire-0").exists() {
            return LinuxAudioSystem::PipeWire;
        }
        if runtime_path.join("pulse").join("native").exists() {
            return LinuxAudioSystem::PulseAudio;
        }
    }

    // 5. Явные переменные ALSA или безопасный fallback на ALSA
    if non_empty("ALSA_CARD").is_some()
        || non_empty("ALSA_PCM_CARD").is_some()
        || non_empty("AUDIODEV").is_some()
    {
        return LinuxAudioSystem::Alsa;
    }

    LinuxAudioSystem::Alsa
}

/// Платформенный аудио-бэкенд Linux (адаптер за трейтом `AudioBackend`).
#[derive(Debug)]
pub struct LinuxAudioBackend {
    audio_system: LinuxAudioSystem,
    capturing: bool,
}

impl Default for LinuxAudioBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxAudioBackend {
    #[must_use]
    pub fn new() -> Self {
        let audio_system = detect_audio_system();
        info!("Обнаружена аудиосистема ОС: {audio_system:?}");
        Self {
            audio_system,
            capturing: false,
        }
    }
}

impl AudioBackend for LinuxAudioBackend {
    fn list_devices(&self) -> Vec<AudioDevice> {
        let devices = match self.audio_system {
            LinuxAudioSystem::PipeWire => {
                let via_pactl = enumerate_via_pactl();
                if !via_pactl.is_empty() {
                    via_pactl
                } else {
                    let via_wpctl = enumerate_via_wpctl();
                    if !via_wpctl.is_empty() {
                        via_wpctl
                    } else {
                        enumerate_via_cpal()
                    }
                }
            }
            LinuxAudioSystem::PulseAudio => {
                let via_pactl = enumerate_via_pactl();
                if !via_pactl.is_empty() {
                    via_pactl
                } else {
                    enumerate_via_cpal()
                }
            }
            LinuxAudioSystem::Jack | LinuxAudioSystem::Alsa => {
                let via_cpal = enumerate_via_cpal();
                if !via_cpal.is_empty() {
                    via_cpal
                } else {
                    enumerate_via_pactl()
                }
            }
        };

        debug!(
            "Найдено аудиоустройств ({:?}): {}",
            self.audio_system,
            devices.len()
        );
        devices
    }

    fn start_capture(&mut self, _device_id: Option<&AudioDeviceId>) -> Result<(), CoreError> {
        self.capturing = true;
        Ok(())
    }

    fn stop_capture(&mut self) -> Result<(), CoreError> {
        self.capturing = false;
        Ok(())
    }

    fn play(
        &mut self,
        _device_id: Option<&AudioDeviceId>,
        _buffer: &AudioBuffer,
    ) -> Result<(), CoreError> {
        Ok(())
    }
}

fn run_command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn enumerate_via_pactl() -> Vec<AudioDevice> {
    let default_source = run_command_stdout("pactl", &["get-default-source"])
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let default_sink = run_command_stdout("pactl", &["get-default-sink"])
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut devices = Vec::new();

    if let Some(sources_json) = run_command_stdout("pactl", &["-f", "json", "list", "sources"]) {
        devices.extend(parse_pactl_json_devices(
            &sources_json,
            AudioDirection::Input,
            default_source.as_deref(),
        ));
    } else if let Some(short_sources) = run_command_stdout("pactl", &["list", "short", "sources"])
    {
        devices.extend(parse_pactl_short_devices(
            &short_sources,
            AudioDirection::Input,
            default_source.as_deref(),
        ));
    }

    if let Some(sinks_json) = run_command_stdout("pactl", &["-f", "json", "list", "sinks"]) {
        devices.extend(parse_pactl_json_devices(
            &sinks_json,
            AudioDirection::Output,
            default_sink.as_deref(),
        ));
    } else if let Some(short_sinks) = run_command_stdout("pactl", &["list", "short", "sinks"]) {
        devices.extend(parse_pactl_short_devices(
            &short_sinks,
            AudioDirection::Output,
            default_sink.as_deref(),
        ));
    }

    devices
}

fn parse_pactl_json_devices(
    json_str: &str,
    direction: AudioDirection,
    default_name: Option<&str>,
) -> Vec<AudioDevice> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json_str)
    else {
        return Vec::new();
    };

    let mut devices = Vec::new();
    for item in items {
        let Some(id_name) = item.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };

        let props = item.get("properties").and_then(serde_json::Value::as_object);

        // Исключаем мониторы устройств вывода из списка микрофонов
        if direction == AudioDirection::Input {
            let is_monitor_class = props
                .and_then(|p| p.get("device.class"))
                .and_then(serde_json::Value::as_str)
                .is_some_and(|c| c.eq_ignore_ascii_case("monitor"));
            if id_name.ends_with(".monitor") || is_monitor_class {
                continue;
            }
        }

        let description = item
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id_name);

        let form_factor = props
            .and_then(|p| p.get("device.form_factor"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let bus = props
            .and_then(|p| p.get("device.bus"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let active_port = item
            .get("active_port")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");

        let kind = infer_device_kind(id_name, description, form_factor, bus, active_port);

        devices.push(AudioDevice {
            id: AudioDeviceId(id_name.to_owned()),
            name: description.to_owned(),
            direction,
            kind,
            is_system_default: default_name == Some(id_name),
        });
    }

    devices
}

fn parse_pactl_short_devices(
    text: &str,
    direction: AudioDirection,
    default_name: Option<&str>,
) -> Vec<AudioDevice> {
    let mut devices = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let _index = parts.next();
        let Some(name) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if direction == AudioDirection::Input && name.ends_with(".monitor") {
            continue;
        }
        devices.push(AudioDevice {
            id: AudioDeviceId(name.to_owned()),
            name: name.to_owned(),
            direction,
            kind: infer_device_kind(name, name, "", "", ""),
            is_system_default: default_name == Some(name),
        });
    }
    devices
}

fn enumerate_via_wpctl() -> Vec<AudioDevice> {
    let Some(stdout) = run_command_stdout("wpctl", &["status"]) else {
        return Vec::new();
    };
    parse_wpctl_status_devices(&stdout)
}

fn parse_wpctl_status_devices(text: &str) -> Vec<AudioDevice> {
    let mut devices = Vec::new();
    let mut in_audio = false;
    let mut current_dir: Option<AudioDirection> = None;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed == "Audio" {
            in_audio = true;
            current_dir = None;
            continue;
        }
        if in_audio && (trimmed == "Video" || trimmed == "Settings") {
            break;
        }
        if !in_audio {
            continue;
        }

        if trimmed.contains("Sinks:") {
            current_dir = Some(AudioDirection::Output);
            continue;
        }
        if trimmed.contains("Sources:") {
            current_dir = Some(AudioDirection::Input);
            continue;
        }
        if trimmed.contains("Devices:")
            || trimmed.contains("Filters:")
            || trimmed.contains("Streams:")
            || trimmed.contains("Endpoints:")
        {
            current_dir = None;
            continue;
        }

        let Some(direction) = current_dir else {
            continue;
        };

        // Формат строки wpctl: " │  *   71. fifine SC1 Analog Stereo [vol: 1.00]"
        let cleaned = trimmed.trim_start_matches(['│', '├', '└', '─', ' ']);
        if cleaned.is_empty() {
            continue;
        }
        let (is_default, rest) = if let Some(after_star) = cleaned.strip_prefix('*') {
            (true, after_star.trim_start())
        } else {
            (false, cleaned)
        };

        let Some((id_part, name_part)) = rest.split_once('.') else {
            continue;
        };
        let id_str = id_part.trim();
        if id_str.is_empty() || !id_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let name = name_part
            .split('[')
            .next()
            .unwrap_or(name_part)
            .trim()
            .to_owned();
        if name.is_empty() {
            continue;
        }

        let kind = infer_device_kind(id_str, &name, "", "", "");
        devices.push(AudioDevice {
            id: AudioDeviceId(format!("wpctl:{id_str}")),
            name,
            direction,
            kind,
            is_system_default: is_default,
        });
    }

    devices
}

fn enumerate_via_cpal() -> Vec<AudioDevice> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let mut devices = Vec::new();

    let default_in = host
        .default_input_device()
        .and_then(|d| d.description().ok().map(|desc| desc.name().to_owned()));
    let default_out = host
        .default_output_device()
        .and_then(|d| d.description().ok().map(|desc| desc.name().to_owned()));

    if let Ok(inputs) = host.input_devices() {
        for dev in inputs {
            let Ok(desc) = dev.description() else {
                continue;
            };
            let name = desc.name().trim().to_owned();
            if name.is_empty() || is_alsa_noise_device(&name) {
                continue;
            }
            let is_default = default_in.as_deref() == Some(name.as_str());
            let kind = infer_device_kind(&name, &name, "", "", "");
            devices.push(AudioDevice {
                id: AudioDeviceId(format!("cpal:in:{name}")),
                name,
                direction: AudioDirection::Input,
                kind,
                is_system_default: is_default,
            });
        }
    }

    if let Ok(outputs) = host.output_devices() {
        for dev in outputs {
            let Ok(desc) = dev.description() else {
                continue;
            };
            let name = desc.name().trim().to_owned();
            if name.is_empty() || is_alsa_noise_device(&name) {
                continue;
            }
            let is_default = default_out.as_deref() == Some(name.as_str());
            let kind = infer_device_kind(&name, &name, "", "", "");
            devices.push(AudioDevice {
                id: AudioDeviceId(format!("cpal:out:{name}")),
                name,
                direction: AudioDirection::Output,
                kind,
                is_system_default: is_default,
            });
        }
    }

    devices
}

fn is_alsa_noise_device(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "null"
        || lower.starts_with("surround")
        || lower.starts_with("iec958")
        || lower.starts_with("spdif")
        || lower.starts_with("upmix")
        || lower.starts_with("vdownmix")
}

fn infer_device_kind(
    id: &str,
    description: &str,
    form_factor: &str,
    bus: &str,
    active_port: &str,
) -> AudioDeviceKind {
    let combined = format!(
        "{} {} {} {} {}",
        id.to_lowercase(),
        description.to_lowercase(),
        form_factor.to_lowercase(),
        bus.to_lowercase(),
        active_port.to_lowercase()
    );

    if combined.contains("bluetooth") || combined.contains("bluez") {
        AudioDeviceKind::Bluetooth
    } else if combined.contains("headset") || combined.contains("handsfree") {
        AudioDeviceKind::Headset
    } else if combined.contains("headphone") {
        AudioDeviceKind::Headphones
    } else if form_factor.eq_ignore_ascii_case("internal")
        || combined.contains("built-in")
        || bus.eq_ignore_ascii_case("pci")
    {
        AudioDeviceKind::BuiltIn
    } else {
        AudioDeviceKind::External
    }
}

/// Платформенный исполнитель разрешённых действий на Linux.
#[derive(Debug, Default)]
pub struct LinuxSystemActionExecutor;

impl SystemActionExecutor for LinuxSystemActionExecutor {
    fn execute(&self, action: &CommandAction) -> Result<(), String> {
        match action {
            CommandAction::LaunchApp(target) => {
                let id = target.identifier.trim();
                let mut cmd = if id.ends_with(".desktop") {
                    let mut c = Command::new("gtk-launch");
                    c.arg(id);
                    c
                } else {
                    Command::new(id)
                };
                cmd.spawn()
                    .map(|_| ())
                    .map_err(|err| format!("Не удалось запустить «{}»: {err}", target.display_name))
            }
            CommandAction::CloseApp(target) => {
                #[cfg(target_os = "linux")]
                {
                    use sysinfo::{ProcessesToUpdate, System};

                    let mut sys = System::new()
                        .map_err(|err| format!("Не удалось получить список процессов: {err}"))?;
                    sys.refresh_processes(ProcessesToUpdate::All, true);
                    let needle = target
                        .identifier
                        .trim()
                        .trim_end_matches(".desktop")
                        .to_lowercase();
                    let mut closed = false;
                    for process in sys.processes().values() {
                        let name = process.name().to_string_lossy().to_lowercase();
                        if name == needle || name.contains(&needle) {
                            let _ = process.kill();
                            closed = true;
                        }
                    }
                    if closed {
                        Ok(())
                    } else {
                        Err(format!(
                            "Процесс для «{}» не найден",
                            target.display_name
                        ))
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    Err(format!(
                        "Закрытие «{}» не поддерживается на текущей ОС",
                        target.display_name
                    ))
                }
            }
            CommandAction::SystemAction(kind) => execute_system_action(kind),
            CommandAction::RunShellScript { .. } => {
                Err("Выполнение shell-скриптов запланировано на последующие этапы".to_owned())
            }
            CommandAction::SendHotkey { .. } => {
                Err("Эмуляция горячих клавиш запланирована на последующие этапы".to_owned())
            }
        }
    }
}

fn execute_system_action(kind: &SystemActionKind) -> Result<(), String> {
    let (program, args): (&str, &[&str]) = match kind {
        SystemActionKind::VolumeUp => ("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%+"]),
        SystemActionKind::VolumeDown => ("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"]),
        SystemActionKind::VolumeMute => {
            ("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        }
        SystemActionKind::MediaPlayPause => ("playerctl", &["play-pause"]),
        SystemActionKind::MediaNext => ("playerctl", &["next"]),
        SystemActionKind::MediaPrevious => ("playerctl", &["previous"]),
        SystemActionKind::MediaStop => ("playerctl", &["stop"]),
        SystemActionKind::LockScreen => ("loginctl", &["lock-session"]),
        SystemActionKind::ToggleWifi(true) => ("nmcli", &["radio", "wifi", "on"]),
        SystemActionKind::ToggleWifi(false) => ("nmcli", &["radio", "wifi", "off"]),
        SystemActionKind::ToggleBluetooth(true) => ("bluetoothctl", &["power", "on"]),
        SystemActionKind::ToggleBluetooth(false) => ("bluetoothctl", &["power", "off"]),
        SystemActionKind::BrightnessUp => ("brightnessctl", &["set", "+10%"]),
        SystemActionKind::BrightnessDown => ("brightnessctl", &["set", "10%-"]),
        SystemActionKind::VolumeSet(level) => {
            let pct = format!("{}%", (*level).min(100));
            return Command::new("wpctl")
                .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &pct])
                .status()
                .map_err(|err| format!("Ошибка wpctl: {err}"))
                .and_then(|s| {
                    if s.success() {
                        Ok(())
                    } else {
                        Err("Не удалось установить громкость".to_owned())
                    }
                });
        }
        SystemActionKind::Custom(name) => {
            return Err(format!(
                "Пользовательское системное действие «{name}» не настроено"
            ));
        }
    };

    Command::new(program)
        .args(args)
        .status()
        .map_err(|err| format!("Ошибка запуска {program}: {err}"))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(format!("Команда {program} завершилась с ошибкой"))
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;

    fn env_lookup(map: HashMap<&'static str, String>) -> impl Fn(&str) -> Option<String> {
        move |key| map.get(key).cloned()
    }

    #[test]
    fn detects_audio_system_from_explicit_env_vars() {
        let mut pw = HashMap::new();
        pw.insert("PIPEWIRE_REMOTE", "pipewire-0".to_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(pw)),
            LinuxAudioSystem::PipeWire
        );

        let mut pa = HashMap::new();
        pa.insert("PULSE_SERVER", "unix:/run/user/1000/pulse/native".to_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(pa)),
            LinuxAudioSystem::PulseAudio
        );

        let mut jack = HashMap::new();
        jack.insert("JACK_DEFAULT_SERVER", "default".to_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(jack)),
            LinuxAudioSystem::Jack
        );

        let mut alsa = HashMap::new();
        alsa.insert("ALSA_CARD", "PCH".to_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(alsa)),
            LinuxAudioSystem::Alsa
        );
    }

    #[test]
    fn detects_pipewire_and_pulse_from_xdg_runtime_dir() {
        let base = std::env::temp_dir().join(format!("orpheus_audio_env_{}", std::process::id()));
        let pw_dir = base.join("pw");
        let pa_dir = base.join("pa");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&pw_dir).expect("create pw dir");
        fs::write(pw_dir.join("pipewire-0"), b"").expect("create pw marker");

        let mut pw_env = HashMap::new();
        pw_env.insert("XDG_RUNTIME_DIR", pw_dir.to_string_lossy().into_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(pw_env)),
            LinuxAudioSystem::PipeWire
        );

        fs::create_dir_all(pa_dir.join("pulse")).expect("create pa dir");
        fs::write(pa_dir.join("pulse").join("native"), b"").expect("create pa marker");
        let mut pa_env = HashMap::new();
        pa_env.insert("XDG_RUNTIME_DIR", pa_dir.to_string_lossy().into_owned());
        assert_eq!(
            detect_audio_system_from_env(env_lookup(pa_env)),
            LinuxAudioSystem::PulseAudio
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_pactl_json_and_filters_monitors() {
        let sources_json = r#"[
            {
                "name": "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor",
                "description": "Monitor of Built-in Audio Analog Stereo",
                "properties": { "device.class": "monitor", "device.bus": "pci" }
            },
            {
                "name": "alsa_input.usb-fifine.analog-stereo",
                "description": "fifine SC1 Analog Stereo",
                "properties": { "device.bus": "usb" }
            },
            {
                "name": "alsa_input.pci-0000_00_1f.3.analog-stereo",
                "description": "Built-in Audio Analog Stereo",
                "properties": { "device.form_factor": "internal", "device.bus": "pci" }
            }
        ]"#;

        let inputs = parse_pactl_json_devices(
            sources_json,
            AudioDirection::Input,
            Some("alsa_input.usb-fifine.analog-stereo"),
        );
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].name, "fifine SC1 Analog Stereo");
        assert!(inputs[0].is_system_default);
        assert_eq!(inputs[0].kind, AudioDeviceKind::External);
        assert_eq!(inputs[1].name, "Built-in Audio Analog Stereo");
        assert!(!inputs[1].is_system_default);
        assert_eq!(inputs[1].kind, AudioDeviceKind::BuiltIn);
    }

    #[test]
    fn parses_wpctl_status_sinks_and_sources() {
        let sample = "\
Audio
 ├─ Sinks:
 │      54. Built-in Audio Analog Stereo        [vol: 1.50]
 │  *   71. fifine SC1 Analog Stereo            [vol: 1.00]
 ├─ Sources:
 │      55. Built-in Audio Analog Stereo        [vol: 0.20]
 │  *   73. fifine SC1 Analog Stereo            [vol: 1.00]
Video
";
        let devices = parse_wpctl_status_devices(sample);
        assert_eq!(devices.len(), 4);
        assert!(devices.iter().any(|d| {
            d.direction == AudioDirection::Output
                && d.name == "fifine SC1 Analog Stereo"
                && d.is_system_default
        }));
        assert!(devices.iter().any(|d| {
            d.direction == AudioDirection::Input
                && d.name == "Built-in Audio Analog Stereo"
                && !d.is_system_default
        }));
    }
}
