use serde::{Deserialize, Serialize};

use crate::commands::{AppTarget, VoiceCommand};

/// Категория защищённого приложения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProtectedCategory {
    Antivirus,
    Banking,
    PasswordManager,
    SensitiveData,
}

impl ProtectedCategory {
    #[must_use]
    pub fn display_ru(self) -> &'static str {
        match self {
            Self::Antivirus => "антивирусы и системы безопасности",
            Self::Banking => "банковские приложения",
            Self::PasswordManager => "менеджеры паролей",
            Self::SensitiveData => "приложения с конфиденциальными данными",
        }
    }
}

/// Этап, на котором сработала проверка безопасности.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SecurityCheckStage {
    Create,
    Edit,
    Import,
    Execute,
}

/// Шаблон сопоставления приложения в правиле защиты.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppMatcher {
    ExactIdentifier(String),
    IdentifierContains(String),
    IdentifierPrefix(String),
    DisplayNameContains(String),
    ProcessName(String),
    DesktopId(String),
}

impl AppMatcher {
    #[must_use]
    pub fn matches(&self, target: &AppTarget) -> bool {
        let id_lower = target.identifier.trim().to_lowercase();
        let name_lower = target.display_name.trim().to_lowercase();

        match self {
            Self::ExactIdentifier(pattern) => id_lower == pattern.trim().to_lowercase(),
            Self::IdentifierContains(pattern) => {
                let p = pattern.trim().to_lowercase();
                !p.is_empty() && id_lower.contains(&p)
            }
            Self::IdentifierPrefix(pattern) => {
                let p = pattern.trim().to_lowercase();
                !p.is_empty() && id_lower.starts_with(&p)
            }
            Self::DisplayNameContains(pattern) => {
                let p = pattern.trim().to_lowercase();
                !p.is_empty() && name_lower.contains(&p)
            }
            Self::ProcessName(pattern) => {
                let p = pattern.trim().to_lowercase();
                let base = id_lower
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(id_lower.as_str())
                    .trim_end_matches(".desktop")
                    .trim_end_matches(".exe");
                base == p
            }
            Self::DesktopId(pattern) => {
                let p = pattern.trim().to_lowercase();
                let p_stripped = p.trim_end_matches(".desktop");
                let id_stripped = id_lower.trim_end_matches(".desktop");
                id_lower == p || id_stripped == p_stripped
            }
        }
    }
}

/// Правило защиты категории приложений.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectedAppRule {
    pub category: ProtectedCategory,
    pub matchers: Vec<AppMatcher>,
}

impl ProtectedAppRule {
    #[must_use]
    pub fn new(category: ProtectedCategory, matchers: Vec<AppMatcher>) -> Self {
        Self { category, matchers }
    }

    #[must_use]
    pub fn matches(&self, target: &AppTarget) -> bool {
        self.matchers.iter().any(|m| m.matches(target))
    }
}

/// Запись о блокировке действия политикой защищённых приложений.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityViolation {
    pub target: AppTarget,
    pub category: ProtectedCategory,
    pub stage: SecurityCheckStage,
    pub message: String,
}

/// Реестр защищённых приложений (встроенный системный список + пользовательские дополнения).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectedAppRegistry {
    builtin_rules: Vec<ProtectedAppRule>,
    user_rules: Vec<ProtectedAppRule>,
}

impl Default for ProtectedAppRegistry {
    fn default() -> Self {
        Self::with_builtin_defaults()
    }
}

