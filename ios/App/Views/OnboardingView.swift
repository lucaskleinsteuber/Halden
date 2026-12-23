import HaldenKit
import HaldenUI
import SwiftUI

/// Connecting to a Halden server: scan the QR code from `halden pair`, or sign in with
/// username and password.
struct OnboardingView: View {
    @Environment(AppModel.self) private var model
    @State private var scanning = false
    @State private var pastedLink = ""
    @State private var found: [FoundServer] = []
    @State private var finder = ServerFinder()

    var body: some View {
        NavigationStack {
            FjordForm {
                if !found.isEmpty {
                    Section {
                        ForEach(found) { server in
                            NavigationLink {
                                LoginView(address: server.address, port: server.port)
                            } label: {
                                VStack(alignment: .leading) {
                                    Text(server.name)
                                    Text(Fingerprint.display(server.fingerprint).prefix(14) + " …")
                                        .font(.fjord(.mono))
                                        .foregroundStyle(.fjord(.textMuted))
                                }
                            }
                            .accessibilityIdentifier("found-\(server.name)")
                        }
                    } header: {
                        FjordGroupHeading("In this network")
                    }
                }
                Section {
                    Text("Connect this iPhone to your Halden server.")
                    Button("Scan the QR code", fjordIcon: "qrcode.viewfinder") { scanning = true }
                        .accessibilityIdentifier("scan")
                } footer: {
                    FjordNote {
                        Text("On the server, run: sudo halden pair")
                    }
                }
                Section {
                    TextField("halden://pair?…", text: $pastedLink)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    Button("Connect") {
                        guard let link = PairingLink(pastedLink) else { return }
                        Task { await model.pair(with: link) }
                    }
                    .disabled(PairingLink(pastedLink) == nil || model.busy)
                } header: {
                    FjordGroupHeading("Or paste the link")
                }
                Section {
                    NavigationLink("Sign in with a password") { LoginView() }
                        .accessibilityIdentifier("password-login")
                }
                if model.busy {
                    Section { ProgressView("Connecting…") }
                }
                if let problem = model.problem {
                    Section { Text(problem).foregroundStyle(.fjord(.dangerText)) }
                }
            }
            .fjordPage()
            .navigationTitle("Halden")
            .onAppear {
                finder.changed = { servers in found = servers }
                finder.start()
            }
            .onDisappear { finder.stop() }
            .sheet(isPresented: $scanning) {
                QRScannerView { text in
                    scanning = false
                    if let link = PairingLink(text) {
                        Task { await model.pair(with: link) }
                    }
                }
                .ignoresSafeArea()
            }
        }
    }
}

/// Address, then the server's fingerprint to compare with `halden status`, then username and
/// password. Nothing secret is sent before the person confirmed the fingerprint.
struct LoginView: View {
    @Environment(AppModel.self) private var model
    @State private var address: String
    @State private var port: String
    @State private var server: ServerInfo?
    @State private var confirmed = false
    @State private var username = ""
    @State private var password = ""
    @State private var problem: String?

    /// A server found in the network fills in where it answers.
    init(address: String = "", port: Int = 47130) {
        _address = State(initialValue: address)
        _port = State(initialValue: String(port))
    }

    var body: some View {
        FjordForm {
            Section {
                TextField("Address, e.g. 192.168.1.20", text: $address)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(.URL)
                    .accessibilityIdentifier("address")
                TextField("Port", text: $port)
                    .keyboardType(.numberPad)
                    .accessibilityIdentifier("port")
                Button("Look up") {
                    Task {
                        problem = nil
                        do {
                            server = try await model.inspect(address: address, port: Int(port) ?? 47130)
                        } catch {
                            problem = error.localizedDescription
                        }
                    }
                }
                .disabled(address.isEmpty)
                .accessibilityIdentifier("look-up")
            } header: {
                FjordGroupHeading("Server")
            }
            if let server {
                Section {
                    LabeledContent("Name", value: server.name)
                    Text(Fingerprint.display(server.fingerprint))
                        .font(.fjord(.mono))
                    Toggle("It is the same as on the server", isOn: $confirmed)
                        .accessibilityIdentifier("fingerprint-confirmed")
                } header: {
                    FjordGroupHeading("Fingerprint")
                } footer: {
                    FjordNote {
                        Text("Compare it with what `halden status` shows on the server.")
                    }
                }
            }
            if let server, confirmed {
                Section {
                    TextField("Username", text: $username)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("username")
                    SecureField("Password", text: $password)
                        .accessibilityIdentifier("password")
                    Button("Sign in") {
                        Task {
                            await model.login(
                                address: address, port: Int(port) ?? 47130,
                                fingerprint: server.fingerprint, username: username, password: password)
                        }
                    }
                    .disabled(username.isEmpty || password.isEmpty || model.busy || !server.passwordLogin)
                    .accessibilityIdentifier("sign-in")
                    if !server.passwordLogin {
                        Text("This server only allows pairing with a QR code.")
                    }
                } header: {
                    FjordGroupHeading("Account")
                }
            }
            if let problem = problem ?? model.problem {
                Section { Text(problem).foregroundStyle(.fjord(.dangerText)) }
            }
        }
        .fjordPage()
        .navigationTitle("Sign in")
    }
}
