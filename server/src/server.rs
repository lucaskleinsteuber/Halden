//! Starting, reloading and stopping the HTTPS server.
//!
//! [`Supervisor`] runs the server for `halden serve`. When the config file changes (the server
//! looks every few seconds, on `SIGHUP`, and right after an app changed a setting), it starts the
//! server again inside the same process with the new settings, in well under a second: the port
//! stays open the whole time, so devices just reconnect, and uploads continue where they were.
//! A config file that isn't valid is not used; the server goes on with the settings it has and
//! reports the problem (`halden doctor`, the apps).

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result};
use axum_server::{
    Handle,
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use tokio::{
    sync::{Notify, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    accounts,
    activity::Activity,
    api::{self, AppState},
    auth::password,
    config::Config,
    db, jobs,
    net::{HomeNetworkAcceptor, NetworkPolicy},
    seclog::{self, Event, Record},
    tls::{self, Fingerprint},
    upload::Uploads,
};

/// How long running requests get to finish when the server stops.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// When the server restarts with new settings. Uploads cut off continue right after.
const RESTART_GRACE: Duration = Duration::from_secs(2);
/// How long a stop waits for upload writers and background work to let go of their files.
const WORK_GRACE: Duration = Duration::from_secs(15);
/// How often the config file is checked for changes.
pub const CONFIG_POLL: Duration = Duration::from_secs(5);
const STREAM_WINDOW: u32 = 4 * 1024 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const HEADER_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HEADER_BYTES: u32 = 64 * 1024;
const CONNECTION_WINDOW: u32 = 16 * 1024 * 1024;
/// How often old log entries, codes and unused devices are cleaned up (also once at start).
const TIDY_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the mirror catches up and the backup status is refreshed (also once at start).
const BACKUP_EVERY: Duration = Duration::from_secs(60 * 60);

/// What the API may ask of the process that runs it: where the settings live, and to start
/// again with them.
#[derive(Clone)]
pub struct Control(Arc<ControlInner>);

struct ControlInner {
    config_path: Option<PathBuf>,
    restart: Notify,
    problem: RwLock<Option<String>>,
    started_at: i64,
    restarts: AtomicU64,
}

impl Default for Control {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Control {
    pub fn new(config_path: Option<PathBuf>) -> Self {
        Self(Arc::new(ControlInner {
            config_path,
            restart: Notify::new(),
            problem: RwLock::new(None),
            started_at: db::now_ms(),
            restarts: AtomicU64::new(0),
        }))
    }

    /// The config file, when the server was started from one (always, except in tests).
    pub fn config_path(&self) -> Option<&Path> {
        self.0.config_path.as_deref()
    }

    /// Starts the server again with the settings in the config file, once the current request
    /// has been answered.
    pub fn restart_soon(&self) {
        let control = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            control.0.restart.notify_one();
        });
    }

    /// Why the config file's newest contents are not in use, if they aren't.
    pub fn config_problem(&self) -> Option<String> {
        self.0.problem.read().ok().and_then(|p| p.clone())
    }

    fn set_problem(&self, problem: Option<String>) {
        if let Ok(mut current) = self.0.problem.write() {
            *current = problem;
        }
    }

    /// When the process started (Unix milliseconds).
    pub fn started_at(&self) -> i64 {
        self.0.started_at
    }

    /// How often the server restarted with new settings since the process started.
    pub fn restarts(&self) -> u64 {
        self.0.restarts.load(Ordering::SeqCst)
    }
}

pub struct RunningServer {
    pub addr: SocketAddr,
    pub fingerprint: Fingerprint,
    handle: Handle<SocketAddr>,
    task: JoinHandle<io::Result<()>>,
    tidying: JoinHandle<()>,
    backing_up: JoinHandle<()>,
    checking_updates: Option<JoinHandle<()>>,
    workers: jobs::Workers,
    activity: Activity,
    bonjour: Option<crate::bonjour::Announcement>,
    /// The page of shared links, when they are on (`[share] enabled`).
    pub share_addr: Option<SocketAddr>,
    sharing: Option<(oneshot::Sender<()>, JoinHandle<io::Result<()>>)>,
    db: db::Db,
    _lock: crate::fsutil::DataLock,
}

impl RunningServer {
    /// Stops accepting connections, lets running requests finish, then returns.
    pub async fn shutdown(self) -> Result<()> {
        self.stop(SHUTDOWN_GRACE).await
    }

    async fn stop(mut self, grace: Duration) -> Result<()> {
        if let Some(announcement) = self.bonjour.take() {
            let _ = tokio::task::spawn_blocking(move || announcement.stop()).await;
        }
        self.handle.graceful_shutdown(Some(grace));
        if let Some((stop, task)) = self.sharing.take() {
            let _ = stop.send(());
            let _ = tokio::time::timeout(grace, task).await;
        }
        let mut background = vec![self.tidying, self.backing_up];
        background.extend(self.checking_updates);
        for task in &background {
            task.abort();
        }
        let served = self.task.await;
        // Everything that could still hold the database (a tidy-up cut off in its transaction)
        // is really gone before the next server opens it.
        for task in background {
            let _ = task.await;
        }
        self.workers.shutdown().await;
        // Upload writers and photo decoding run on their own threads; the next server must not
        // start on the same files while they still write.
        if !self.activity.wait_idle(WORK_GRACE).await {
            tracing::warn!(
                busy = self.activity.count(),
                "background work did not finish in time"
            );
        }
        self.db.close().await;
        served
            .context("the server task failed")?
            .context("the server stopped with an error")
    }
}

/// Opens the database, loads the certificate and starts listening. Returns once the port is open.
pub async fn start(config: &Config) -> Result<RunningServer> {
    let listener = bind(config.server.bind, config.server.port)?;
    start_on(config, listener, Control::default()).await
}

/// Like [`start`], on a port that is already open.
pub async fn start_on(
    config: &Config,
    listener: TcpListener,
    control: Control,
) -> Result<RunningServer> {
    start_inner(config, listener, control, false).await
}

/// `again`: the server starts again in this process, so it waits a moment for the one before
/// to let go of the data folder.
async fn start_inner(
    config: &Config,
    listener: TcpListener,
    control: Control,
    again: bool,
) -> Result<RunningServer> {
    config.validate()?;
    let lock = if again {
        crate::fsutil::lock_data_dir_waiting(&config.storage.data_dir, Duration::from_secs(10))
            .await?
    } else {
        crate::fsutil::lock_data_dir(&config.storage.data_dir)?
    };
    let (tls_config, fingerprint) = tls::server_config(config)?;
    let pool = db::Db::open(&config.db_path()).await?;
    if let Err(error) = pool.optimize().await {
        tracing::warn!(%error, "could not optimise the database");
    }
    let server_id = db::server_id(&pool).await?;
    password::warm_up().await;

    let activity = Activity::default();
    let wake = Arc::new(Notify::new());
    let placing = Arc::new(tokio::sync::Mutex::new(()));
    let uploads = Arc::new(Uploads::new(
        config,
        wake.clone(),
        placing.clone(),
        activity.clone(),
    )?);
    let derived = config.derived_dir();
    let roots = crate::library::journal::Roots {
        library: &config.storage.library_dir,
        derived: &derived,
        mirror: config.mirror.path.as_deref(),
    };
    let recovered = crate::library::journal::recover(&pool, roots, &config.incoming_dir()).await?;
    if recovered != crate::library::journal::Recovered::default() {
        tracing::warn!(
            uploads_returned = recovered.uploads_returned,
            unrecorded_removed = recovered.unrecorded_removed,
            removed = recovered.removed,
            "finished file moves and removals a stop had interrupted"
        );
    }
    uploads.recover(&pool).await?;
    // Models stay open between uses; the API (search) and the background work share them.
    let sessions = crate::ai::onnx::Sessions::default();
    let search_index = crate::library::search::Index::default();
    let workers = jobs::Workers::start(
        config,
        pool.clone(),
        wake.clone(),
        placing,
        activity.clone(),
        (sessions.clone(), search_index.clone()),
    )
    .await?;

    let backup_status = Arc::new(crate::backup::mirror::StatusCell::default());
    back_up(&pool, config, &backup_status, &wake).await;

    let addr = listener.local_addr()?;
    let state = AppState::new(
        config,
        api::Services {
            server_id,
            fingerprint,
            port: addr.port(),
            db: pool.clone(),
            uploads: uploads.clone(),
            wake: wake.clone(),
            backup_status: backup_status.clone(),
            control,
            sessions,
            search_index,
        },
    );
    let app = api::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let acceptor = RustlsAcceptor::new(RustlsConfig::from_config(tls_config))
        .handshake_timeout(HANDSHAKE_TIMEOUT)
        .acceptor(HomeNetworkAcceptor::new(NetworkPolicy::from_config(
            &config.network,
        )));
    let handle = Handle::new();
    let mut server = axum_server::from_tcp(listener)?
        .acceptor(acceptor)
        .handle(handle.clone());
    tune_http(&mut server);
    let task = tokio::spawn(async move { server.serve(app).await });
    let (share_addr, sharing) = if config.share.enabled {
        let (addr, stop, task) = serve_shares(config, pool.clone(), again).await?;
        (Some(addr), Some((stop, task)))
    } else {
        (None, None)
    };
    let pool_for_stop = pool.clone();
    let tidying = tokio::spawn(keep_tidy(pool.clone(), config.clone(), uploads));
    let backing_up = tokio::spawn(keep_backed_up(pool, config.clone(), backup_status, wake));
    let checking_updates = (config.update.check_daily
        && std::env::var_os("HALDEN_NO_UPDATE_CHECK").is_none())
    .then(|| tokio::spawn(keep_up_to_date(config.clone())));
    let bonjour = if config.network.bonjour {
        let name = config.server.name.clone();
        let port = addr.port();
        tokio::task::spawn_blocking(move || {
            crate::bonjour::announce(&name, server_id, &fingerprint, port)
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };

    Ok(RunningServer {
        addr,
        fingerprint,
        handle,
        task,
        tidying,
        backing_up,
        checking_updates,
        workers,
        activity,
        bonjour,
        share_addr,
        sharing,
        db: pool_for_stop,
        _lock: lock,
    })
}

/// The page of shared links on its own listener (plain HTTP, see `crate::share`). Started again
/// in this process, it waits a moment for the one before to let go of the port.
async fn serve_shares(
    config: &Config,
    pool: db::Db,
    again: bool,
) -> Result<(SocketAddr, oneshot::Sender<()>, JoinHandle<io::Result<()>>)> {
    let address = config.share.listen;
    let tries = if again { 100 } else { 1 };
    let mut listener = None;
    for attempt in 0..tries {
        match tokio::net::TcpListener::bind(address).await {
            Ok(bound) => {
                listener = Some(bound);
                break;
            }
            Err(error) if attempt + 1 == tries => {
                return Err(error).with_context(|| {
                    format!("could not open {address} for shared links (share.listen)")
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    let listener = listener.context("no listener for shared links")?;
    let addr = listener.local_addr()?;
    let app = crate::share::page::router(
        pool,
        config.storage.library_dir.clone(),
        config.derived_dir(),
        config.server.name.clone(),
    )
    .into_make_service_with_connect_info::<SocketAddr>();
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
    });
    tracing::info!(%addr, "shared links are served");
    Ok((addr, stop, task))
}

/// What the supervised server currently is.
#[derive(Debug, Clone)]
pub struct Generation {
    /// 0 for the first start, then one more for every restart with new settings.
    pub number: u64,
    pub addr: SocketAddr,
    pub fingerprint: Fingerprint,
}

/// Runs the server from a config file and restarts it when the file changes. See the module
/// documentation.
pub struct Supervisor {
    stop: Option<oneshot::Sender<()>>,
    /// `None` once its end was collected.
    task: Option<JoinHandle<Result<()>>>,
    generation: watch::Receiver<Generation>,
    control: Control,
}

impl Supervisor {
    pub async fn start(config_path: &Path) -> Result<Self> {
        Self::start_polling(config_path, CONFIG_POLL).await
    }

    /// Like [`Supervisor::start`], looking at the config file every `poll`.
    pub async fn start_polling(config_path: &Path, poll: Duration) -> Result<Self> {
        let config = Config::load(config_path)?;
        let listener = bind(config.server.bind, config.server.port)?;
        let control = Control::new(Some(config_path.to_path_buf()));
        let server = start_on(&config, listener.try_clone()?, control.clone()).await?;
        let (generation_tx, generation) = watch::channel(Generation {
            number: 0,
            addr: server.addr,
            fingerprint: server.fingerprint,
        });
        let (stop, stop_rx) = oneshot::channel();
        let task = tokio::spawn(supervise(Supervised {
            path: config_path.to_path_buf(),
            config,
            listener,
            server: Some(server),
            control: control.clone(),
            stop: stop_rx,
            generation: generation_tx,
            poll,
        }));
        Ok(Self {
            stop: Some(stop),
            task: Some(task),
            generation,
            control,
        })
    }

    pub fn current(&self) -> Generation {
        self.generation.borrow().clone()
    }

    pub fn control(&self) -> &Control {
        &self.control
    }

    /// Waits until the server has restarted past generation `after`. An error says why it
    /// stopped instead.
    pub async fn restarted_after(&mut self, after: u64) -> Result<Generation> {
        if self.generation.wait_for(|g| g.number > after).await.is_ok() {
            return Ok(self.current());
        }
        match self.task.take() {
            Some(task) => match task.await.context("the server task failed")? {
                Ok(()) => anyhow::bail!("the server stopped"),
                Err(error) => Err(error),
            },
            None => anyhow::bail!("the server stopped"),
        }
    }

    pub async fn stop(mut self) -> Result<()> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        match self.task.take() {
            Some(task) => task.await.context("the server task failed")?,
            None => Ok(()),
        }
    }
}

struct Supervised {
    path: PathBuf,
    config: Config,
    listener: TcpListener,
    /// Only `None` for the moment between stopping and starting again.
    server: Option<RunningServer>,
    control: Control,
    stop: oneshot::Receiver<()>,
    generation: watch::Sender<Generation>,
    poll: Duration,
}

async fn supervise(mut s: Supervised) -> Result<()> {
    let mut seen = std::fs::read(&s.path).ok();
    let mut ticks = tokio::time::interval(s.poll);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticks.tick().await;
    #[cfg(unix)]
    let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()).ok();
    loop {
        let hangup_signal = async {
            #[cfg(unix)]
            if let Some(signal) = hangup.as_mut() {
                signal.recv().await;
                return;
            }
            std::future::pending::<()>().await;
        };
        let forced = tokio::select! {
            _ = &mut s.stop => break,
            () = hangup_signal => false,
            () = s.control.0.restart.notified() => true,
            _ = ticks.tick() => {
                let now = std::fs::read(&s.path).ok();
                if now == seen {
                    continue;
                }
                seen = now;
                false
            }
        };
        let next = match Config::load(&s.path) {
            Ok(next) => {
                s.control.set_problem(None);
                next
            }
            Err(error) => {
                let problem = format!("{error:#}");
                tracing::error!(
                    problem,
                    "the changed config file can't be used; keeping the old settings"
                );
                s.control.set_problem(Some(problem));
                if !forced {
                    continue;
                }
                s.config.clone()
            }
        };
        if next == s.config && !forced {
            continue;
        }
        restart(&mut s, next).await?;
    }
    match s.server.take() {
        Some(server) => server.shutdown().await,
        None => Ok(()),
    }
}

async fn restart(s: &mut Supervised, mut next: Config) -> Result<()> {
    tracing::info!("starting again with the changed settings");
    let old = std::mem::replace(&mut s.config, next.clone());
    // The old server is fully stopped before the next one opens the database.
    if let Some(running) = s.server.take()
        && let Err(error) = running.stop(RESTART_GRACE).await
    {
        tracing::warn!(
            error = format!("{error:#}"),
            "the server stopped with an error"
        );
    }
    if (next.server.bind, next.server.port) != (old.server.bind, old.server.port) {
        match bind(next.server.bind, next.server.port) {
            Ok(listener) => s.listener = listener,
            Err(error) => {
                tracing::error!(error = format!("{error:#}"), "keeping the old address");
                s.control.set_problem(Some(format!("{error:#}")));
                next.server.bind = old.server.bind;
                next.server.port = old.server.port;
            }
        }
    }
    let started = match start_inner(&next, s.listener.try_clone()?, s.control.clone(), true).await {
        Ok(started) => started,
        Err(error) => {
            let problem = format!("{error:#}");
            tracing::error!(
                problem,
                "the new settings could not be used; going on with the old ones"
            );
            s.control.set_problem(Some(problem));
            next = old;
            start_again(&next, s).await?
        }
    };
    s.config = next;
    s.control.0.restarts.fetch_add(1, Ordering::SeqCst);
    s.generation.send_modify(|generation| {
        generation.number += 1;
        generation.addr = started.addr;
        generation.fingerprint = started.fingerprint;
    });
    s.server = Some(started);
    Ok(())
}

/// Starts with settings that worked before. A start can fail for a moment (the disk is busy);
/// it is tried a few times before the process gives up (and systemd starts it anew).
async fn start_again(config: &Config, s: &Supervised) -> Result<RunningServer> {
    let mut wait = Duration::from_millis(500);
    let mut attempt = 1;
    loop {
        match start_inner(config, s.listener.try_clone()?, s.control.clone(), true).await {
            Ok(started) => return Ok(started),
            Err(error) if attempt < 5 => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    attempt,
                    "could not start again; trying once more"
                );
                tokio::time::sleep(wait).await;
                wait *= 2;
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// HTTP/2 as the apps use it: one connection carries hundreds of thumbnail requests at once, and
/// uploads must not be throttled by tiny flow-control windows (hyper starts with 64 KiB, which
/// caps an upload over Wi-Fi or Tailscale at a fraction of the line speed). 4 MiB per stream
/// covers a 100 ms round trip at 40 MB/s; the windows also cap how much an upload can have in
/// flight, so many uploads at once can't eat the memory. Pings find dead connections (a phone
/// that left the house) so they don't hold uploads open.
///
/// Slow or idle clients can't hold the server: a TLS handshake gets 10 s, HTTP/1 headers 15 s,
/// and HTTP/2 headers may be at most 64 KiB per request (hyper's default would allow 16 MiB).
fn tune_http<A>(server: &mut axum_server::Server<SocketAddr, A>) {
    server
        .http_builder()
        .http1()
        .header_read_timeout(HEADER_TIMEOUT);
    server
        .http_builder()
        .http2()
        .max_header_list_size(MAX_HEADER_BYTES)
        .initial_stream_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_concurrent_streams(256)
        .max_frame_size(256 * 1024)
        .max_send_buf_size(1024 * 1024)
        .keep_alive_interval(Duration::from_secs(20))
        .keep_alive_timeout(Duration::from_secs(20));
}

/// Makes the daily database backup (copied to the mirror too), lets the mirror catch up, and
/// refreshes the backup status the apps show.
async fn keep_backed_up(
    pool: db::Db,
    config: Config,
    status: std::sync::Arc<crate::backup::mirror::StatusCell>,
    wake: std::sync::Arc<tokio::sync::Notify>,
) {
    let start = tokio::time::Instant::now() + BACKUP_EVERY;
    let mut every_hour = tokio::time::interval_at(start, BACKUP_EVERY);
    loop {
        every_hour.tick().await;
        back_up(&pool, &config, &status, &wake).await;
    }
}

/// One round of [`keep_backed_up`]; public for tests.
pub async fn back_up(
    pool: &db::Db,
    config: &Config,
    status: &crate::backup::mirror::StatusCell,
    wake: &tokio::sync::Notify,
) {
    use crate::backup::{database, mirror};
    if database::due(config, db::now_ms()) {
        match database::make(pool, config).await {
            Ok(backup) => {
                tracing::info!(file = %backup.name, bytes = backup.size, "database backed up");
                if let Err(error) = mirror::mirror_backup(config, &backup.path).await {
                    tracing::warn!(%error, "could not copy the database backup to the mirror");
                }
            }
            Err(error) => tracing::error!(error = format!("{error:#}"), "database backup failed"),
        }
    }
    if config.mirror.path.is_some() {
        // Copies of deleted photos that waited for the mirror disk.
        let derived = config.derived_dir();
        let roots = crate::library::journal::Roots {
            library: &config.storage.library_dir,
            derived: &derived,
            mirror: config.mirror.path.as_deref(),
        };
        if let Err(error) = crate::library::journal::remove_pending(pool, roots).await {
            tracing::warn!(%error, "could not remove files of deleted photos");
        }
        match mirror::sweep(pool).await {
            Ok(0) => {}
            Ok(queued) => {
                tracing::info!(queued, "copying missing files to the mirror");
                wake.notify_waiters();
            }
            Err(error) => tracing::error!(%error, "could not check the mirror"),
        }
    }
    let current = mirror::compute_status(pool, config).await;
    if current.only_one_copy {
        tracing::warn!(
            mirror = ?current.mirror,
            "there is only one copy of the photos; set up a mirror with `halden mirror set`"
        );
    }
    status.set(current);
}

/// Looks for a new version 20 minutes after the start (at a random minute within the next hour,
/// so not every server asks GitHub at once), then once a day. Installing waits for the owner.
async fn keep_up_to_date(config: Config) {
    let first = Duration::from_secs(20 * 60 + rand::random::<u64>() % 3600);
    tokio::time::sleep(first).await;
    loop {
        match crate::update::check(&crate::update::Source::official(), config.update.beta).await {
            Ok(checked) => {
                crate::update::install::checked(&config, &checked);
                if let Some(found) = &checked.found {
                    tracing::info!(version = %found.version, "a new version of Halden is available");
                }
            }
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not look for a new version"
                )
            }
        }
        tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
    }
}

async fn keep_tidy(pool: db::Db, config: Config, uploads: std::sync::Arc<Uploads>) {
    let mut every_day = tokio::time::interval(TIDY_EVERY);
    loop {
        every_day.tick().await;
        tidy(&pool, &config).await;
        match uploads.expire(&pool, db::now_ms()).await {
            Ok(0) => {}
            Ok(expired) => tracing::info!(expired, "threw away unfinished uploads"),
            Err(error) => tracing::error!(%error, "could not tidy up uploads"),
        }
        if let Err(error) = pool.optimize().await {
            tracing::warn!(%error, "could not optimise the database");
        }
    }
}

/// Signs out devices unused for too long and removes old log entries and pairing codes.
pub async fn tidy(pool: &db::Db, config: &Config) {
    let now = db::now_ms();
    match accounts::tidy(
        pool,
        config.auth.device_inactive_days,
        config.security.log_retention_days,
        now,
    )
    .await
    {
        Ok(tidied) => {
            for (device, user) in &tidied.expired_devices {
                Record::new(Event::DeviceExpired)
                    .user(user)
                    .device(device)
                    .detail(format!(
                        "unused for more than {} days",
                        config.auth.device_inactive_days
                    ))
                    .write(pool)
                    .await;
            }
        }
        Err(error) => tracing::error!(%error, "could not tidy up accounts and devices"),
    }
    let derived = config.derived_dir();
    let roots = crate::library::trash::Roots {
        library: &config.storage.library_dir,
        derived: &derived,
        mirror: config.mirror.path.as_deref(),
    };
    match crate::library::trash::purge_expired(pool, roots, config.library.trash_days, now).await {
        Ok(0) => {}
        Ok(deleted) => tracing::info!(deleted, "deleted photos that were in the trash too long"),
        Err(error) => tracing::error!(%error, "could not empty the trash"),
    }
    match crate::library::sync::purge_tombstones(pool, config.library.tombstone_days, now).await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "removed old tombstones of deleted photos"),
        Err(error) => tracing::error!(%error, "could not remove old tombstones"),
    }
    match seclog::prune(pool, config.security.log_retention_days, now).await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "removed old security log entries"),
        Err(error) => tracing::error!(%error, "could not tidy up the security log"),
    }
}

