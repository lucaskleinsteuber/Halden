import HaldenKit
import HaldenUI
import SwiftUI
import UIKit

/// The photo grid. A collection view rather than a SwiftUI lazy grid: with tens of thousands of
/// photos it keeps every frame, reuses cells and asks for pictures before they scroll in. Pictures
/// come decoded and scaled from `ImagePipeline`, off the main thread.
struct LibraryGrid: UIViewControllerRepresentable {
    let assets: [LocalAsset]
    /// `assets` with its ids and positions, when the caller has them ready: the library's are
    /// made away from the main thread. Else they are worked out here.
    var content: GridContent? = nil
    /// Changes whenever `assets` does; comparing 50,000 assets on every upload step would cost.
    let version: Int
    let uploads: [String: Double]
    let pipeline: ImagePipeline
    /// While choosing photos (to delete many at once), a tap selects instead of opening.
    var selection: Set<String>? = nil
    /// Cover asset ID → number of shots in a collapsed burst stack (only entries > 1).
    var burstCounts: [String: Int] = [:]
    /// A small heart on favourites.
    var showFavorites = true
    /// A line over the picture (search: the text that matched), by asset ID.
    var captions: [String: String] = [:]
    let open: (String) -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.fjordAppearance) private var look

    func makeUIViewController(context: Context) -> GridController {
        GridController(pipeline: pipeline, open: open)
    }

    func updateUIViewController(_ controller: GridController, context: Context) {
        controller.open = open
        controller.show(
            assets: assets, content: content, version: version, uploads: uploads, selection: selection,
            burstCounts: burstCounts,
            showFavorites: showFavorites, showBackedUp: app.settings.showBackedUpInGrid, captions: captions,
            accent: look.accent)
    }
}

final class GridController: UIViewController, UICollectionViewDelegate, UICollectionViewDataSourcePrefetching {
    static let spacing: CGFloat = 2
    static let minimumCell: CGFloat = 90

    let pipeline: ImagePipeline
    var open: (String) -> Void
    private var collectionView: UICollectionView!
    private var dataSource: UICollectionViewDiffableDataSource<Int, String>!
    private var content = GridContent([])
    private var uploads: [String: Double] = [:]
    private var selection: Set<String>?
    private var burstCounts: [String: Int] = [:]
    private var showFavorites = true
    private var showBackedUp = false
    private var accent = FjordAccent.fjordBlue.rgb
    private var captions: [String: String] = [:]
    private var shownVersion = -1
    /// Whether the data source has its section yet.
    private var listed = false

    init(pipeline: ImagePipeline, open: @escaping (String) -> Void) {
        self.pipeline = pipeline
        self.open = open
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        collectionView = UICollectionView(frame: view.bounds, collectionViewLayout: Self.layout())
        collectionView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        collectionView.backgroundColor = .fjord(.window)
        collectionView.delegate = self
        collectionView.prefetchDataSource = self
        collectionView.accessibilityIdentifier = "library-grid"
        view.addSubview(collectionView)
        let registration = UICollectionView.CellRegistration<GridCell, String> { [weak self] cell, _, id in
            self?.configure(cell, id: id)
        }
        dataSource = UICollectionViewDiffableDataSource(collectionView: collectionView) { view, path, id in
            view.dequeueConfiguredReusableCell(using: registration, for: path, item: id)
        }
    }

    /// As many columns as fit with at least `minimumCell` points each.
    static func layout() -> UICollectionViewLayout {
        UICollectionViewCompositionalLayout { _, environment in
            let width = environment.container.effectiveContentSize.width
            let columns = max(3, Int((width + spacing) / (minimumCell + spacing)))
            let item = NSCollectionLayoutItem(
                layoutSize: .init(
                    widthDimension: .fractionalWidth(1 / CGFloat(columns)), heightDimension: .fractionalHeight(1)))
            item.contentInsets = .init(top: 0, leading: spacing / 2, bottom: 0, trailing: spacing / 2)
            let group = NSCollectionLayoutGroup.horizontal(
                layoutSize: .init(
                    widthDimension: .fractionalWidth(1), heightDimension: .fractionalWidth(1 / CGFloat(columns))),
                repeatingSubitem: item, count: columns)
            let section = NSCollectionLayoutSection(group: group)
            section.interGroupSpacing = spacing
            return section
        }
    }

    /// Pixels a cell needs for a sharp picture.
    private var cellPixels: Int {
        let width = collectionView.bounds.width
        let columns = max(3, Int((width + Self.spacing) / (Self.minimumCell + Self.spacing)))
        return Int((width / CGFloat(columns) * traitCollection.displayScale).rounded(.up))
    }

