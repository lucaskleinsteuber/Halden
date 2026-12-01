import Foundation

/// A face in a photo, as fractions of the photo's width and height.
public struct FaceSpot: Codable, Sendable, Equatable, Hashable, Identifiable {
    public var id: String
    public var assetId: String
    public var personId: String?
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double
    public var manual: Bool
}

/// Someone found in the photos (the server groups the faces).
public struct Person: Codable, Sendable, Equatable, Hashable, Identifiable {
    public var id: String
    public var name: String?
    public var hidden: Bool
    public var photoCount: Int
    public var cover: FaceSpot?

    public var title: String { name ?? "Unnamed" }
}

extension APIClient {
    public func people(includingHidden: Bool = false) async throws -> [Person] {
        struct List: Decodable { var people: [Person] }
        let list: List = try await get(includingHidden ? "people?hidden=true" : "people")
        return list.people
    }

    /// The photos a person is in, newest first.
    public func photos(ofPerson id: String) async throws -> [String] {
        struct Photos: Decodable { var assetIds: [String] }
        let photos: Photos = try await get("people/\(id)")
        return photos.assetIds.map { $0.lowercased() }
    }

    /// Name (`.some(nil)` removes it) or hidden; what is `nil` stays.
    public func changePerson(_ id: String, name: String?? = nil, hidden: Bool? = nil) async throws {
        struct Body: Encodable {
            var name: String??
            var hidden: Bool?
            enum CodingKeys: String, CodingKey { case name, hidden }
            func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                try container.encodeIfPresent(hidden, forKey: .hidden)
                if let name { try container.encode(name, forKey: .name) }
            }
        }
        var request = request("PATCH", "people/\(id)")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        _ = try await send(request, body: try JSONEncoder().encode(Body(name: name, hidden: hidden)))
    }

    /// `others` are really `id`.
    public func mergePeople(into id: String, from others: [String]) async throws {
        struct Body: Encodable { var from: [String] }
        var request = request("POST", "people/\(id)/merge")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        _ = try await send(request, body: try JSONEncoder().encode(Body(from: others)))
    }

    public func faces(in asset: String) async throws -> [FaceSpot] {
        struct List: Decodable { var faces: [FaceSpot] }
        let list: List = try await get("assets/\(asset)/faces")
        return list.faces
    }

    /// Says who a face is (`nil`: "this is not who it was given to").
    public func assignFace(_ id: String, to person: String?) async throws {
        struct Body: Encodable {
            var personId: String?
            func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                try container.encode(personId, forKey: .personId)
            }
            enum CodingKeys: String, CodingKey { case personId }
        }
        var request = request("PUT", "faces/\(id)")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        _ = try await send(request, body: try JSONEncoder().encode(Body(personId: person)))
    }

    /// Takes these photos away from a person ("this is not them").
    public func notThisPerson(_ person: String, in assets: [String]) async throws {
        for asset in assets {
            for face in try await faces(in: asset) where face.personId == person {
                try await assignFace(face.id, to: nil)
            }
        }
    }
}
