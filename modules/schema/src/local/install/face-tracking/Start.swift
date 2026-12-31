import os

private final class Waiter {
  init(
    call: CallContext, cancelled: OSAllocatedUnfairLock<Bool>,
    reply: CheckedContinuation<Bool, Error>
  ) {
    self.call = call
    self.cancelled = cancelled
    self.reply = reply
  }

  let call: CallContext
  let cancelled: OSAllocatedUnfairLock<Bool>
  let reply: CheckedContinuation<Bool, Error>
}

extension FaceTrackingModule {
  private func join(_ call: CallContext) async throws -> Bool {
    // Cancellation can race a permission reply before the main actor runs the handler.
    let cancelled = OSAllocatedUnfairLock(initialState: Task.isCancelled)
    return try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { reply in
        waiters.append(Waiter(call: call, cancelled: cancelled, reply: reply))
        if opening == nil {
          opening = Task { [generation] in await open(ticket: generation) }
        }
      }
    } onCancel: {
      cancelled.withLock { $0 = true }
      Task { @MainActor in
        if self.opening != nil && !self.hasWaiters() { self.stop() }
      }
    }
  }

  private func hasWaiters() -> Bool {
    waiters.removeAll { waiter in
      guard waiter.cancelled.withLock({ $0 }) else { return false }
      waiter.reply.resume(throwing: CancellationError())
      return true
    }
    return !waiters.isEmpty
  }

  private func open(ticket: Int) async {
    do {
      while generation == ticket && hasWaiters() {
        let first = waiters[0]
        let allowed: Bool
        do {
          allowed = try await context.request(.camera, for: first.call)
        } catch ModuleCallError.cancelled {
          // The presenter belongs to the retired call. Retry under a live press.
          guard generation == ticket else { return }
          if let index = waiters.firstIndex(where: { $0 === first }) {
            waiters.remove(at: index).reply.resume(throwing: CancellationError())
          }
          continue
        }
        guard generation == ticket else { return }
        try Task.checkCancellation()
        guard allowed, hasWaiters() else { break }
        let running = try await beginCapture()
        guard generation == ticket else { return }
        if running && finish(.success(true)) { return }
        break
      }
      if generation == ticket { stop() }
    } catch {
      guard generation == ticket else { return }
      finish(.failure(error))
      stop()
    }
  }

  @discardableResult private func finish(_ result: Result<Bool, Error>) -> Bool {
    var delivered = false
    opening?.cancel()
    opening = nil
    for waiter in waiters {
      if waiter.cancelled.withLock({ $0 }) {
        waiter.reply.resume(throwing: CancellationError())
      } else {
        delivered = true
        waiter.reply.resume(with: result)
      }
    }
    waiters.removeAll()
    return delivered
  }
}
