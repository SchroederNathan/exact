import Network
import UIKit

@MainActor
private final class SimulatorSaves {
  static let key = unsafeBitCast(SimulatorSaves.self, to: UnsafeRawPointer.self)
  let listener: NWListener
  var request: Task<Void, Never>?

  init(_ path: String, _ host: SessionView) throws {
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .unix(path: path)
    listener = try NWListener(using: parameters)
    let saves = SessionSaves(host)
    listener.newConnectionHandler = { [weak self] connection in
      MainActor.assumeIsolated {
        guard let self else { return connection.cancel() }
        let previous = self.request
        previous?.cancel()
        connection.start(queue: .main)
        self.request = Task {
          await previous?.value
          defer { connection.cancel() }
          guard !Task.isCancelled else { return }
          do {
            try await withTaskCancellationHandler {
              try await saves.exchange(connection)
            } onCancel: {
              connection.cancel()
            }
          } catch {
            if !Task.isCancelled {
              NSLog("Cannot exchange a Contract save: %@", String(describing: error))
            }
          }
        }
      }
    }
    listener.start(queue: .main)
  }

  deinit {
    listener.cancel()
    request?.cancel()
  }
}

extension SessionSaves {
  fileprivate func exchange(_ connection: NWConnection) async throws {
    let count = try await connection.read(4).integer
    guard count < 1 << 24 else { return }
    var reply: Data
    if count == 0 {
      guard let session = host?.session else { return }
      let url = stringBytes { exact_session_url(session, $0) }
      reply = try JSONSerialization.data(withJSONObject: ["url": url])
    } else {
      reply = try await self.reply(connection.read(count))
    }
    reply.append(10)
    try await connection.write(reply)
  }
}

@MainActor func startLiveDevReloader(_ screen: ScreenController) {
  guard let host = screen.sessions.first, let path = argument("--edit-socket") else { return }
  do {
    let saves = try SimulatorSaves(path, host)
    objc_setAssociatedObject(screen, SimulatorSaves.key, saves, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  } catch {
    NSLog("Cannot listen for Contract saves: %@", String(describing: error))
  }
}

@MainActor func stopLiveDevReloader(_ screen: ScreenController?) {
  guard let screen else { return }
  objc_setAssociatedObject(screen, SimulatorSaves.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}
