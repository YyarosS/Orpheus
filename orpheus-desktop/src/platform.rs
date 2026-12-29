use std::collections::BTreeMap;
use std::process::Command;

use orpheus_core::{
    AudioBackend, AudioBuffer, AudioDevice, AudioDeviceId, CommandAction, CoreError,
    SystemActionExecutor, SystemActionKind,
};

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

/// Платформенный аудио-бэкенд Linux (адаптер за трейтом `AudioBackend`).
#[derive(Debug, Default)]
pub struct LinuxAudioBackend {
    capturing: bool,
}

impl LinuxAudioBackend {
    #[must_use]
    pub fn new() -> Self {
        Self { capturing: false }
    }
}

impl AudioBackend for LinuxAudioBackend {
    fn list_devices(&self) -> Vec<AudioDevice> {
        Vec::new()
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