impl ProtectedAppRegistry {
    /// Создаёт реестр с предзаполненным встроенным списком защищённых категорий.
    #[must_use]
    pub fn with_builtin_defaults() -> Self {
        let builtin_rules = vec![
            ProtectedAppRule::new(
                ProtectedCategory::Antivirus,
                vec![
                    AppMatcher::IdentifierContains("kaspersky".to_owned()),
                    AppMatcher::IdentifierContains("clamav".to_owned()),
                    AppMatcher::IdentifierContains("clamtk".to_owned()),
                    AppMatcher::IdentifierContains("bitdefender".to_owned()),
                    AppMatcher::IdentifierContains("eset".to_owned()),
                    AppMatcher::IdentifierContains("avast".to_owned()),
                    AppMatcher::IdentifierContains("drweb".to_owned()),
                    AppMatcher::IdentifierContains("defender".to_owned()),
                    AppMatcher::IdentifierContains("malwarebytes".to_owned()),
                    AppMatcher::DisplayNameContains("antivirus".to_owned()),
                    AppMatcher::DisplayNameContains("антивирус".to_owned()),
                ],
            ),
            ProtectedAppRule::new(
                ProtectedCategory::Banking,
                vec![
                    AppMatcher::IdentifierContains("sberbank".to_owned()),
                    AppMatcher::IdentifierContains("tinkoff".to_owned()),
                    AppMatcher::IdentifierContains("tbank".to_owned()),
                    AppMatcher::IdentifierContains("alfabank".to_owned()),
                    AppMatcher::IdentifierContains("vtb".to_owned()),
                    AppMatcher::IdentifierContains("revolut".to_owned()),
                    AppMatcher::IdentifierContains("paypal".to_owned()),
                    AppMatcher::IdentifierContains("bank".to_owned()),
                    AppMatcher::DisplayNameContains("банк".to_owned()),
                    AppMatcher::DisplayNameContains("bank".to_owned()),
                ],
            ),
            ProtectedAppRule::new(
                ProtectedCategory::PasswordManager,
                vec![
                    AppMatcher::IdentifierContains("keepass".to_owned()),
                    AppMatcher::IdentifierContains("bitwarden".to_owned()),
                    AppMatcher::IdentifierContains("1password".to_owned()),
                    AppMatcher::IdentifierContains("lastpass".to_owned()),
                    AppMatcher::IdentifierContains("dashlane".to_owned()),
                    AppMatcher::IdentifierContains("enpass".to_owned()),
                    AppMatcher::IdentifierContains("seahorse".to_owned()),
                    AppMatcher::IdentifierContains("kwallet".to_owned()),
                    AppMatcher::IdentifierContains("gnome-keyring".to_owned()),
                    AppMatcher::DisplayNameContains("password".to_owned()),
                    AppMatcher::DisplayNameContains("парол".to_owned()),
                ],
            ),
            ProtectedAppRule::new(
                ProtectedCategory::SensitiveData,
                vec![
                    AppMatcher::IdentifierContains("veracrypt".to_owned()),
                    AppMatcher::IdentifierContains("cryptomator".to_owned()),
                    AppMatcher::IdentifierContains("kleopatra".to_owned()),
                    AppMatcher::IdentifierContains("authenticator".to_owned()),
                    AppMatcher::IdentifierContains("authy".to_owned()),
                    AppMatcher::IdentifierContains("aegis".to_owned()),
                    AppMatcher::IdentifierContains("gpg".to_owned()),
                    AppMatcher::DisplayNameContains("authenticator".to_owned()),
                ],
            ),
        ];

        Self {
            builtin_rules,
            user_rules: Vec::new(),
        }
    }

    /// Создаёт пустой реестр (удобно для изолированных тестов).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            builtin_rules: Vec::new(),
            user_rules: Vec::new(),
        }
    }

    pub fn add_user_rule(&mut self, rule: ProtectedAppRule) {
        self.user_rules.push(rule);
    }

    #[must_use]
    pub fn builtin_rules(&self) -> &[ProtectedAppRule] {
        &self.builtin_rules
    }

    #[must_use]
    pub fn user_rules(&self) -> &[ProtectedAppRule] {
        &self.user_rules
    }

    /// Проверяет целевое приложение по встроенным и пользовательским правилам.
    #[must_use]
    pub fn check_target(
        &self,
        target: &AppTarget,
        stage: SecurityCheckStage,
    ) -> Option<SecurityViolation> {
        let matched = self
            .builtin_rules
            .iter()
            .chain(self.user_rules.iter())
            .find(|rule| rule.matches(target));

        matched.map(|rule| SecurityViolation {
            target: target.clone(),
            category: rule.category,
            stage,
            message: format!(
                "Приложение «{}» ({}) нельзя задействовать из соображений безопасности (категория: {}).",
                target.display_name,
                target.identifier,
                rule.category.display_ru()
            ),
        })
    }

    /// Проверяет голосовую команду на обращение к защищённому приложению.
    #[must_use]
    pub fn check_command(
        &self,
        cmd: &VoiceCommand,
        stage: SecurityCheckStage,
    ) -> Option<SecurityViolation> {
        cmd.action
            .app_target()
            .and_then(|target| self.check_target(target, stage))
    }
}
