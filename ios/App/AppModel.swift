import AVFoundation
import Foundation
import GRDB
import HaldenFaces
import HaldenKit
import LockedCameraCapture
import Observation
import Photos
import UIKit
import UniformTypeIdentifiers

extension Notification.Name {
    /// A slow-motion video's slow part changed (the object is its id).
    static let haldenPlaybackChanged = Notification.Name("halden.playback-changed")
    /// A photo or video was edited (the object is its id).
    static let haldenEditChanged = Notification.Name("halden.edit-changed")
}

/// Everything the screens show and do. Lives as long as the app.
@MainActor
@Observable
final class AppModel {
    /// The server this phone belongs to; `nil` before pairing.
    private(set) var connection: ServerConnection?
    /// Newest first, without trash.
    private(set) var library: [LocalAsset] = []
    /// Library with multi-photo bursts collapsed to their cover photo for the grid.
    private(set) var gridLibrary: [LocalAsset] = []
    /// Cover asset id → shot count for bursts with at least two photos.
    private(set) var burstCounts: [String: Int] = [:]
    /// Goes up whenever `library` changes, so views can tell cheaply.
    private(set) var libraryVersion = 0
    /// The favourites in `library`, newest first.
    private(set) var favorites: [LocalAsset] = []
    /// The albums, in their order, with their cover and size.
    private(set) var albums: [AlbumSummary] = []
    /// The folders for albums.
    private(set) var folders: [LocalFolder] = []
    /// Trips found in the photos, to keep as albums.
    private(set) var trips: [TripSuggestion] = []
    private(set) var settings: AppSettings
    /// Uploads not finished yet, by asset id: how much of the file the server has (0…1).
    private(set) var uploads: [String: Double] = [:]
    private(set) var backup: BackupState?
    private(set) var reachable = false
    private(set) var problem: String?
    private(set) var busy = false
    /// The network right now, and why uploads wait (`nil` when everything may go).
    private(set) var network = NetworkSituation(kind: .wifi)
    private(set) var uploadsWaitBecause: String?
    /// "12 of 40" for the current round of uploads.
    private(set) var uploadSummary = UploadSummary()
    /// Days photos stay in the trash before they are deleted for good (the server says).
    private(set) var trashDays = 30
    /// The signed-in account owns the server: it may look after it.
    private(set) var isOwner = false
    /// New devices waiting for "That was me" or "Block".
    private(set) var unconfirmedDevices = 0
    /// Goes up when something (a control, the lock-screen camera) asks for the camera.
    private(set) var cameraRequests = 0
    /// Goes up when the library should come to the front (from the camera, which has no tab bar).
    private(set) var photosRequests = 0
    /// Goes up when Settings should come to the front (from the camera's own small tab bar).
    private(set) var settingsRequests = 0
    /// Goes up when Search should come to the front (from the camera's own small tab bar).
    private(set) var searchRequests = 0

    let database: HaldenDatabase
    let files: FileLocations
    let tokens: any TokenStore
    let settingsStore: any SettingsStore
    @ObservationIgnored private var saveTask: Task<Void, Never>?
    @ObservationIgnored private var resignObserver: NSObjectProtocol?
    let actions: Actions
    let pipeline: ImagePipeline
    /// Previews and originals for the full-screen view and sharing.
    let media: MediaFiles
    /// Apple Photos: taking over new photos, saving Halden's, deleting in both.
    let photos: PhotosSync
    /// The import of the photos that were in Apple Photos before Halden.
    private(set) var photosImport = PhotosImport()
    private let photosWatcher = PhotosWatcher()

    struct PhotosImport: Equatable {
        var imported = 0
        var running = false
        var done = false
        var startedOnce = false
    }
    /// Made at app start, so the camera is ready the moment its screen opens.
    let camera: CameraModel
    /// Uploads the system goes on with while Halden is in the background.
    let background: BackgroundUploads
    private var client: APIClient?
    /// The connection to the server, for pages that talk to it directly.
    var apiClient: APIClient? { client }
    private let networkWatcher = NetworkWatcher()
    private let uploadActivity = UploadActivity()
    private var observation: AnyDatabaseCancellable?
    private var uploadObservation: AnyDatabaseCancellable?
    private var albumObservation: AnyDatabaseCancellable?
    private var folderObservation: AnyDatabaseCancellable?
    private var working: Task<Void, Never>?
    @ObservationIgnored private let tripFinder: TripFinder
    private var findingTrips: Task<Void, Never>?

    /// The installation's own id: lets an owner block exactly this app installation.
    static var installationId: String {
        if let id = UserDefaults.standard.string(forKey: "installationId") { return id }
        let id = "ios-" + UUID().uuidString.lowercased()
        UserDefaults.standard.set(id, forKey: "installationId")
        return id
    }

    var device: DeviceDescription {
        DeviceDescription(name: UIDevice.current.name, platform: "ios", installationId: Self.installationId)
    }

