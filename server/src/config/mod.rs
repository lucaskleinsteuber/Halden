//! The server's configuration file (`/etc/halden/config.toml` by default).
//!
//! Every setting has a sensible default, so an empty file is a valid configuration. Unknown keys
//! are rejected, so a typo never silently does nothing.

use std::{
    net::{IpAddr, Ipv6Addr},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::{fsutil, net::Cidr};

pub mod edit;
pub mod keys;

pub const DEFAULT_CONFIG_PATH: &str = "/etc/halden/config.toml";
pub const DEFAULT_PORT: u16 = 47130;
pub const DEFAULT_DATA_DIR: &str = "/var/lib/halden";
pub const DEFAULT_LIBRARY_DIR: &str = "/srv/halden/library";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub storage: StorageConfig,
    pub network: NetworkConfig,
    pub tls: TlsConfig,
    pub auth: AuthConfig,
    pub security: SecurityConfig,
    pub library: LibraryConfig,
    pub jobs: JobsConfig,
    pub backup: BackupConfig,
    pub mirror: MirrorConfig,
    pub update: UpdateConfig,
    pub share: ShareConfig,
    pub ai: AiConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// Name the apps show for this server.
    pub name: String,
    /// Address to listen on. `::` listens on every IPv4 and IPv6 address.
    pub bind: IpAddr,
    /// Port for HTTPS. 0 lets the system pick a free port (used by tests).
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            name: default_server_name(),
            bind: IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            port: DEFAULT_PORT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageConfig {
    /// Database, keys and caches. Best on the fast system disk.
    pub data_dir: PathBuf,
    /// Original photos and videos, in readable folders. Usually the big data disk.
    pub library_dir: PathBuf,
    /// Where an original goes inside the library, without the extension. Placeholders:
    /// `{user}`, `{year}`, `{month}`, `{day}`, `{date}` (2026-11-23), `{time}` (15-22-10),
    /// `{hour}`, `{minute}`, `{second}`, all in the local time where the photo was taken.
    pub path_template: String,
    /// Refuse uploads that would leave less than this much free space on the library disk.
    pub min_free_gb: u64,
    /// Unfinished uploads are thrown away after this many days without progress.
    pub upload_expiry_days: u32,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            data_dir: DEFAULT_DATA_DIR.into(),
            library_dir: DEFAULT_LIBRARY_DIR.into(),
            path_template: crate::library::paths::DEFAULT_TEMPLATE.into(),
            min_free_gb: 5,
            upload_expiry_days: 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NetworkConfig {
    /// Accept connections from public internet addresses. Off: only the home network,
    /// link-local addresses and Tailscale can connect.
    pub allow_public: bool,
    /// Extra networks allowed even when `allow_public` is off, e.g. `"203.0.113.0/24"`.
    pub allowed_networks: Vec<Cidr>,
    /// Announce the server in the home network (Bonjour), so the apps find it by themselves.
    pub bonjour: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            allow_public: false,
            allowed_networks: Vec::new(),
            bonjour: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TlsConfig {
    /// Your own certificate (PEM, full chain), e.g. from Tailscale or Let's Encrypt.
    /// Leave empty to use the certificate Halden creates during setup.
    pub cert_file: Option<PathBuf>,
    /// The private key belonging to `cert_file` (PEM).
    pub key_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// Allow signing in with username and password. Off: new devices can only be added by
    /// pairing (QR code from a signed-in device or `halden pair`).
    pub password_login: bool,
    /// Sign out devices that haven't been used for this many days. 0: never.
    pub device_inactive_days: u32,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            password_login: true,
            device_inactive_days: 365,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecurityConfig {
    /// Keep security log entries (sign-ins, new devices, account changes) this many days.
    /// 0: keep them forever.
    pub log_retention_days: u32,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            log_retention_days: 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryConfig {
    /// A photo without a location gets one suggested from the nearest photo in time with one,
    /// at most this many minutes before or after.
    pub location_suggest_minutes: u32,
    /// Photos stay in the trash this many days, then they are deleted for good.
    pub trash_days: u32,
    /// Devices learn about deletions for this many days; a device that syncs later starts over.
    pub tombstone_days: u32,
    /// Find photos that show the same picture (a smaller copy, a screenshot of it) and series
    /// of similar photos, by how they look. Works without models; with a search model it also
    /// finds copies that were cut or changed more.
    pub find_duplicates: bool,
    /// Each day at this time (the server's clock, "HH:MM") all photos are searched for
    /// duplicates once more, comparing only what wasn't compared before. Empty: never.
    /// Nothing is ever merged by itself.
    pub duplicate_scan_time: String,
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self {
            location_suggest_minutes: 120,
            trash_days: 30,
            tombstone_days: 90,
            find_duplicates: true,
            duplicate_scan_time: "03:00".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JobsConfig {
    /// Background jobs (thumbnails, conversions, mirroring) running at the same time. They run at
    /// the lowest priority, so uploads and the library stay fast.
    pub workers: u32,
    /// The phone sends thumbnails itself. Only if it hasn't after this many minutes does the
    /// server make them.
    pub thumbnail_delay_minutes: u32,
    /// An external tool (ffmpeg, libheif) is stopped after this many minutes.
    pub external_timeout_minutes: u32,
    /// A smaller copy of every big video, to play on the go (the phone sends its own, or the
    /// server makes it with ffmpeg).
    pub stream_versions: bool,
    /// The shorter side of the small copy, in pixels.
    pub stream_height: u32,
    /// Its video bit rate, in kbit/s.
    pub stream_kbps: u32,
}

impl Default for JobsConfig {
    fn default() -> Self {
        Self {
            workers: 1,
            thumbnail_delay_minutes: 10,
            external_timeout_minutes: 30,
            stream_versions: true,
            stream_height: 720,
            stream_kbps: 3000,
        }
    }
}

/// The models for faces and search. Halden ships no big models: the owner installs the ones
/// they want (`halden ai`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AiConfig {
    /// Face finding and search on this server at all.
    pub enabled: bool,
    /// Where models are kept (empty: `models` in the data folder).
    pub models_dir: Option<PathBuf>,
    /// The model for each task, by id (empty: the suggested one, if it is installed).
    pub faces_model: String,
    pub search_model: String,
    pub text_model: String,
    /// Processor threads a model may use (0: half of them, so the server stays quick).
    pub threads: u32,
    /// Find faces in the photos and group them into people.
    pub faces: bool,
    /// Make photos searchable in plain words (needs a search model).
    pub search: bool,
    /// Read the text in photos, so search finds receipts, signs and screenshots.
    pub text: bool,
    /// Keep the search model's text part loaded instead of closing it after 15 minutes without
    /// a search: the first search after a pause is quicker, but its memory (about 2 GB for
    /// SigLIP 2) stays taken.
    pub search_keep_loaded: bool,
    /// Tests only: stand-in models that turn colours and words into vectors and read text from
    /// a PNG's `Halden-Text` field, so search can be tested without gigabytes of models. Set by
    /// `HALDEN_FAKE_MODELS=1` in debug builds; never read from the config file.
    #[serde(skip)]
    pub fake_models: bool,
    /// Settings of the photo editing removed in 0.4.0: still read, so older config files keep
    /// working, and ignored.
    #[serde(skip_serializing)]
    pub background_model: Option<String>,
    #[serde(skip_serializing)]
    pub erase_model: Option<String>,
    #[serde(skip_serializing)]
    pub prompt_model: Option<String>,
    #[serde(skip_serializing)]
    pub prompt_timeout_minutes: Option<u32>,
    #[serde(skip_serializing)]
    pub imagegen: Option<PathBuf>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            models_dir: None,
            faces_model: String::new(),
            search_model: String::new(),
            text_model: String::new(),
            threads: 0,
            faces: true,
            search: true,
            text: true,
            search_keep_loaded: false,
            fake_models: cfg!(debug_assertions)
                && std::env::var_os("HALDEN_FAKE_MODELS").is_some_and(|v| v == "1"),
            background_model: None,
            erase_model: None,
            prompt_model: None,
            prompt_timeout_minutes: None,
            imagegen: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BackupConfig {
    /// Database backups kept in `<library>/.halden/backups/` (one is made every day).
    pub keep: u32,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self { keep: 14 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MirrorConfig {
    /// A second copy of every original, conversion and database backup, e.g. a USB disk or a
    /// mounted NAS folder. Set it with `halden mirror set <folder>`. Empty: no mirror, and the
    /// apps warn that there is only one copy.
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    /// Look for a new version once a day (only GitHub is asked). Installing always waits for
    /// the owner.
    pub check_daily: bool,
    /// Also offer test versions (GitHub pre-releases).
    pub beta: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            check_daily: true,
            beta: false,
        }
    }
}

/// Shared links (see `crate::share` and `docs/SHARING.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShareConfig {
    /// Shared links can be opened: their page is served on `listen`.
    pub enabled: bool,
    /// Where the page is served: plain HTTP, for a tunnel or proxy on this computer that brings
    /// the certificate (Tailscale Funnel, Cloudflare Tunnel, Caddy).
    pub listen: std::net::SocketAddr,
    /// The address people open, as the tunnel or proxy makes it reachable (`https://…`).
    pub public_url: String,
}

impl Default for ShareConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            listen: std::net::SocketAddr::from(([127, 0, 0, 1], 47131)),
            public_url: String::new(),
        }
    }
}

/// The computer's host name without a domain, or "Halden" when the host name is empty or a
/// machine-made id (some containers and VMs are named like `946e80f9-0794-…`).
pub fn default_server_name() -> String {
    friendly_name(&gethostname::gethostname().to_string_lossy())
}

fn friendly_name(host: &str) -> String {
    host.split('.')
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty() && name.len() <= 32 && uuid::Uuid::parse_str(name).is_err())
        .unwrap_or("Halden")
        .to_string()
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| {
            format!(
                "could not read the config file {} (run `halden setup` first)",
                path.display()
            )
        })?;
        let config: Config = toml::from_str(&text)
            .with_context(|| format!("the config file {} is not valid", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        if self.server.name.trim().is_empty() {
            bail!("server.name must not be empty");
        }
        let scan = &self.library.duplicate_scan_time;
        if !scan.is_empty() && clock_time(scan).is_none() {
            bail!("library.duplicate_scan_time must be a time like 03:00, or empty, not {scan:?}");
        }
        for (key, dir) in [
            ("storage.data_dir", &self.storage.data_dir),
            ("storage.library_dir", &self.storage.library_dir),
        ] {
            if !dir.is_absolute() {
                bail!("{key} must be an absolute path, not {}", dir.display());
            }
        }
        if self.storage.data_dir == self.storage.library_dir {
            bail!("storage.data_dir and storage.library_dir must be different folders");
        }
        crate::library::paths::PathTemplate::parse(&self.storage.path_template)
            .map_err(|problem| anyhow::anyhow!("storage.path_template: {problem}"))?;
        if let Some(mirror) = &self.mirror.path {
            if !mirror.is_absolute() {
                bail!(
                    "mirror.path must be an absolute path, not {}",
                    mirror.display()
                );
            }
            if mirror.starts_with(&self.storage.library_dir)
                || self.storage.library_dir.starts_with(mirror)
            {
                bail!("mirror.path must not be inside the library (or the other way round)");
            }
        }
        if self.tls.cert_file.is_some() != self.tls.key_file.is_some() {
            bail!("tls.cert_file and tls.key_file must be set together");
        }
        let public = self.share.public_url.trim();
        if !public.is_empty() && !public.starts_with("https://") && !public.starts_with("http://") {
            bail!("share.public_url must start with https:// (or http://)");
        }
        if self.share.enabled
            && self.share.listen.port() != 0
            && self.share.listen.port() == self.server.port
        {
            bail!("share.listen must use another port than server.port");
        }
        Ok(())
    }

    pub fn to_toml(&self) -> Result<String> {
        let body = toml::to_string_pretty(self).context("could not write the config")?;
        Ok(format!(
            "# Halden server configuration.\n\
             # Every key is optional. Change settings with `halden config set <key> <value>`\n\
             # (see `halden config list`); the server picks up changes by itself.\n\n{body}"
        ))
    }

    /// Writes a new config file atomically, readable by its owner and group only. To change an
    /// existing file, use [`edit::change`], which keeps its comments and layout.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        fsutil::write_atomic(path, self.to_toml()?.as_bytes(), 0o640)
    }

    pub fn db_path(&self) -> PathBuf {
        self.storage.data_dir.join("halden.db")
    }

    pub fn tls_dir(&self) -> PathBuf {
        self.storage.data_dir.join("tls")
    }

    /// True when the server uses the certificate Halden created (and apps pin it).
    pub fn uses_generated_certificate(&self) -> bool {
        self.tls.cert_file.is_none()
    }

    pub fn cert_path(&self) -> PathBuf {
        self.tls
            .cert_file
            .clone()
            .unwrap_or_else(|| self.tls_dir().join("cert.pem"))
    }

    pub fn key_path(&self) -> PathBuf {
        self.tls
            .key_file
            .clone()
            .unwrap_or_else(|| self.tls_dir().join("key.pem"))
    }

    /// Halden's own folder inside the library: uploads in progress and database backups.
    /// Kept on the library disk so a dead system disk loses nothing that can't be restored.
    pub fn library_meta_dir(&self) -> PathBuf {
        self.storage.library_dir.join(".halden")
    }

    /// Thumbnails and previews, named by their hash, on the fast disk.
    pub fn derived_dir(&self) -> PathBuf {
        self.storage.data_dir.join("derived")
    }

    /// The models for editing and face finding.
    pub fn models_dir(&self) -> PathBuf {
        self.ai
            .models_dir
            .clone()
            .unwrap_or_else(|| self.storage.data_dir.join("models"))
    }

    pub fn incoming_dir(&self) -> PathBuf {
        self.library_meta_dir().join("incoming")
    }

    pub fn backup_dir(&self) -> PathBuf {
        self.library_meta_dir().join("backups")
    }
}

/// "HH:MM" as hour and minute.
pub fn clock_time(text: &str) -> Option<(u32, u32)> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips() {
        let config = Config::default();
        let text = config.to_toml().unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed, config);
    }

    #[test]
    fn empty_file_is_valid() {
        let parsed: Config = toml::from_str("").unwrap();
        parsed.validate().unwrap();
        assert_eq!(parsed.server.port, DEFAULT_PORT);
        assert!(!parsed.network.allow_public);
        assert!(parsed.auth.password_login);
        assert_eq!(parsed.auth.device_inactive_days, 365);
        assert_eq!(parsed.security.log_retention_days, 90);
    }

    #[test]
    fn settings_of_the_removed_photo_editing_are_still_read() {
        let config: AiConfig = toml::from_str(
            "erase_model = \"lama\"\nprompt_timeout_minutes = 5\nimagegen = \"/x\"\n",
        )
        .unwrap();
        assert!(!toml::to_string(&config).unwrap().contains("erase_model"));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(toml::from_str::<Config>("[server]\nprot = 1\n").is_err());
    }

    #[test]
    fn relative_paths_and_half_tls_are_rejected() {
        let mut config = Config::default();
        config.storage.library_dir = "photos".into();
        assert!(config.validate().is_err());

        let mut config = Config::default();
        config.tls.cert_file = Some("/etc/ssl/halden.pem".into());
        assert!(config.validate().is_err());
    }

    #[test]
    fn host_names_become_friendly_server_names() {
        assert_eq!(friendly_name("homeserver.fritz.box"), "homeserver");
        assert_eq!(
            friendly_name("946e80f9-0794-4ce8-bb93-9d43726ddff6"),
            "Halden"
        );
        assert_eq!(friendly_name(""), "Halden");
    }

    #[test]
    fn networks_parse_from_strings() {
        let parsed: Config =
            toml::from_str("[network]\nallowed_networks = [\"203.0.113.0/24\"]\n").unwrap();
        assert_eq!(parsed.network.allowed_networks.len(), 1);
    }
}