    /// Costs only what is on screen, however many photos there are, unless photos came, went or
    /// moved. Cells off screen are brought up to date as they appear (`willDisplay`).
    func show(
        assets list: [LocalAsset], content prepared: GridContent? = nil, version: Int,
        uploads newUploads: [String: Double], selection newSelection: Set<String>?,
        burstCounts newBurstCounts: [String: Int] = [:], showFavorites newShowFavorites: Bool = true,
        showBackedUp newShowBackedUp: Bool = false, captions newCaptions: [String: String] = [:],
        accent newAccent: FjordRGB = FjordAccent.fjordBlue.rgb
    ) {
        guard dataSource != nil else { return }
        var reorder = false
        var animate = false
        if version != shownVersion {
            shownVersion = version
            let next = prepared ?? GridContent(list, reusing: content)
            // Told apart at once when the order is the same: the ids are then the same array.
            if !listed || next.ids != content.ids {
                reorder = true
                // Big jumps (first load, a full sync) without animation; single photos animate.
                animate = !content.ids.isEmpty && abs(next.ids.count - content.ids.count) < 50
            }
            content = next
        }
        uploads = newUploads
        selection = newSelection
        burstCounts = newBurstCounts
        showFavorites = newShowFavorites
        showBackedUp = newShowBackedUp
        accent = newAccent
        captions = newCaptions
        // The cells on screen first, while the data source still says which photo each shows.
        for path in collectionView.indexPathsForVisibleItems {
            if let cell = collectionView.cellForItem(at: path) as? GridCell { update(cell, at: path) }
        }
        if reorder {
            listed = true
            var snapshot = NSDiffableDataSourceSnapshot<Int, String>()
            snapshot.appendSections([0])
            snapshot.appendItems(content.ids)
            dataSource.apply(snapshot, animatingDifferences: animate)
        }
    }

    private func state(of asset: LocalAsset) -> GridCell.State {
        GridCell.State(
            asset: asset, upload: uploads[asset.id], selected: selection.map { $0.contains(asset.id) },
            burstCount: burstCounts[asset.id] ?? 1, showFavorite: showFavorites, showBackedUp: showBackedUp,
            caption: captions[asset.id], accent: accent)
    }

    /// Configures a cell again if what it shows has changed since.
    private func update(_ cell: GridCell, at path: IndexPath) {
        guard let id = dataSource.itemIdentifier(for: path), let asset = content.asset(id),
            cell.state != state(of: asset)
        else { return }
        configure(cell, id: id)
    }

    private func configure(_ cell: GridCell, id: String) {
        guard let asset = content.asset(id) else { return }
        cell.show(state(of: asset))
        let pixels = cellPixels
        let key = ImagePipeline.key(asset, pixels: pixels) as String
        // The same picture, there or on its way: only what lies over it changed.
        if cell.pictureKey == key, cell.hasImage || cell.loading != nil { return }
        cell.loading?.cancel()
        cell.loading = nil
        cell.pictureKey = key
        if let image = pipeline.cached(asset, pixels: pixels) {
            cell.setImage(UIImage(cgImage: image.cgImage), for: id)
            return
        }
        cell.setImage(nil, for: id)
        cell.loading = Task { [pipeline] in
            let image = await pipeline.image(for: asset, pixels: pixels)
            // Cancelled: the cell has moved on, and `loading` is no longer this task.
            guard !Task.isCancelled else { return }
            cell.loading = nil
            if let image { cell.setImage(UIImage(cgImage: image.cgImage), for: id) }
        }
    }

    /// A cell may have been made ready ahead of time, or kept, while something changed.
    func collectionView(
        _ collectionView: UICollectionView, willDisplay cell: UICollectionViewCell, forItemAt indexPath: IndexPath
    ) {
        if let cell = cell as? GridCell { update(cell, at: indexPath) }
    }

    private func assets(at paths: [IndexPath]) -> [LocalAsset] {
        paths.compactMap { dataSource.itemIdentifier(for: $0) }.compactMap { content.asset($0) }
    }

    func collectionView(_ collectionView: UICollectionView, prefetchItemsAt indexPaths: [IndexPath]) {
        pipeline.prefetch(assets(at: indexPaths), pixels: cellPixels)
    }

    func collectionView(_ collectionView: UICollectionView, cancelPrefetchingForItemsAt indexPaths: [IndexPath]) {
        pipeline.cancelPrefetch(assets(at: indexPaths), pixels: cellPixels)
    }

    func collectionView(_ collectionView: UICollectionView, didSelectItemAt indexPath: IndexPath) {
        collectionView.deselectItem(at: indexPath, animated: false)
        if let id = dataSource.itemIdentifier(for: indexPath) { open(id) }
    }
}

final class GridCell: UICollectionViewCell {
    /// Everything a cell draws besides the picture's pixels.
    struct State: Equatable {
        var asset: LocalAsset
        var upload: Double?
        /// `nil` while not choosing.
        var selected: Bool?
        var burstCount: Int
        var showFavorite: Bool
        var showBackedUp: Bool
        var caption: String?
        var accent: FjordRGB
    }