    init(
        database: HaldenDatabase, files: FileLocations, tokens: any TokenStore,
        settings: any SettingsStore = DefaultsSettingsStore(), standInCamera: Bool = false,
        backgroundConfiguration: URLSessionConfiguration? = nil
    ) {
        self.database = database
        self.files = files
        self.tokens = tokens
        self.settingsStore = settings
        self.settings = settings.load()
        self.actions = Actions(database: database)
        self.tripFinder = TripFinder(database: database)
        self.pipeline = ImagePipeline(loader: ThumbnailLoader(files: files, client: nil))
        self.media = MediaFiles(files: files, client: nil)
        Task { [pipeline, media] in await pipeline.use(versions: media) }
        self.photos = PhotosSync(library: SystemPhotoLibrary(), database: database, files: files)
        self.camera = CameraModel.make(standIn: standInCamera)
        self.background = BackgroundUploads(database: database, files: files, configuration: backgroundConfiguration)
        camera.settings = { [weak self] in self?.settings ?? AppSettings() }
        camera.keepPhoto = { [weak self] photo, metadata in self?.keep(photo: photo, metadata: metadata) }
        camera.keepVideo = { [weak self] url, metadata in self?.keep(video: url, metadata: metadata) }
        camera.keepManual = { [weak self] manual in self?.update { $0.keptManual = manual } }
        camera.updateSettings = { [weak self] change in self?.update(change) }
        camera.prepare()
        resignObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.willResignActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.saveSettingsNow() }
        }
        networkWatcher.changed = { [weak self] situation in
            self?.network = situation
            // Back online, or onto Wi-Fi: go on at once instead of at the next round.
            self?.refresh()
        }
        networkWatcher.start()
        background.ended = { [weak self] in
            // A background upload ended: the thumbnails follow when the app is in front.
            Task { @MainActor in self?.backgroundUploadEnded() }
        }
        photosWatcher.changed = { [weak self] in self?.takeOverPhotos() }
        if (try? photosImportStarted()) == true { photosImport.startedOnce = true }
        observe()
        restore()
    }

    /// What may be uploaded now, by the settings and the network.
    var uploadPermit: UploadPermit {
        UploadRules.permit(on: network, atHome: atHome, settings: settings)
    }

    /// All photos in the same burst as `asset` (chronological), or `[asset]` when standalone.
    func burstMembers(for asset: LocalAsset) -> [LocalAsset] {
        Bursts.members(of: asset, in: library, chronological: true)
    }

    /// Opens the camera in the requested mode/side and triggers a short self-timer (Siri / Shortcuts).
    func openCameraForAction(mode: String, front: Bool, delay: Int) {
        cameraRequests += 1
        camera.startTimedCapture(mode: CameraMode(rawValue: mode) ?? .photo, front: front, delay: delay)
    }

    /// The server answers at its home-network address (not over Tailscale).
    var atHome: Bool {
        guard let host = client?.base.host() else { return false }
        return !Addresses.isTailscale(host)
    }

    /// Changes a setting and keeps it.
    func update(_ change: (inout AppSettings) -> Void) {
        let before = settings
        change(&settings)
        guard settings != before else { return }
        scheduleSave()
        // Upload rules or copies changed: apply them now.
        if before.uploadOverCellular != settings.uploadOverCellular
            || before.videosOnlyOnWiFi != settings.videosOnlyOnWiFi
            || before.onlyOnHomeNetwork != settings.onlyOnHomeNetwork
            || before.keepLocalCopies != settings.keepLocalCopies
        {
            refresh()
        }
    }

    /// Writes the settings a moment after the last change: dragging a slider changes them many
    /// times a second, and each write encodes them all. Leaving the app writes them at once.
    private func scheduleSave() {
        saveTask?.cancel()
        saveTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard let self, !Task.isCancelled else { return }
            self.saveSettingsNow()
        }
    }

    func saveSettingsNow() {
        saveTask?.cancel()
        saveTask = nil
        settingsStore.save(settings)
    }

    /// The app's real database, files and Keychain; for UI tests (`-ui-testing`) an empty
    /// in-memory world, and with `-ui-testing-signed-in` one that looks paired.
    static func make() -> AppModel {
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("-ui-testing") || arguments.contains("-ui-testing-signed-in") {
            let temporary = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            let database = try! HaldenDatabase()
            let files = try! FileLocations(root: temporary, caches: temporary.appendingPathComponent("caches"))
            if let index = arguments.firstIndex(of: "-ui-testing-library"), index + 1 < arguments.count,
                let count = Int(arguments[index + 1])
            {
                try! UITestWorld.fill(database, files: files, with: count)
            }
            // The simulator's Apple Photos outlives the tests: the stand-in camera's photos stay out.
            var testSettings = AppSettings()
            testSettings.saveToPhotos = false
            let model = AppModel(
                database: database, files: files, tokens: MemoryTokenStore(),
                settings: MemorySettingsStore(testSettings), standInCamera: true, backgroundConfiguration: .ephemeral)
            // Signed in to the real server the UI tests started (`ios/ui-tests.sh`).
            let environment = ProcessInfo.processInfo.environment
            if arguments.contains("-ui-testing-sign-in"), let server = environment["HALDEN_TEST_SERVER"],
                let password = environment["HALDEN_TEST_PASSWORD"], let colon = server.lastIndex(of: ":"),
                let port = Int(server[server.index(after: colon)...])
            {
                let address = String(server[..<colon])
                Task {
                    guard let info = try? await model.inspect(address: address, port: port) else { return }
                    await model.login(
                        address: address, port: port, fingerprint: info.fingerprint, username: "lucas",
                        password: password)
                }
            }
            if arguments.contains("-ui-testing-signed-in") {
                model.connection = ServerConnection(
                    serverId: "00000000-0000-0000-0000-000000000000", name: "Test server",
                    addresses: ["192.0.2.1"], port: 47130, fingerprint: String(repeating: "0", count: 64),
                    userId: "u", username: "test", deviceId: "d")
            }
            if arguments.contains("-ui-testing-duplicates") {
                model.duplicateStub = UITestWorld.DuplicateStub()
            }
            return model
        }
        do {
            let files = try FileLocations.standard()
            let path = files.originals.deletingLastPathComponent().appendingPathComponent("halden.sqlite").path
            return AppModel(database: try HaldenDatabase(path: path), files: files, tokens: KeychainTokenStore())
        } catch {
            fatalError("Halden can't open its own database: \(error)")
        }
    }

    private func observe() {
        observation =
            ValueObservation
            .tracking { db in
                try LocalAsset
                    .filter(sql: "trashedAt IS NULL AND deletedAt IS NULL AND hiddenAt IS NULL")
                    .order(sql: "takenAt DESC, id")
                    .fetchAll(db)
            }
            .start(in: database.writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { [weak self] assets in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.library = assets
                    let stacks = Bursts.collapse(assets)
                    self.gridLibrary = stacks.map(\.cover)
                    var counts: [String: Int] = [:]
                    for stack in stacks where stack.count > 1 {
                        counts[stack.cover.id] = stack.count
                    }
                    self.burstCounts = counts
                    self.favorites = assets.filter { $0.favoriteAt != nil }
                    self.libraryVersion += 1
                }
            }
        albumObservation =
            ValueObservation
            .tracking { db in try HaldenDatabase.albums(db) }
            .start(in: database.writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { [weak self] albums in
                MainActor.assumeIsolated { self?.albums = albums }
            }
        folderObservation =
            ValueObservation
            .tracking { db in try LocalFolder.order(sql: "sortOrder, name COLLATE NOCASE, id").fetchAll(db) }
            .start(in: database.writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { [weak self] folders in
                MainActor.assumeIsolated { self?.folders = folders }
            }
        uploadObservation =
            ValueObservation
            .tracking { db in try UploadItem.filter(sql: "state <> 'done'").fetchAll(db) }
            .start(in: database.writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { [weak self] items in
                MainActor.assumeIsolated {
                    // A Live Photo is two uploads: the grid shows them as one, by their bytes.
                    var progress: [String: (sent: Int64, size: Int64)] = [:]
                    for item in items {
                        let before = progress[item.assetId] ?? (0, 0)
                        progress[item.assetId] = (before.sent + item.sent, before.size + item.size)
                    }
                    self?.uploads = progress.mapValues { $0.size > 0 ? Double($0.sent) / Double($0.size) : 0 }
                    if let summary = try? self?.database.uploadSummary() { self?.uploadSummary = summary }
                    self?.showUploadActivity()
                }
            }
    }

    /// The server from the last time, with its token from the Keychain.
    private func restore() {
        guard let stored = try? database.server(), let token = tokens.token(for: stored.serverId) else { return }
        connection = stored.connection
        backup = stored.backup
        connect(stored.connection, token: token)
        photosWatcher.start()
    }

    private func connect(_ connection: ServerConnection, token: String) {
        guard let address = connection.addresses.first,
            let base = APIClient.base(address: address, port: connection.port)
        else { return }
        let first = APIClient(base: base, trust: .pinned(connection.fingerprint), token: token)
        client = first
        Task {
            await pipeline.use(ThumbnailLoader(files: files, client: first))
            await media.use(first)
        }
        work()
        // Home network or Tailscale: whichever address answers right now.
        Task { [weak self] in
            if let (found, _) = await Connector.reach(
                addresses: connection.addresses, port: connection.port,
                fingerprint: connection.fingerprint, serverId: connection.serverId)
            {
                let client = found.signedIn(with: token)
                self?.client = client
                if let self {
                    await self.pipeline.use(ThumbnailLoader(files: self.files, client: client))
                    await self.media.use(client)
                }
                self?.refresh()
            }
        }
    }

    // MARK: Pairing and signing in

    func pair(with link: PairingLink) async {
        await signIn { [device] in try await Connector.pair(link: link, device: device) }
    }

    /// Looks at a server before signing in with a password (the person compares the fingerprint).
    func inspect(address: String, port: Int) async throws -> ServerInfo {
        try await Connector.inspect(address: address, port: port)
    }

    func login(address: String, port: Int, fingerprint: String, username: String, password: String) async {
        await signIn { [device] in
            try await Connector.login(
                address: address, port: port, fingerprint: fingerprint, username: username,
                password: password, device: device)
        }
    }

    private func signIn(_ how: @escaping @Sendable () async throws -> (ServerConnection, String)) async {
        busy = true
        problem = nil
        defer { busy = false }
        do {
            let (connection, token) = try await how()
            try tokens.save(token, for: connection.serverId)
            try database.save(
                server: StoredServer(serverId: connection.serverId, connection: connection, syncSince: 0, backup: nil))
            self.connection = connection
            connect(connection, token: token)
            askForPhotosOnce()
        } catch {
            problem = error.localizedDescription
        }
    }

    func signOut() async {
        guard let connection else { return }
        camera.stopForSignOut()
        try? await client?.logout()
        tokens.remove(for: connection.serverId)
        try? database.forgetServer()
        client = nil
        working?.cancel()
        await background.cancelAll()
        self.connection = nil
        backup = nil
    }

    // MARK: Taking photos and videos

    /// A photo straight from the camera: written to disk first (away from the main thread), then
    /// into the library and the upload queue. The shutter never waits for the disk or the network.
    func keep(photo: TakenPhoto, metadata: UploadMetadata) {
        let id = UUID().uuidString.lowercased()
        let name = "\(id).\(photo.heic ? "heic" : "jpg")"
        let mimeType = photo.heic ? "image/heic" : "image/jpeg"
        store(what: "photo", assetId: id) { [database, files] in
            try photo.data.write(
                to: files.original(name), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            try Uploader.enqueue(
                database: database, files: files, assetId: id, fileName: name, kind: "photo",
                mimeType: mimeType, metadata: metadata)
            // A Live Photo's video, sent after the photo.
            if let movie = photo.liveVideo {
                let videoName = "\(id)-live.mov"
                try FileManager.default.moveItem(at: movie, to: files.original(videoName))
                try Uploader.enqueuePairedVideo(
                    database: database, files: files, assetId: id, fileName: videoName, mimeType: "video/quicktime")
            }
            // A Bayer DNG companion, sent after the processed photo.
            if let rawData = photo.rawData {
                let rawName = "\(id).dng"
                try rawData.write(
                    to: files.original(rawName),
                    options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
                try Uploader.enqueueRaw(database: database, files: files, assetId: id, fileName: rawName)
            }
            // Non-destructive aspect-ratio crop (16:9 or 1:1): Halden keeps the full original and
            // applies the crop everywhere; Apple Photos receives the cropped copy.
            if let edit = photo.edit, !edit.isEmpty {
                try Actions(database: database).correct(id, AssetCorrection(edit: .set(edit)))
            }
        }
    }

    /// A video the camera finished: moved next to the photos, then like a photo.
    func keep(video url: URL, metadata: UploadMetadata) {
        let id = UUID().uuidString.lowercased()
        let name = "\(id).mov"
        store(what: "video", assetId: id) { [database, files] in
            try FileManager.default.moveItem(at: url, to: files.original(name))
            try? (files.original(name) as NSURL).setResourceValue(
                URLFileProtection.completeUntilFirstUserAuthentication, forKey: .fileProtectionKey)
            try Uploader.enqueue(
                database: database, files: files, assetId: id, fileName: name, kind: "video",
                mimeType: "video/quicktime", metadata: metadata)
        }
    }

    private func store(what: String, assetId: String, _ work: @escaping @Sendable () throws -> Void) {
        Task.detached(priority: .userInitiated) { [weak self] in
            do {
                try work()
                await self?.work()
                await self?.saveToPhotos(assetId)
            } catch {
                await MainActor.run { self?.problem = "The \(what) could not be saved: \(error.localizedDescription)" }
            }
        }
    }

    // MARK: Working with the server

    /// Uploads what is waiting, then syncs. Again whenever there is something new, and every
    /// half minute while the app is open.
    func work() {
        guard working == nil, let client else { return }
        working = Task { [database, files, actions, weak self] in
            while !Task.isCancelled {
                let uploader = Uploader(database: database, files: files, client: client)
                let permit = self?.uploadPermit ?? .nothing
                self?.uploadsWaitBecause =
                    (try? database.pendingUploads().isEmpty) == false
                    ? UploadRules.reason(
                        for: permit, on: self?.network ?? .offline, atHome: self?.atHome ?? false,
                        settings: self?.settings ?? AppSettings())
                    : nil
                // Changes to photos already on the server go out first: a title or a trash
                // doesn't wait behind a long queue of uploads (photos still uploading hold theirs).
                if await actions.send(with: client) == .signedOut {
                    await self?.signOut()
                    return
                }
                await uploader.drain(permit: permit, skipping: await self?.background.running() ?? [])
                if self?.settings.makeSmallCopies == true,
                    await Self.makeSmallCopies(database: database, files: files) > 0
                {
                    await uploader.drain(permit: permit, skipping: await self?.background.running() ?? [])
                }
                if self?.settings.keepLocalCopies == false {
                    _ = try? LocalCopies.remove(database: database, files: files)
                }
                // Changes made here (trash, corrections, …) before the sync, so it shows them.
                if await actions.send(with: client) == .signedOut {
                    await self?.signOut()
                    return
                }
                var reachable = true
                do {
                    try await Syncer(database: database, client: client).run()
                    // Favourites changed on other devices go to Apple Photos too.
                    if let currentSettings = self?.settings {
                        await self?.photos.syncFavorites(settings: currentSettings)
                    }
                    if let currentSettings = self?.settings,
                        (try? await self?.photos.locateExistingScreenshots(settings: currentSettings, client: client))
                            ?? 0 > 0
                    {
                        _ = await actions.send(with: client)
                    }
                    let me = try await client.me()
                    self?.backup = me.backup
                    if let days = me.trashDays { self?.trashDays = days }
                    self?.isOwner = me.user.role == "owner"
                    self?.unconfirmedDevices = me.unconfirmedDevices
                } catch let error as APIError {
                    if case .unreachable = error { reachable = false }
                    if error.signedOut {
                        await self?.signOut()
                        return
                    }
                } catch {}
                self?.reachable = reachable
                // A few photos' text, then uploads and the sync get their turn again.
                if reachable, await self?.readPhotos(client) == true { continue }
                try? await Task.sleep(for: .seconds(30))
            }
        }
    }

    // MARK: Text in photos

    /// What this iPhone has read so far, to see what it costs.
    private(set) var textRead = UserDefaults.standard.integer(forKey: "textRead")
    private(set) var textSeconds = UserDefaults.standard.double(forKey: "textSeconds")
    private(set) var textRemaining = 0

    /// Whether the setting and the iPhone's state allow reading now.
    private func mayReadText() -> Bool {
        guard settings.textReading != .off, !ProcessInfo.processInfo.isLowPowerModeEnabled,
            ProcessInfo.processInfo.thermalState.rawValue < ProcessInfo.ThermalState.serious.rawValue
        else { return false }
        // A test run that brought the models along: the simulator has no charger.
        if settings.textReading == .open || ProcessInfo.processInfo.environment["HALDEN_TEST_MODELS"] != nil {
            return true
        }
        UIDevice.current.isBatteryMonitoringEnabled = true
        let state = UIDevice.current.batteryState
        return state == .charging || state == .full
    }

    /// Reads the text of a few photos for the server. True when it did (there may be more).
    @discardableResult
    func readPhotoText(_ client: APIClient) async -> Bool {
        guard mayReadText() else { return false }
        let reader = PhotoTextReader(database: database, files: files, client: client)
        // Previews of photos that aren't here are fetched, but not over the mobile network.
        let fetch = !network.expensive && !network.constrained
        // An older server doesn't know the list: nothing to do then.
        let round = try? await reader.round(limit: 10, fetch: fetch) { [weak self] in
            await self?.mayReadText() ?? false
        }
        guard let round else { return false }
        textRemaining = round.remaining
        textRead += round.read
        textSeconds += round.seconds
        UserDefaults.standard.set(textRead, forKey: "textRead")
        UserDefaults.standard.set(textSeconds, forKey: "textSeconds")
        return round.read > 0
    }

    /// The face models, loaded while there are photos to look at.
    private var faceFinder: FaceFinder?
    private(set) var facesRead = UserDefaults.standard.integer(forKey: "facesRead")
    private(set) var facesSeconds = UserDefaults.standard.double(forKey: "facesSeconds")
    private(set) var facesRemaining = 0

    /// A few photos' text and faces. True when it did something (there may be more).
    func readPhotos(_ client: APIClient) async -> Bool {
        let text = await readPhotoText(client)
        let faces = await findFaces(client)
        return text || faces
    }

    private func findFaces(_ client: APIClient) async -> Bool {
        guard mayReadText(), let waiting = try? await client.facesWaiting(limit: 500), waiting.enabled,
            waiting.model == FaceFinder.model, !waiting.assets.isEmpty
        else {
            faceFinder = nil
            facesRemaining = 0
            return false
        }
        facesRemaining = waiting.remaining
        let fetch = !network.expensive && !network.constrained
        // Test runs never download the models.
        let download = fetch && !ProcessInfo.processInfo.arguments.contains("-ui-testing")
        if faceFinder == nil { faceFinder = try? await FaceModels.finder(fetch: download) }
        guard let faceFinder else { return false }
        let reader = PeopleReader(
            pictures: DevicePictures(database: database, files: files, client: client), client: client)
        let round = try? await reader.round(
            limit: 10, fetch: fetch, finder: faceFinder, waiting: waiting
        ) { [weak self] in
            await self?.mayReadText() ?? false
        }
        guard let round else { return false }
        facesRemaining = round.remaining
        facesRead += round.read
        facesSeconds += round.seconds
        UserDefaults.standard.set(facesRead, forKey: "facesRead")
        UserDefaults.standard.set(facesSeconds, forKey: "facesSeconds")
        return round.read > 0
    }

    // MARK: Account and server

    /// The connection to the server, for the account and server screens.
    func api() throws -> APIClient {
        guard let client else { throw APIError.unreachable("not connected") }
        return client
    }

    // MARK: The library

    /// One asset as this iPhone knows it.
    func asset(_ id: String) -> LocalAsset? {
        try? database.asset(id)
    }

    /// A video from the server, played through the pinned connection.
    func stream(_ asset: LocalAsset) -> AVURLAsset? {
        StreamLoader.asset(id: asset.id, client: client)
    }

    /// Everything the server knows about one asset.
    func detail(_ id: String) async throws -> AssetDetail {
        guard let client else { throw APIError.unreachable("not connected") }
        return try await client.detail(id)
    }

    /// Corrects time, place, title or description; shows at once, reaches the server when it can.
    func correct(_ id: String, _ correction: AssetCorrection) {
        do {
            try actions.correct(id, correction)
            refresh()
        } catch {
            problem = "The correction could not be saved: \(error.localizedDescription)"
        }
    }

    // MARK: Shared links

    func share(_ link: NewLink) async throws -> SharedLink {
        guard let client else { throw APIError.unreachable("not connected") }
        return try await client.share(link)
    }

    func sharedLinks() async throws -> SharedLinks {
        guard let client else { throw APIError.unreachable("not connected") }
        return try await client.sharedLinks()
    }

    func withdraw(_ id: String) async throws {
        guard let client else { throw APIError.unreachable("not connected") }
        try await client.withdraw(id)
    }

    // MARK: Editing

    /// The edit (or `nil`: back to the original); shown at once, sent when the server can be reached.
    func setEdit(_ id: String, _ recipe: EditRecipe?) {
        do {
            try actions.correct(id, AssetCorrection(edit: recipe.map { .set($0) } ?? .clear))
            refresh()
            NotificationCenter.default.post(name: .haldenEditChanged, object: id)
        } catch {
            problem = "The edit could not be saved: \(error.localizedDescription)"
        }
    }

    /// Renders and applies a non-destructive Live Photo effect (Loop, Bounce, Long Exposure) or
    /// key photo frame, caches it locally, updates `EditRecipe`, and syncs the `live_effect`
    /// derived file to the server.
    func applyLiveEffect(_ id: String, effect: LivePhotoEffect, keyFrameMs: Int64?) async throws {
        guard let asset = asset(id) else { return }
        var recipe = asset.edit ?? EditRecipe()
        recipe.version = EditRecipe.currentVersion
        recipe.liveEffect = effect == .live ? nil : effect
        recipe.liveKeyFrameMs = keyFrameMs.map { LivePhotoEffectMath.clampKeyFrameMs($0) }
        let cleanRecipe: EditRecipe? = recipe.isEmpty ? nil : recipe.fitted

        if effect == .live && keyFrameMs == nil {
            try await database.writer.write { db in
                try db.execute(
                    sql: "UPDATE asset SET liveEffectSha256 = NULL, liveEffectMime = NULL WHERE id = ?",
                    arguments: [id])
            }
            setEdit(id, cleanRecipe)
            if let client, asset.backedUp {
                _ = try? await client.deleteDerived(role: "live_effect", asset: id)
            }
            return
        }

        if let video = try? await media.pairedVideo(of: asset) {
            let temp = FileManager.default.temporaryDirectory
                .appendingPathComponent("halden-live-fx-\(UUID().uuidString).\(effect.outputExtension)")
            defer { try? FileManager.default.removeItem(at: temp) }
            let rendered: RenderedLiveEffect
            if effect == .live, let keyMs = keyFrameMs {
                rendered = try await LivePhotoEffectRenderer.extractKeyFrame(video: video, atMs: keyMs, to: temp)
            } else {
                rendered = try await LivePhotoEffectRenderer.render(effect: effect, video: video, to: temp)
            }
            _ = try await media.cacheLiveEffect(
                data: rendered.data, sha256: rendered.sha256, mimeType: rendered.mimeType)
            try await database.writer.write { db in
                try db.execute(
                    sql: "UPDATE asset SET liveEffectSha256 = ?, liveEffectMime = ? WHERE id = ?",
                    arguments: [rendered.sha256, rendered.mimeType, id])
            }
            setEdit(id, cleanRecipe)
            if let client, asset.backedUp {
                _ = try? await client.put(
                    file: rendered.data, role: "live_effect", asset: id,
                    mimeType: rendered.mimeType, sha256: rendered.sha256,
                    width: rendered.width, height: rendered.height)
            }
        } else {
            // Offline / synthetic test library without video bytes on disk: still store the recipe.
            setEdit(id, cleanRecipe)
        }
    }

    // MARK: Albums

    func photos(inAlbum id: String) -> [LocalAsset] {
        (try? database.photos(inAlbum: id)) ?? []
    }

    /// Changes an album here at once; it reaches the server when it can.
    private func albumChange(_ what: String, _ change: () throws -> Void) {
        do {
            try change()
            refresh()
        } catch {
            problem = "The album could not be \(what): \(error.localizedDescription)"
        }
    }

    @discardableResult
    func createAlbum(named name: String, with assetIds: [String] = []) -> String? {
        var id: String?
        albumChange("made") { id = try actions.createAlbum(named: name, with: assetIds) }
        return id
    }

    func renameAlbum(_ id: String, to name: String) { albumChange("renamed") { try actions.renameAlbum(id, to: name) } }
    func deleteAlbum(_ id: String) { albumChange("deleted") { try actions.deleteAlbum(id) } }
    func addToAlbum(_ id: String, _ assetIds: [String]) {
        albumChange("changed") { try actions.addToAlbum(id, assetIds) }
    }
    func setCover(of id: String, to assetId: String?) {
        albumChange("changed") { try actions.setCover(of: id, to: assetId) }
    }

    func removeFromAlbum(_ id: String, _ assetIds: [String]) {
        albumChange("changed") { try actions.removeFromAlbum(id, assetIds) }
    }

    func moveAlbum(_ id: String, toFolder folderId: String?) {
        albumChange("moved") { try actions.moveAlbum(id, toFolder: folderId) }
    }

    // MARK: Folders

    /// The folders and albums directly in a folder (`nil`: the top).
    func contents(ofFolder id: String?) -> (folders: [LocalFolder], albums: [AlbumSummary]) {
        let id = id?.lowercased()
        return (folders.filter { $0.parentId == id }, albums.filter { $0.album.folderId == id })
    }

    @discardableResult
    func createFolder(named name: String, in parentId: String? = nil) -> String? {
        var id: String?
        albumChange("made") { id = try actions.createFolder(named: name, in: parentId) }
        return id
    }

    func renameFolder(_ id: String, to name: String) {
        albumChange("renamed") { try actions.renameFolder(id, to: name) }
    }
    func moveFolder(_ id: String, into parentId: String?) {
        albumChange("moved") { try actions.moveFolder(id, into: parentId) }
    }
    func deleteFolder(_ id: String) { albumChange("deleted") { try actions.deleteFolder(id) } }

    // MARK: Retouching (versions made with models)

    /// Photos whose background is being removed.
    private(set) var retouching: Set<String> = []

    /// Cuts out the subject on this iPhone with Apple's tools and keeps it as a version.
    func removeBackgroundHere(_ asset: LocalAsset, _ backdrop: Backdrop) {
        guard let client else {
            problem = "Not connected to the server."
            return
        }
        retouching.insert(asset.id)
        Task {
            defer { retouching.remove(asset.id) }
            do {
                let url = try await media.original(of: asset)
                let made = try await Task.detached(priority: .userInitiated) {
                    try SubjectCutOut.make(from: url, backdrop: backdrop)
                }.value
                let updated = try await client.uploadVersion(
                    asset.id, data: made.data, mimeType: made.mimeType, kind: "background", model: "apple-vision")
                try await database.writer.write { db in try Syncer.merge(updated, into: db) }
                refresh()
            } catch {
                problem = "The background could not be removed: \(error.localizedDescription)"
            }
        }
    }

    /// Shows a version (`nil`: the original).
    func showVersion(_ asset: String, _ version: String?) {
        perform("changed") { try $0.show(asset, version: version) }
    }

    func removeVersion(_ asset: String, _ version: String) {
        guard let client else { return }
        Task {
            do {
                try await client.removeVersion(asset, version)
                refresh()
            } catch {
                problem = "The version could not be removed: \(error.localizedDescription)"
            }
        }
    }

    // MARK: Search

    /// Searches on the server. The photos it finds that this iPhone knows, best first, with the
    /// line of text that matched (for text matches).
    func search(_ query: SearchQuery) async throws -> (
        assets: [LocalAsset], captions: [String: String], understood: Bool
    ) {
        guard let client else { throw APIError.unreachable("not connected") }
        let result = try await client.search(query)
        let byId = Dictionary(library.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var captions: [String: String] = [:]
        var assets: [LocalAsset] = []
        for hit in result.results {
            guard let asset = byId[hit.id] else { continue }
            assets.append(asset)
            if let text = hit.text { captions[hit.id] = text }
        }
        return (assets, captions, result.understood)
    }

    /// How far the server is with making the photos searchable (`nil` without the server).
    func searchStatus() async -> SearchStatus? {
        guard let client else { return nil }
        return try? await client.searchStatus()
    }

    /// Searches made on this iPhone, newest first.
    func recentSearches() -> [RecentSearch] { database.recentSearches() }

    func rememberSearch(_ search: RecentSearch) {
        database.setRecentSearches(Search.remember(search, in: database.recentSearches()))
    }

    /// One recent search, or all of them (`nil`).
    func forgetSearch(_ id: String?) {
        database.setRecentSearches(id.map { id in database.recentSearches().filter { $0.id != id } } ?? [])
    }

    /// Places to search in: the towns this iPhone looked up for trips.
    func searchPlaces() -> [NamedPlace] { database.searchPlaces() }

    // MARK: Duplicates and similar photos

    /// How many duplicates and series the server found (`nil` without the server).
    private(set) var duplicateSummary: DuplicateSummary?
    /// For UI tests: groups made from the stand-in library, merged on the phone only.
    var duplicateStub: UITestWorld.DuplicateStub?

    func loadDuplicateSummary() async {
        if let duplicateStub {
            duplicateSummary = duplicateStub.summary
            return
        }
        guard let client else {
            duplicateSummary = nil
            return
        }
        if let summary = try? await client.duplicateSummary() { duplicateSummary = summary }
    }

    /// The groups of `kind`, with only photos this iPhone shows (not hidden or deleted), each
    /// still a group.
    func duplicateGroups(_ kind: DuplicateKind) async throws -> [DuplicateGroup] {
        let groups: [DuplicateGroup]
        if let duplicateStub {
            groups = duplicateStub.groups(kind)
        } else {
            guard let client else { throw APIError.unreachable("not connected") }
            groups = try await client.duplicates(kind)
        }
        let shown = Set(library.map(\.id))
        return Duplicates.remaining(groups, without: Set(groups.flatMap(\.photos).map(\.id)).subtracting(shown))
    }

    /// Merges the groups (each into its photo to keep); the copies go to Recently Deleted, here
    /// and, with one question from iOS for all of them, in Apple Photos.
    func mergeDuplicates(_ groups: [[MergeGroup]]) async throws -> MergeOutcome {
        var outcome = MergeOutcome(merged: 0, trashed: [], skipped: [])
        if let duplicateStub {
            outcome = duplicateStub.merge(groups.flatMap { $0 })
            perform("moved to the trash") { try $0.trash(outcome.trashed) }
        } else {
            guard let client else { throw APIError.unreachable("not connected") }
            for request in groups where !request.isEmpty {
                let part = try await client.mergeDuplicates(request)
                outcome.merged += part.merged
                outcome.trashed += part.trashed
                outcome.skipped += part.skipped
            }
            await afterDuplicateChange(client)
        }
        if !outcome.trashed.isEmpty {
            let settings = settings
            let trashed = outcome.trashed
            Task { _ = await photos.deleteInPhotos(assetIds: trashed, settings: settings) }
        }
        await loadDuplicateSummary()
        return outcome
    }

    /// "Not Duplicates" (or a series kept whole): never offered together again.
    func dismissDuplicates(_ ids: [String], kind: DuplicateKind) async throws {
        if let duplicateStub {
            duplicateStub.dismiss(ids)
        } else {
            guard let client else { throw APIError.unreachable("not connected") }
            try await client.dismissDuplicates(ids, kind: kind)
        }
        await loadDuplicateSummary()
    }

    /// Keeps some photos of a series; the rest go to Recently Deleted (and out of Apple Photos).
    func resolveSimilar(keep: [String], trash: [String]) async throws {
        if let duplicateStub {
            duplicateStub.dismiss(keep + trash)
            perform("moved to the trash") { try $0.trash(trash) }
        } else {
            guard let client else { throw APIError.unreachable("not connected") }
            try await client.resolveSimilar(keep: keep, trash: trash)
            await afterDuplicateChange(client)
        }
        let settings = settings
        Task { _ = await photos.deleteInPhotos(assetIds: trash, settings: settings) }
        await loadDuplicateSummary()
    }

    /// The server changed photos: the library catches up at once (copies trashed, dates and
    /// places taken over), without waiting for the next round.
    private func afterDuplicateChange(_ client: APIClient) async {
        _ = await actions.send(with: client)
        _ = try? await Syncer(database: database, client: client).run()
        refresh()
    }

    // MARK: People

    /// The people the server found, named ones first.
    private(set) var people: [Person] = []

    func loadPeople() async {
        guard let client else { return }
        if let found = try? await client.people() { people = found }
    }

    func photos(ofPerson id: String) async -> [String] {
        guard let client else { return [] }
        return (try? await client.photos(ofPerson: id)) ?? []
    }

    /// The face, cut from the photo's thumbnail with some room around it.
    func faceImage(_ face: FaceSpot?) async -> CGImage? {
        guard let face, let asset = asset(face.assetId),
            let picture = await pipeline.image(for: asset, pixels: 1024)?.cgImage
        else { return nil }
        let (w, h) = (Double(picture.width), Double(picture.height))
        let side = max(face.width * w, face.height * h) * 1.6
        let cx = (face.x + face.width / 2) * w
        let cy = (face.y + face.height / 2) * h
        let rect = CGRect(x: cx - side / 2, y: cy - side / 2, width: side, height: side)
            .intersection(CGRect(x: 0, y: 0, width: w, height: h))
        return picture.cropping(to: rect.integral)
    }

    private func peopleChange(_ what: String, _ change: @escaping @Sendable (APIClient) async throws -> Void) {
        guard let client else { return }
        Task {
            do {
                try await change(client)
            } catch {
                problem = "Could not \(what): \(error.localizedDescription)"
            }
            await loadPeople()
        }
    }

    func changePerson(_ id: String, name: String?? = nil, hidden: Bool? = nil) {
        let name: String?? = name.map { $0.flatMap { $0.isEmpty ? nil : $0 } }
        peopleChange("change the person") { try await $0.changePerson(id, name: name, hidden: hidden) }
    }

    func mergePeople(into id: String, from others: [String]) {
        peopleChange("put the people together") { try await $0.mergePeople(into: id, from: others) }
    }

    func notThisPerson(_ id: String, _ assets: [String]) {
        peopleChange("take the photos away") { try await $0.notThisPerson(id, in: assets) }
    }

    // MARK: Hidden

    func hiddenAssets() -> [LocalAsset] {
        (try? database.hidden()) ?? []
    }

    func hide(_ ids: [String]) { perform("hidden") { try $0.hide(ids) } }
    func unhide(_ ids: [String]) { perform("shown again") { try $0.unhide(ids) } }

    // MARK: Favourites

    /// Favourite or not; for several photos all become favourites unless all are. Apple Photos
    /// follows at once.
    func toggleFavorite(_ ids: [String]) {
        perform("marked") { _ = try $0.toggleFavorite(ids) }
        let settings = settings
        Task { [photos] in await photos.syncFavorites(settings: settings) }
    }

    /// A trip becomes an album.
    func keep(_ trip: TripSuggestion) {
        createAlbum(named: trip.title, with: trip.trip.assetIds)
        trips.removeAll { $0.id == trip.id }
        Task { await tripFinder.kept(trip.id) }
    }

    /// Looks for trips (when the albums are shown), a moment after the library changed, not for
    /// every photo coming in; nothing runs for it at start.
    func findTrips() {
        findingTrips?.cancel()
        let rules = Trips.Rules(kilometres: settings.tripKilometres)
        findingTrips = Task { [weak self, tripFinder] in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            let found = await tripFinder.suggestions(rules: rules)
            guard !Task.isCancelled else { return }
            self?.trips = found
        }
    }

    /// The slow part of a slow-motion video; `nil` brings back the one it started with.
    func setPlayback(_ id: String, _ slow: SlowMotion?) {
        do {
            try actions.correct(id, AssetCorrection(playback: slow.map { .set($0) } ?? .clear))
            refresh()
            NotificationCenter.default.post(name: .haldenPlaybackChanged, object: id)
        } catch {
            problem = "The slow part could not be saved: \(error.localizedDescription)"
        }
    }

    /// The video to play: on this iPhone, else streamed from the server.
    func playable(_ asset: LocalAsset) -> AVURLAsset? {
        if let local = media.localOriginal(of: asset) { return AVURLAsset(url: local) }
        return StreamLoader.asset(id: asset.id, role: playsSmall(asset) ? "stream" : "original", client: client)
    }

    /// The small copy plays when there is one and it is wanted: always, or (automatic) on
    /// cellular, in Low Data Mode and away from home.
    func playsSmall(_ asset: LocalAsset) -> Bool {
        guard asset.streamSha256 != nil else { return false }
        switch settings.videoCopy {
        case .small: return true
        case .original: return false
        case .automatic: return network.expensive || network.constrained || network.kind == .cellular || !atHome
        }
    }

    /// Makes the small copies of big videos that are on the server and still here, a few at a
    /// time, while the battery allows (charging, or more than a third left, no Low Power Mode).
    private static func makeSmallCopies(database: HaldenDatabase, files: FileLocations) async -> Int {
        let allowed = await MainActor.run { () -> Bool in
            UIDevice.current.isBatteryMonitoringEnabled = true
            let state = UIDevice.current.batteryState
            let level = UIDevice.current.batteryLevel
            return !ProcessInfo.processInfo.isLowPowerModeEnabled
                && (state == .charging || state == .full || state == .unknown || level > 0.33)
        }
        guard allowed, let videos = try? database.videosWithoutSmallCopy(files: files) else { return 0 }
        var made = 0
        for video in videos {
            guard let name = video.localFile else { continue }
            let source = files.original(name)
            let bytes = (try? FileManager.default.attributesOfItem(atPath: source.path)[.size] as? Int64) ?? 0
            if SmallVideos.smallAlready(
                width: video.width, height: video.height, bytes: bytes, durationMs: video.durationMs)
            {
                try? database.noSmallCopy(video.id)
                continue
            }
            let small = "\(video.id)-small.mp4"
            do {
                try await SmallVideos.make(from: source, to: files.original(small))
                try Uploader.enqueueSmallCopy(database: database, files: files, assetId: video.id, fileName: small)
                made += 1
            } catch {
                // The server makes it instead.
                try? FileManager.default.removeItem(at: files.original(small))
                try? database.noSmallCopy(video.id)
            }
            if Task.isCancelled { break }
        }
        return made
    }

    /// The slow part a slow-motion video starts with.
    func standardSlowMotion(for asset: LocalAsset) async -> SlowMotion {
        guard let video = playable(asset) else {
            return SlowMotion.standard(durationMs: asset.durationMs ?? 1000, frameRate: 240)
        }
        return await Retiming.standardSlowMotion(of: video, durationMs: asset.durationMs)
    }

    /// How a slow-motion video plays: its slow part, or the standard one.
    func slowMotion(of asset: LocalAsset) async -> SlowMotion {
        if let playback = asset.playback { return playback }
        return await standardSlowMotion(for: asset)
    }

    /// One place for many photos.
    func setPlace(_ ids: [String], _ place: CorrectedLocation) {
        do {
            try actions.setLocation(ids, place)
            refresh()
        } catch {
            problem = "The place could not be saved: \(error.localizedDescription)"
        }
    }

    /// The server's suggestions for photos without a place (the place of the nearest photo in
    /// time), by asset id.
    func placeSuggestions() async -> [String: PlaceSuggestion] {
        guard let client else { return [:] }
        var found: [String: PlaceSuggestion] = [:]
        var before: Int64?
        for _ in 0..<20 {
            guard let page = try? await client.withoutPlace(before: before, limit: 500), let last = page.last
            else { break }
            for entry in page { found[entry.asset.id.lowercased()] = entry.suggestion }
            before = last.asset.takenAt
            if page.count < 500 { break }
        }
        return found
    }

    // MARK: Deleting

    /// "Delete everywhere": into the server's trash, on every device; restorable for `trashDays`.
    func moveToTrash(_ ids: [String]) {
        perform("moved to the trash") { try $0.trash(ids) }
        // Also in Apple Photos, if they are there; the system asks first.
        let settings = settings
        Task { _ = await photos.deleteInPhotos(assetIds: ids, settings: settings) }
    }

    func restore(_ ids: [String]) {
        perform("restored") { try $0.restore(ids) }
    }

    /// For good, from the trash only.
    func deleteForGood(_ ids: [String]) {
        perform("deleted") { try $0.deleteForGood(ids) }
    }

    /// "Remove from this iPhone": only photos safely on the server; they stay in the library and
    /// come from the server when opened. Returns how many were removed.
    @discardableResult
    func removeFromPhone(_ ids: [String]) -> Int {
        (try? LocalCopies.remove(ids, database: database, files: files)) ?? 0
    }

    /// How many of these could be removed from this iPhone (on the server, and here).
    func removableFromPhone(_ ids: [String]) -> Int {
        ids.compactMap { asset($0) }.filter { $0.backedUp && $0.localFile != nil }.count
    }

    private func perform(_ what: String, _ change: (Actions) throws -> Void) {
        do {
            try change(actions)
            refresh()
        } catch {
            problem = "The photos could not be \(what): \(error.localizedDescription)"
        }
    }

    enum ShareKind {
        /// The file as it was taken.
        case original
        /// With the corrected time, place, title and description written into it.
        case corrected
        /// The copy in the account's preferred format (`/me/settings`).
        case preferred
        /// A slow-motion video as it plays, with its slow part (written anew).
        case asPlayed
        /// As edited, in full size (written anew).
        case edited
    }

    /// A file to share; fetched from the server when it isn't on this iPhone.
    /// What to share: the file, and for a Live Photo its video too (not for other formats).
    func filesToShare(_ asset: LocalAsset, as kind: ShareKind) async throws -> [URL] {
        let main = try await fileToShare(asset, as: kind)
        guard asset.isLivePhoto, kind == .original || kind == .corrected else { return [main] }
        return [main, try await media.pairedVideo(of: asset)]
    }

    func fileToShare(_ asset: LocalAsset, as kind: ShareKind) async throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("Share", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        switch kind {
        case .original:
            return try await media.original(of: asset)
        case .corrected:
            let original = try await media.original(of: asset)
            return try await Export.copy(of: original, asset: asset, withCorrections: true, into: folder)
        case .preferred:
            guard let client else { throw APIError.unreachable("not connected") }
            let download = folder.appendingPathComponent("\(asset.id).download")
            let type = try await client.download(asset: asset.id, role: "converted", to: download)
            let ext = type.flatMap { UTType(mimeType: $0)?.preferredFilenameExtension } ?? "bin"
            let named = folder.appendingPathComponent("Halden-\(asset.id.prefix(8)).\(ext)")
            try? FileManager.default.removeItem(at: named)
            try FileManager.default.moveItem(at: download, to: named)
            return named
        case .asPlayed:
            let original = AVURLAsset(url: try await media.original(of: asset))
            let slow = await slowMotion(of: asset)
            let named = folder.appendingPathComponent("Halden-\(asset.id.prefix(8))-slow.mov")
            if let edit = asset.edit {
                let edited = try await Retiming.edited(original, edit: edit, slow: slow)
                try await Retiming.export(edited.composition, to: named, metadataOf: original, video: edited.video)
            } else {
                try await Retiming.export(
                    try await Retiming.slowMotion(original, slow: slow), to: named, metadataOf: original)
            }
            return named
        case .edited:
            // A version made with a model is the picture the edit applies to.
            let source =
                if let version = asset.shownVersion { try await media.version(version) } else {
                    try await media.original(of: asset)
                }
            guard let edit = asset.edit else { return source }
            if asset.isVideo {
                let original = AVURLAsset(url: source)
                let edited = try await Retiming.edited(original, edit: edit)
                let named = folder.appendingPathComponent("Halden-\(asset.id.prefix(8))-edited.mov")
                try await Retiming.export(edited.composition, to: named, metadataOf: original, video: edited.video)
                return named
            }
            let named = folder.appendingPathComponent(
                "Halden-\(asset.id.prefix(8))-edited.\(source.pathExtension.lowercased() == "heic" ? "heic" : "jpg")")
            try await Task.detached { try EditRenderer.render(source, with: edit, to: named) }.value
            return named
        }
    }

    // MARK: In the background

    /// The app left the screen: what is left of every upload goes to the system, which sends it
    /// also while Halden is suspended; and background time is asked for, for the rest.
    func enterBackground() {
        working?.cancel()
        working = nil
        guard let client, (try? database.pendingUploads().isEmpty) == false else { return }
        showUploadActivity(leaving: true)
        let time = UIApplication.shared.beginBackgroundTask(withName: "Hand over uploads")
        Task {
            await background.handOver(client: client, permit: uploadPermit, settings: settings)
            AppDelegate.scheduleProcessing()
            UIApplication.shared.endBackgroundTask(time)
        }
    }

    /// Background time from the system (`BGProcessingTask`): upload what may go, then hand the
    /// rest over.
    func backgroundWork() async {
        guard let client else { return }
        _ = try? await photos.takeOverChanges(settings: settings)
        let uploader = Uploader(database: database, files: files, client: client)
        await uploader.drain(permit: uploadPermit, skipping: await background.running())
        if !Task.isCancelled {
            _ = await actions.send(with: client)
            _ = try? await Syncer(database: database, client: client).run()
        }
        await background.handOver(client: client, permit: uploadPermit, settings: settings)
        while !Task.isCancelled, await readPhotos(client) {}
        if (try? database.pendingUploads().isEmpty) == false || textRemaining + facesRemaining > 0 {
            AppDelegate.scheduleProcessing()
        }
    }

    private func showUploadActivity(leaving: Bool = false) {
        guard let connection else { return }
        uploadActivity.show(uploadSummary, waiting: uploadsWaitBecause, server: connection.name, leaving: leaving)
    }

    /// Photos and videos the lock-screen camera kept since the app last ran.
    private func takeOverLockedCaptures() {
        let folders = LockedCameraCaptureManager.shared.sessionContentURLs
        guard !folders.isEmpty else { return }
        Task {
            for folder in folders
            where (try? LockedCaptures.takeOver(from: folder, database: database, files: files)) != nil {
                try? await LockedCameraCaptureManager.shared.invalidateSessionContent(at: folder)
            }
            work()
        }
    }

    /// Shows the camera tab.
    func showCamera() {
        cameraRequests += 1
    }

    func showPhotos() {
        photosRequests += 1
    }

    func showSettings() {
        settingsRequests += 1
    }

    func showSearch() {
        searchRequests += 1
    }

    private func backgroundUploadEnded() {
        if UIApplication.shared.applicationState == .active { refresh() }
    }

    /// Pull to refresh, and when the app comes to the front.
    func refresh() {
        takeOverLockedCaptures()
        takeOverPhotos()
        working?.cancel()
        working = nil
        work()
    }

    // MARK: Apple Photos

    /// Asks for Apple Photos once, after connecting: everything, to take over new photos (the
    /// person may allow only some, or only adding).
    func askForPhotosOnce() {
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .notDetermined,
            settings.importFromPhotos || settings.saveToPhotos
        else { return }
        Task {
            _ = await SystemPhotoLibrary.ask(everything: true)
            photosWatcher.start()
            takeOverPhotos()
        }
    }

    /// Current iPhone place when Halden is active in the foreground (never in UI tests).
    private func currentDeviceReading() async -> PlaceReading? {
        guard !ProcessInfo.processInfo.arguments.contains("-ui-testing"),
            UIApplication.shared.applicationState == .active
        else { return nil }
        return await camera.location.currentReading()
    }

    /// What is new in Apple Photos comes in; what was deleted there goes to the trash here.
    func takeOverPhotos() {
        guard connection != nil else { return }
        let settings = settings
        Task { [weak self] in
            guard let self else { return }
            let result = try? await self.photos.takeOverChanges(settings: settings) { @Sendable [weak self] in
                await self?.currentDeviceReading()
            }
            guard let result, result.added + result.trashed > 0 else { return }
            self.working?.cancel()
            self.working = nil
            self.work()
        }
    }

    /// A photo or video taken here goes into Apple Photos too.
    private func saveToPhotos(_ assetId: String) async {
        await photos.save(assetId: assetId, settings: settings)
    }

    /// Imports what was in Apple Photos before Halden, in pieces, going on where it stopped.
    func importPhotoLibrary() {
        guard !photosImport.running else { return }
        photosImport.running = true
        photosImport.startedOnce = true
        Task {
            if PHPhotoLibrary.authorizationStatus(for: .readWrite) == .notDetermined {
                _ = await SystemPhotoLibrary.ask(everything: true)
            }
            while true {
                let step = try? await photos.importExisting(
                    limit: 50, settings: settings,
                    currentPlace: { @Sendable in
                        await self.currentDeviceReading()
                    })
                guard let (count, done) = step else { break }
                photosImport.imported += count
                if count > 0 { work() }
                if done {
                    photosImport.done = true
                    break
                }
            }
            photosImport.running = false
            refresh()
        }
    }

    private func photosImportStarted() throws -> Bool {
        try database.meta("photosImportedUpTo") != nil
    }

}
