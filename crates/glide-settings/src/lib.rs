#![forbid(unsafe_code)]

use glide_engine::{Config, Features, Profile};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const SCHEMA: u32 = 1;
const MAX_FILE: u64 = 128 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    Dark,
    Light,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupDelay {
    #[default]
    Immediately,
    Three,
    Five,
    Ten,
    Thirty,
}

impl StartupDelay {
    pub const ALL: [Self; 5] = [
        Self::Immediately,
        Self::Three,
        Self::Five,
        Self::Ten,
        Self::Thirty,
    ];

    pub const fn seconds(self) -> u64 {
        match self {
            Self::Immediately => 0,
            Self::Three => 3,
            Self::Five => 5,
            Self::Ten => 10,
            Self::Thirty => 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    schema: u32,
    pub theme: Theme,
    pub collapsed: bool,
    pub profile: Profile,
    pub custom: Config,
    pub detection_features: Option<Features>,
    pub startup: bool,
    pub startup_minimized: bool,
    pub startup_protection: bool,
    pub startup_restore_profile: bool,
    pub startup_notification: bool,
    pub startup_delay: StartupDelay,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            theme: Theme::System,
            collapsed: false,
            profile: Profile::Adaptive,
            custom: Config::default(),
            detection_features: None,
            startup: false,
            startup_minimized: true,
            startup_protection: false,
            startup_restore_profile: true,
            startup_notification: false,
            startup_delay: StartupDelay::Immediately,
        }
    }
}

impl Settings {
    pub fn apply_named_profile(&mut self, config: Config) {
        self.custom = config;
        self.profile = Profile::Custom;
        // The named profile includes the effective switches at save time.
        self.detection_features = Some(config.features);
    }

    pub fn reset_calibration(&mut self) {
        self.custom.device_id = 0;
        self.custom.device_dpi = 0;
        self.custom.device_motion_hz = 0;
        self.custom.calibrated_step = 0.;
        self.custom.calibrated_efficiency = 0.;
        self.custom.surface_noise = 0.;
        self.custom.calibrated_speed = 0.0;
        self.custom.calibrated_acceleration = 0.0;
        self.custom.calibrated_prediction_speed = 0.0;
    }

    pub fn config(&self) -> Config {
        let mut config = if self.profile == Profile::Custom {
            self.custom
        } else {
            self.profile.config()
        };
        if let Some(features) = self.detection_features {
            config.features = features;
        }
        config
    }

    pub fn startup_profile(&self) -> Profile {
        if self.startup_restore_profile {
            self.profile
        } else {
            Profile::Adaptive
        }
    }

    fn check(&self) -> io::Result<()> {
        if self.schema != SCHEMA {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Settings schema {}", self.schema),
            ));
        }
        if !self.custom.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Custom protection values are outside safe bounds",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Totals {
    pub observed: u64,
    pub detected: u64,
    pub suppressed: u64,
    pub dropped: u64,
}

#[derive(Clone, Debug)]
pub struct Store(PathBuf);

impl Store {
    pub fn local() -> io::Result<Self> {
        let root = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is unavailable")
            })?;
        Ok(Self(root.join("Plexa").join("Glide")))
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn directory(&self) -> &Path {
        &self.0
    }

    /// Count runs that stopped before safe startup initialization completed.
    pub fn begin_startup(&self) -> io::Result<u8> {
        let file = self.0.join("startup-attempts.json");
        let previous: u8 = match read_json(&file) {
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error),
        };
        write_json(&file, &previous.saturating_add(1))?;
        Ok(previous)
    }

    pub fn finish_startup(&self) -> io::Result<()> {
        match fs::remove_file(self.0.join("startup-attempts.json")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    pub fn load(&self) -> io::Result<(Settings, Option<PathBuf>)> {
        let path = self.0.join("settings.json");
        match Self::import(&path) {
            Ok(settings) => Ok((settings, None)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Ok((Settings::default(), None))
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                let backup = self
                    .0
                    .join(format!("settings.corrupt.{}.json", unique_suffix()));
                fs::rename(path, &backup)?;
                Ok((Settings::default(), Some(backup)))
            }
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let path = self.0.join("settings.json");
        if let Err(error) = Self::import(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        Self::export(&path, settings)
    }

    pub fn import(path: &Path) -> io::Result<Settings> {
        // Read the version before decoding the current schema, even if a future
        // release changes the representation of individual fields.
        let document: serde_json::Value = read_json(path)?;
        if let Some(schema) = document.get("schema").and_then(serde_json::Value::as_u64)
            && schema != u64::from(SCHEMA)
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Settings schema {schema}"),
            ));
        }
        let settings: Settings = serde_json::from_value(document)?;
        settings.check()?;
        Ok(settings)
    }

    pub fn export(path: &Path, settings: &Settings) -> io::Result<()> {
        settings.check()?;
        write_json(path, settings)
    }

    pub fn totals(&self) -> io::Result<Totals> {
        match read_json(&self.0.join("statistics.json")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Totals::default()),
            result => result,
        }
    }

    pub fn save_totals(&self, totals: &Totals) -> io::Result<()> {
        write_json(&self.0.join("statistics.json"), totals)
    }

    pub fn save_profile(&self, name: &str, config: &Config) -> io::Result<()> {
        if !config.is_valid() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid protection values",
            ));
        }
        write_json(&self.profile_path(name)?, config)
    }

    pub fn load_profile(&self, name: &str) -> io::Result<Config> {
        let config: Config = read_json(&self.profile_path(name)?)?;
        config
            .is_valid()
            .then_some(config)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid profile"))
    }

    pub fn profiles(&self) -> io::Result<Vec<String>> {
        let directory = match fs::read_dir(self.0.join("profiles")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            result => result?,
        };
        let mut names = Vec::new();
        for entry in directory {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "json")
                && let Some(name) = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .and_then(|stem| stem.strip_prefix("profile-"))
                && valid_name(name)
            {
                names.push(name.to_owned());
            }
        }
        names.sort_unstable();
        Ok(names)
    }

    fn profile_path(&self, name: &str) -> io::Result<PathBuf> {
        if !valid_name(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use 1–48 ASCII letters, digits, spaces, hyphens, or underscores",
            ));
        }
        Ok(self.0.join("profiles").join(format!("profile-{name}.json")))
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.trim() == name
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" -_".contains(&byte))
}

fn unique_suffix() -> String {
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{}-{clock}-{sequence}", std::process::id())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Settings file exceeds 128 KiB",
        ));
    }
    serde_json::from_slice(&data).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".plexa-{}.tmp", unique_suffix()));
    let result = (|| {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let mut output = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut output, value)?;
        output.write_all(b"\n")?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