    /// The icons, drawn once for all cells.
    private enum Icon {
        static let heart = UIImage.fjord("heart.fill", size: 16)
        static let waiting = UIImage.fjord("arrow.up", size: 14)
        static let check = UIImage.fjord("check", size: 14)
        static let live = corner("livephoto")
        static let slow = corner("slowmo")
        static let timeLapse = corner("timelapse")
        static let burst = corner("square.stack.fill")

        /// White, to stand in a line of text.
        private static func corner(_ name: String) -> UIImage? {
            UIImage.fjord(name, size: 14)?.withTintColor(.white, renderingMode: .alwaysOriginal)
        }
    }
    /// Dark enough for white on any picture.
    private static let shade = UIColor.fjord(.scrim).withAlphaComponent(0.6)
    private static let font = UIFont.fjordFixed(13, emphasized: true)

    private let imageView = UIImageView()
    /// Top right: on its way to the server, not there yet, or (if wanted) safely there.
    private let badge = UIImageView()
    private let progress = ProgressRing()
    /// Bottom right.
    private let heart = UIImageView()
    /// Bottom left: the length of a video or the Live Photo mark.
    private let duration = UILabel()
    private let burstBadge = UILabel()
    private let check = UIImageView()
    private let captionBack = UIView()
    private let caption = UILabel()
    private(set) var shownId: String?
    /// What the cell was last configured with.
    private(set) var state: State?
    /// Which picture it shows or waits for (`ImagePipeline.key`).
    var pictureKey: String?
    var loading: Task<Void, Never>?
    var hasImage: Bool { imageView.image != nil }