/// Runs the server until SIGTERM (systemd stop) or Ctrl-C, picking up changed settings on the
/// way.
pub async fn run(config_path: &Path) -> Result<()> {
    let config = Config::load(config_path)?;
    let supervisor = Supervisor::start(config_path).await?;
    let running = supervisor.current();
    tracing::info!(
        name = %config.server.name,
        addr = %running.addr,
        fingerprint = %running.fingerprint,
        public = config.network.allow_public,
        "Halden server is running"
    );
    wait_for_stop_signal().await;
    tracing::info!("stopping");
    supervisor.stop().await
}

/// Listens on `ip:port`. If `::` is not possible because IPv6 is turned off on this computer,
/// falls back to every IPv4 address.
fn bind(ip: IpAddr, port: u16) -> Result<TcpListener> {
    match TcpListener::bind((ip, port)) {
        Ok(listener) => Ok(listener),
        Err(error)
            if ip == IpAddr::V6(Ipv6Addr::UNSPECIFIED)
                && error.kind() != io::ErrorKind::AddrInUse =>
        {
            tracing::warn!(%error, "IPv6 is not available, listening on IPv4 only");
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
                .with_context(|| format!("could not listen on port {port}"))
        }
        Err(error) => {
            let kind = error.kind();
            Err(error).with_context(|| match kind {
                io::ErrorKind::AddrInUse => format!(
                    "port {port} is already in use (is Halden already running? see `halden status`)"
                ),
                _ => format!("could not listen on {ip} port {port}"),
            })
        }
    }
}

async fn wait_for_stop_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
