// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "agendr-service",
    platforms: [.macOS(.v13)],
    products: [.executable(name: "agendr-service", targets: ["CalendarService"])],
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
