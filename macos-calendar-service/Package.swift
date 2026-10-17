// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "carl-service",
    platforms: [.macOS(.v13)],
    products: [.executable(name: "carl-service", targets: ["CalendarService"])],
    targets: [
        .executableTarget(
            name: "CalendarService",
            path: "Sources/CalendarService",
            exclude: ["Info.plist"],
            linkerSettings: [
                .unsafeFlags([
                    "-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist",
                    "-Xlinker", "Sources/CalendarService/Info.plist",
                ])
            ]
        )
    ]
)