    override init(frame: CGRect) {
        super.init(frame: frame)
        contentView.backgroundColor = .fjord(.field)
        imageView.contentMode = .scaleAspectFill
        imageView.clipsToBounds = true
        for round in [badge, progress, check] as [UIView] {
            round.backgroundColor = Self.shade
            round.layer.cornerRadius = 11
            round.contentMode = .center
            round.tintColor = .white
        }
        check.layer.borderColor = UIColor.white.cgColor
        check.layer.borderWidth = 1.5
        heart.image = Icon.heart
        heart.tintColor = .white
        for bright in [heart, duration] as [UIView] {
            bright.layer.shadowColor = UIColor.black.cgColor
            bright.layer.shadowOpacity = 0.7
            bright.layer.shadowRadius = 1.5
            bright.layer.shadowOffset = .zero
            // Drawn once, not again for every frame while scrolling.
            bright.layer.shouldRasterize = true
            bright.layer.rasterizationScale = traitCollection.displayScale
        }
        duration.font = Self.font
        duration.textColor = .white
        burstBadge.font = Self.font
        burstBadge.textColor = .white
        burstBadge.backgroundColor = Self.shade
        burstBadge.layer.cornerRadius = 4
        burstBadge.layer.masksToBounds = true
        burstBadge.isHidden = true
        captionBack.backgroundColor = Self.shade
        captionBack.isHidden = true
        caption.font = .fjordFixed(13)
        caption.textColor = .white
        caption.numberOfLines = 2
        caption.lineBreakMode = .byTruncatingTail
        caption.translatesAutoresizingMaskIntoConstraints = false
        captionBack.addSubview(caption)
        for view in [imageView, badge, progress, heart, duration, burstBadge, captionBack, check] as [UIView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            contentView.addSubview(view)
        }
        NSLayoutConstraint.activate([
            imageView.topAnchor.constraint(equalTo: contentView.topAnchor),
            imageView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            imageView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            imageView.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            badge.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -5),
            badge.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 5),
            badge.widthAnchor.constraint(equalToConstant: 22),
            badge.heightAnchor.constraint(equalToConstant: 22),
            progress.trailingAnchor.constraint(equalTo: badge.trailingAnchor),
            progress.topAnchor.constraint(equalTo: badge.topAnchor),
            progress.widthAnchor.constraint(equalToConstant: 22),
            progress.heightAnchor.constraint(equalToConstant: 22),
            heart.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -5),
            heart.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -5),
            heart.widthAnchor.constraint(equalToConstant: 16),
            heart.heightAnchor.constraint(equalToConstant: 16),
            duration.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 5),
            duration.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -3),
            burstBadge.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 4),
            burstBadge.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 4),
            check.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 4),
            check.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -4),
            check.widthAnchor.constraint(equalToConstant: 22),
            check.heightAnchor.constraint(equalToConstant: 22),
            captionBack.topAnchor.constraint(equalTo: contentView.topAnchor),
            captionBack.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            captionBack.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            caption.topAnchor.constraint(equalTo: captionBack.topAnchor, constant: 3),
            caption.bottomAnchor.constraint(equalTo: captionBack.bottomAnchor, constant: -3),
            caption.leadingAnchor.constraint(equalTo: captionBack.leadingAnchor, constant: 4),
            caption.trailingAnchor.constraint(equalTo: captionBack.trailingAnchor, constant: -4),
        ])
        isAccessibilityElement = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func prepareForReuse() {
        super.prepareForReuse()
        loading?.cancel()
        loading = nil
        pictureKey = nil
        state = nil
        imageView.image = nil
    }

    func show(_ state: State) {
        self.state = state
        let (asset, upload, selected) = (state.asset, state.upload, state.selected)
        let (burstCount, showFavorite, text) = (state.burstCount, state.showFavorite, state.caption)
        shownId = asset.id
        caption.text = text
        captionBack.isHidden = text == nil
        check.isHidden = selected == nil
        check.image = selected == true ? Icon.check : nil
        check.tintColor = FjordPalette.onAccent(for: state.accent).uiColor
        check.backgroundColor = selected == true ? state.accent.uiColor : Self.shade
        imageView.alpha = selected == true ? 0.6 : 1
        accessibilityTraits = selected == true ? [.button, .selected] : [.button]
        accessibilityIdentifier = "photo-\(asset.id)"
        // The corner at the top right is for the check while choosing.
        let cornerFree = selected == nil && text == nil
        let backedUp: String
        if asset.backedUp {
            badge.image = Icon.check
            badge.isHidden = !(state.showBackedUp && cornerFree)
            progress.isHidden = true
            backedUp = "backed up"
        } else if let upload {
            badge.isHidden = true
            progress.isHidden = !cornerFree
            progress.value = upload
            backedUp = "uploading"
        } else {
            badge.image = Icon.waiting
            badge.isHidden = !cornerFree
            progress.isHidden = true
            backedUp = "not backed up yet"
        }
        let isFavorite = showFavorite && asset.favoriteAt != nil
        heart.isHidden = !isFavorite
        let corner = NSMutableAttributedString()
        if asset.isVideo, let ms = asset.durationMs {
            if let mark = asset.isSlowMotion ? Icon.slow : asset.isTimeLapse ? Icon.timeLapse : nil {
                corner.append(Self.inline(mark))
                corner.append(NSAttributedString(string: " "))
            }
            corner.append(
                NSAttributedString(string: Duration.milliseconds(ms).formatted(.time(pattern: .minuteSecond))))
        } else if asset.isLivePhoto, let live = Icon.live {
            corner.append(Self.inline(live))
        }
        duration.attributedText = corner
        duration.isHidden = corner.length == 0
        if burstCount > 1, let mark = Icon.burst {
            let label = NSMutableAttributedString(string: " ")
            label.append(Self.inline(mark))
            label.append(NSAttributedString(string: " \(burstCount) "))
            burstBadge.attributedText = label
            burstBadge.isHidden = false
        } else {
            burstBadge.isHidden = true
        }
        let kind =
            burstCount > 1
            ? "Burst of \(burstCount) photos"
            : asset.isSlowMotion
                ? "Slow-motion video" : asset.isTimeLapse ? "Time-lapse" : asset.isVideo ? "Video" : "Photo"
        let label = isFavorite ? "\(kind), favorite, \(backedUp)" : "\(kind), \(backedUp)"
        accessibilityLabel = text.map { "\(label), text: \($0)" } ?? label
    }

    /// An icon standing on the line of the text beside it.
    private static func inline(_ icon: UIImage) -> NSAttributedString {
        let attachment = NSTextAttachment(image: icon)
        attachment.bounds = CGRect(x: 0, y: -2.5, width: icon.size.width, height: icon.size.height)
        return NSAttributedString(attachment: attachment)
    }

    func setImage(_ image: UIImage?, for id: String) {
        guard id == shownId else { return }
        imageView.image = image
    }
}

/// A small circle that fills up as an upload goes.
final class ProgressRing: UIView {
    private let track = CAShapeLayer()
    private let bar = CAShapeLayer()

    var value: Double = 0 {
        didSet { bar.strokeEnd = CGFloat(max(0, min(1, value))) }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        for layer in [track, bar] {
            layer.fillColor = UIColor.clear.cgColor
            layer.lineWidth = 2
            self.layer.addSublayer(layer)
        }
        track.strokeColor = UIColor.white.withAlphaComponent(0.4).cgColor
        bar.strokeColor = UIColor.white.cgColor
        bar.lineCap = .round
        bar.strokeEnd = 0
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let path = UIBezierPath(
            arcCenter: CGPoint(x: bounds.midX, y: bounds.midY), radius: bounds.width / 2 - 4,
            startAngle: -.pi / 2, endAngle: 1.5 * .pi, clockwise: true)
        track.path = path.cgPath
        bar.path = path.cgPath
    }
}
